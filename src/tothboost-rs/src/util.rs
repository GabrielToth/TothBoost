use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::*;
use windows::Win32::System::Registry::*;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn program_data_dir() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    PathBuf::from(base).join("TothBoost")
}

pub fn local_app_data_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\ProgramData".into());
    PathBuf::from(base).join("TothBoost")
}

pub fn windows_dir() -> PathBuf {
    let base = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    PathBuf::from(base)
}

pub fn user_temp_dir() -> PathBuf {
    PathBuf::from(std::env::var("TEMP").unwrap_or_else(|_| "C:\\Windows\\Temp".into()))
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Formats a Unix timestamp as a local-ish `YYYY-MM-DD HH:MM` label without extra dependencies.
pub fn format_unix(ts: i64) -> String {
    if ts <= 0 {
        return "-".into();
    }
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        year,
        month,
        day,
        secs / 3600,
        (secs % 3600) / 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Runs a console command without flashing a window and returns (exit code, stdout+stderr).
pub fn run_command(program: &str, args: &[&str]) -> (i32, String) {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(out) => {
            let mut text = decode_output(&out.stdout);
            let err = decode_output(&out.stderr);
            if !err.trim().is_empty() {
                if !text.trim().is_empty() {
                    text.push('\n');
                }
                text.push_str(&err);
            }
            (out.status.code().unwrap_or(-1), text)
        }
        Err(err) => (-1, format!("Failed to start {}: {}", program, err)),
    }
}

pub fn run_powershell(script: &str) -> (i32, String) {
    let wrapped = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8;$ErrorActionPreference='Continue';{}",
        script
    );
    run_command(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &wrapped,
        ],
    )
}

fn decode_output(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let utf16: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&utf16);
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    // Windows PowerShell redirected output is usually the OEM code page.
    String::from_utf8_lossy(bytes).into_owned()
}

// ---------- Registry helpers ----------

pub fn reg_read_dword(hive: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let (kind, bytes) = reg_read_value(hive, subkey, value)?;
    if kind == REG_DWORD && bytes.len() >= 4 {
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    } else {
        None
    }
}

pub fn reg_read_string(hive: HKEY, subkey: &str, value: &str) -> Option<String> {
    let (kind, bytes) = reg_read_value(hive, subkey, value)?;
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return None;
    }
    let utf16: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Some(from_wide(&utf16))
}

pub fn reg_read_value(hive: HKEY, subkey: &str, value: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
    unsafe {
        let key_path = to_wide(subkey);
        let mut key = HKEY::default();
        if RegOpenKeyExW(hive, PCWSTR(key_path.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return None;
        }
        let value_name = to_wide(value);
        let mut kind = REG_VALUE_TYPE::default();
        let mut len: u32 = 0;
        let _ = RegQueryValueExW(
            key,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        );
        if len == 0 {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let res = RegQueryValueExW(
            key,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        if res.is_err() {
            return None;
        }
        buf.truncate(len as usize);
        Some((kind, buf))
    }
}

pub fn reg_write_value(
    hive: HKEY,
    subkey: &str,
    value: &str,
    kind: REG_VALUE_TYPE,
    data: &[u8],
) -> std::result::Result<(), String> {
    unsafe {
        let key_path = to_wide(subkey);
        let mut key = HKEY::default();
        let res = RegCreateKeyExW(
            hive,
            PCWSTR(key_path.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if res.is_err() {
            return Err(format!("Cannot create/open registry key {}", subkey));
        }
        let value_name = to_wide(value);
        let set = RegSetValueExW(key, PCWSTR(value_name.as_ptr()), 0, kind, Some(data));
        let _ = RegCloseKey(key);
        if set.is_ok() {
            Ok(())
        } else {
            Err(format!("RegSetValueExW failed (code {})", set.0))
        }
    }
}

pub fn reg_write_dword(hive: HKEY, subkey: &str, value: &str, data: u32) -> std::result::Result<(), String> {
    reg_write_value(hive, subkey, value, REG_DWORD, &data.to_le_bytes())
}

pub fn reg_write_string(hive: HKEY, subkey: &str, value: &str, data: &str) -> std::result::Result<(), String> {
    let mut bytes: Vec<u8> = data.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    bytes.extend_from_slice(&[0, 0]);
    reg_write_value(hive, subkey, value, REG_SZ, &bytes)
}

pub fn reg_delete_value(hive: HKEY, subkey: &str, value: &str) -> std::result::Result<(), String> {
    unsafe {
        let key_path = to_wide(subkey);
        let mut key = HKEY::default();
        if RegOpenKeyExW(hive, PCWSTR(key_path.as_ptr()), 0, KEY_SET_VALUE, &mut key).is_err() {
            return Ok(()); // Nothing to delete.
        }
        let value_name = to_wide(value);
        let _ = RegDeleteValueW(key, PCWSTR(value_name.as_ptr()));
        let _ = RegCloseKey(key);
    }
    Ok(())
}

pub fn reg_delete_tree(hive: HKEY, subkey: &str) {
    unsafe {
        let key_path = to_wide(subkey);
        let _ = RegDeleteTreeW(hive, PCWSTR(key_path.as_ptr()));
    }
}

pub fn reg_key_exists(hive: HKEY, subkey: &str) -> bool {
    unsafe {
        let key_path = to_wide(subkey);
        let mut key = HKEY::default();
        let ok = RegOpenKeyExW(hive, PCWSTR(key_path.as_ptr()), 0, KEY_READ, &mut key).is_ok();
        if ok {
            let _ = RegCloseKey(key);
        }
        ok
    }
}

/// Reads a REG_SZ / REG_EXPAND_SZ value as UTF-16 without going through lossy code pages.
pub fn reg_value_as_string(kind: REG_VALUE_TYPE, data: &[u8]) -> Option<String> {
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return None;
    }
    let utf16: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Some(from_wide(&utf16))
}

pub fn sanitize_filename(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let cleaned: String = name
        .chars()
        .map(|c| if invalid.contains(&c) { '_' } else { c })
        .collect();
    cleaned.trim().to_string()
}
