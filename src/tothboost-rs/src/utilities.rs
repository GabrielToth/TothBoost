#![allow(dead_code)]
use crate::models::ActionReport;
use crate::util::{
    now_unix, reg_read_dword, reg_write_dword, run_command, to_wide, user_temp_dir, windows_dir,
};
use std::path::{Path, PathBuf};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct JunkCategory {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub path: PathBuf,
}

pub fn junk_categories() -> Vec<JunkCategory> {
    let mut categories = Vec::new();
    let user_temp = user_temp_dir();
    categories.push(JunkCategory {
        id: "UserTemp",
        name: "User Temporary Files",
        description: "Temporary files created by user applications (%TEMP%).",
        path: user_temp,
    });

    let win_temp = windows_dir().join("Temp");
    if win_temp.exists() {
        categories.push(JunkCategory {
            id: "WinTemp",
            name: "System Temporary Files",
            description: "Windows system temporary folder (C:\\Windows\\Temp).",
            path: win_temp,
        });
    }

    let prefetch = windows_dir().join("Prefetch");
    if prefetch.exists() {
        categories.push(JunkCategory {
            id: "Prefetch",
            name: "Windows Prefetch Cache",
            description: "Outdated application launch prefetch data.",
            path: prefetch,
        });
    }

    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let d3d = PathBuf::from(local).join("D3DSCache");
    if d3d.exists() {
        categories.push(JunkCategory {
            id: "D3DSCache",
            name: "DirectX Shader Cache",
            description: "Compiled DirectX shader cache files.",
            path: d3d,
        });
    }

    let win_update = windows_dir().join("SoftwareDistribution").join("Download");
    if win_update.exists() {
        categories.push(JunkCategory {
            id: "WinUpdateDownload",
            name: "Windows Update Cache",
            description: "Downloaded installation files for Windows Updates.",
            path: win_update,
        });
    }
    categories
}

pub struct JunkScan {
    pub categories: Vec<(String, String, PathBuf, u64, usize)>,
    pub total_bytes: u64,
    pub total_files: usize,
}

pub fn scan_junk() -> JunkScan {
    let mut scan = JunkScan {
        categories: Vec::new(),
        total_bytes: 0,
        total_files: 0,
    };
    for category in junk_categories() {
        let (bytes, files) = directory_size(&category.path);
        scan.total_bytes += bytes;
        scan.total_files += files;
        scan.categories.push((
            category.id.to_string(),
            category.name.to_string(),
            category.path,
            bytes,
            files,
        ));
    }
    scan
}

fn directory_size(path: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    let Ok(entries) = std::fs::read_dir(path) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        match std::fs::symlink_metadata(&p) {
            Ok(meta) if meta.is_dir() => {
                let (b, f) = directory_size(&p);
                bytes += b;
                files += f;
            }
            Ok(meta) if meta.is_file() => {
                bytes += meta.len();
                files += 1;
            }
            _ => {}
        }
    }
    (bytes, files)
}

#[derive(Default)]
pub struct CleanResult {
    pub files_deleted: usize,
    pub bytes_freed: u64,
    pub errors: usize,
}

pub fn clean_junk() -> CleanResult {
    let mut result = CleanResult::default();
    for category in junk_categories() {
        clean_directory(&category.path, &mut result);
    }
    result
}

fn clean_directory(path: &Path, result: &mut CleanResult) {
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        match std::fs::symlink_metadata(&p) {
            Ok(meta) if meta.is_dir() => clean_directory(&p, result),
            Ok(meta) if meta.is_file() => {
                let len = meta.len();
                if std::fs::remove_file(&p).is_ok() {
                    result.files_deleted += 1;
                    result.bytes_freed += len;
                } else {
                    result.errors += 1;
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct TrimResult {
    pub processes_trimmed: usize,
    pub bytes_freed: u64,
}

pub fn trim_memory() -> TrimResult {
    let mut result = TrimResult::default();
    let mut pids = vec![0u32; 4096];
    let mut returned = 0u32;
    unsafe {
        if !K32EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut returned,
        )
        .as_bool()
        {
            return result;
        }
        pids.truncate(returned as usize / std::mem::size_of::<u32>());
        for pid in pids {
            if pid == 0 {
                continue;
            }
            let Ok(handle) = OpenProcess(
                PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                FALSE,
                pid,
            ) else {
                continue;
            };
            let mut before = PROCESS_MEMORY_COUNTERS::default();
            before.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if !K32GetProcessMemoryInfo(handle, &mut before, before.cb).as_bool() {
                let _ = CloseHandle(handle);
                continue;
            }
            if before.WorkingSetSize < 10 * 1024 * 1024 {
                let _ = CloseHandle(handle);
                continue;
            }
            if K32EmptyWorkingSet(handle).as_bool() {
                let mut after = PROCESS_MEMORY_COUNTERS::default();
                after.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                if K32GetProcessMemoryInfo(handle, &mut after, after.cb).as_bool()
                    && before.WorkingSetSize > after.WorkingSetSize
                {
                    result.bytes_freed += (before.WorkingSetSize - after.WorkingSetSize) as u64;
                    result.processes_trimmed += 1;
                }
            }
            let _ = CloseHandle(handle);
        }
    }
    result
}

pub struct NetworkActionResult {
    pub success: bool,
    pub message: String,
}

pub fn flush_dns() -> NetworkActionResult {
    let (exit, output) = run_command("ipconfig.exe", &["/flushdns"]);
    NetworkActionResult {
        success: exit == 0,
        message: if exit == 0 {
            "DNS Resolver Cache successfully flushed.".into()
        } else {
            format!("Failed to flush DNS cache: {}", output.trim())
        },
    }
}

pub fn network_throttling_disabled() -> bool {
    reg_read_dword(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile",
        "NetworkThrottlingIndex",
    ) == Some(0xFFFF_FFFF)
}

pub fn set_network_throttling_disabled(disable: bool) -> std::result::Result<(), String> {
    const KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile";
    if disable {
        reg_write_dword(HKEY_LOCAL_MACHINE, KEY, "NetworkThrottlingIndex", 0xFFFF_FFFF)?;
        reg_write_dword(HKEY_LOCAL_MACHINE, KEY, "SystemResponsiveness", 0)?;
    } else {
        reg_write_dword(HKEY_LOCAL_MACHINE, KEY, "NetworkThrottlingIndex", 10)?;
        reg_write_dword(HKEY_LOCAL_MACHINE, KEY, "SystemResponsiveness", 20)?;
    }
    Ok(())
}

// ---------- Update checker ----------

pub struct UpdateResult {
    pub has_update: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    pub release_notes: String,
    pub error: String,
}

pub fn check_for_updates() -> UpdateResult {
    let mut result = UpdateResult {
        has_update: false,
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        latest_version: String::new(),
        release_url: String::new(),
        release_notes: String::new(),
        error: String::new(),
    };

    let url = "https://api.github.com/repos/GabrielToth/TothBoost/releases/latest";
    let (exit, output) = run_command(
        "curl.exe",
        &["-sL", "--max-time", "15", "-H", "User-Agent: TothBoost-App", url],
    );

    let mut json = if exit == 0 { Some(output) } else { None };
    if json.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
        let script = format!(
            "try {{ (Invoke-WebRequest -UseBasicParsing -Headers @{{'User-Agent'='TothBoost-App'}} -Uri '{}').Content }} catch {{ 'ERROR: ' + $_.Exception.Message }}",
            url
        );
        let (ps_exit, ps_output) = crate::util::run_powershell(&script);
        if ps_exit == 0 && !ps_output.trim().is_empty() {
            json = Some(ps_output);
        }
    }

    let Some(text) = json else {
        result.error = "Could not check for updates: network request failed.".into();
        return result;
    };
    let trimmed = text.trim();
    if trimmed.starts_with("ERROR:") {
        result.error = format!("Could not check for updates: {}", trimmed);
        return result;
    }

    let value: serde_json::Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => {
            result.error = "Could not check for updates: invalid response.".into();
            return result;
        }
    };

    let tag = value.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
    if tag.is_empty() {
        result.error = "Could not check for updates: no release published yet.".into();
        return result;
    }
    result.latest_version = tag.trim_start_matches(['v', 'V']).to_string();
    result.release_url = value.get("html_url").and_then(|v| v.as_str()).unwrap_or("").to_string();
    result.release_notes = value.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string();
    result.has_update = version_greater(&result.latest_version, &result.current_version);
    result
}

pub(crate) fn version_greater(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|part| {
                part.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let a = parse(latest);
    let b = parse(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

pub fn open_url(url: &str) {
    if url.is_empty() {
        return;
    }
    let verb = to_wide("open");
    let file = to_wide(url);
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Human readable byte formatting used by the UI status bar.
pub fn format_mb(bytes: u64) -> String {
    format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
}

pub fn report_for(actions: &str, success: bool, details: &str) -> ActionReport {
    let mut report = ActionReport::default();
    report.add(actions, "completed", success, details);
    let _ = now_unix();
    report
}
