use crate::models::{StartupItem, StartupKind};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::*;

/// Reversible startup manager.
///
/// Disabling never deletes anything permanently: registry values are copied to
/// a JSON manifest and removed from the Run key, while Startup-folder files are
/// moved to `%ProgramData%\TothBoost\Restoration\files`. Restoring puts
/// everything back exactly where it was.
pub struct StartupManager;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuarantineEntry {
    kind: String, // "registry" | "file"
    name: String,
    location: String,
    hive: String,
    key_path: String,
    command: String,
    file_path: String,
    quarantined_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct QuarantineManifest {
    entries: Vec<QuarantineEntry>,
}

const RUN_KEYS: &[(&str, &str, &str)] = &[
    (
        "HKLM",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKLM Run",
    ),
    (
        "HKCU",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKCU Run",
    ),
    (
        "HKLM",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        "HKLM RunOnce",
    ),
    (
        "HKCU",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        "HKCU RunOnce",
    ),
    (
        "HKLM",
        "SOFTWARE\\Wow6432Node\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKLM Run (32-bit)",
    ),
];

/// Where Task Manager stores the enabled/disabled flag. Disabled apps are
/// removed from Run, so reading Run alone hides most of the Startup list.
const APPROVED_KEYS: &[(&str, &str)] = &[
    (
        "HKLM",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
    ),
    (
        "HKCU",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
    ),
    (
        "HKLM",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32",
    ),
    (
        "HKCU",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32",
    ),
    (
        "HKLM",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
    ),
    (
        "HKCU",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
    ),
];

impl StartupManager {
    fn root() -> PathBuf {
        crate::blocklist::Blocklist::data_dir().join("Restoration")
    }

    fn manifest_path() -> PathBuf {
        Self::root().join("startup_quarantine.json")
    }

    fn load_manifest() -> QuarantineManifest {
        let Ok(content) = std::fs::read_to_string(Self::manifest_path()) else {
            return QuarantineManifest::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    fn save_manifest(manifest: &QuarantineManifest) -> Result<(), String> {
        let root = Self::root();
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("Cannot create {}: {}", root.display(), e))?;
        let json = serde_json::to_string_pretty(manifest)
            .map_err(|e| format!("Cannot serialize quarantine manifest: {}", e))?;
        std::fs::write(Self::manifest_path(), json)
            .map_err(|e| format!("Cannot write quarantine manifest: {}", e))
    }

    /// Full scan: enabled entries from the registry and Startup folders plus
    /// every entry currently held in quarantine (reported as disabled).
    pub fn scan_all() -> Vec<StartupItem> {
        let mut items: Vec<StartupItem> = Vec::new();
        let approved = Self::read_startup_approved();

        for (hive, key_path, label) in RUN_KEYS {
            for (name, command) in Self::read_values(hive, key_path) {
                let enabled = approved
                    .get(&(hive.to_string(), name.to_ascii_lowercase()))
                    .copied()
                    .unwrap_or(true);
                items.push(StartupItem {
                    name,
                    location: (*label).to_string(),
                    kind: StartupKind::Registry,
                    hive: (*hive).to_string(),
                    key_path: (*key_path).to_string(),
                    command,
                    file_path: String::new(),
                    is_enabled: enabled,
                    disabled_by_tothboost: false,
                });
            }
        }

        // Task Manager removes a disabled app from Run and keeps only its
        // name plus a binary flag. The original command is gone, but the app
        // still belongs on the Startup list.
        for ((hive, name), enabled) in &approved {
            if *enabled {
                continue;
            }
            let already = items.iter().any(|item| {
                item.hive.eq_ignore_ascii_case(hive) && item.name.eq_ignore_ascii_case(name)
            });
            if already {
                continue;
            }
            items.push(StartupItem {
                name: name.clone(),
                location: format!("{} Run (disabled)", hive),
                kind: StartupKind::Registry,
                hive: hive.clone(),
                key_path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run"
                    .to_string(),
                command: "Disabled in Windows startup".to_string(),
                file_path: String::new(),
                is_enabled: false,
                disabled_by_tothboost: false,
            });
        }

        for folder in Self::startup_folders() {
            let label = if folder.to_string_lossy().contains("ProgramData") {
                "Common Startup Folder"
            } else {
                "User Startup Folder"
            };
            if let Ok(entries) = std::fs::read_dir(&folder) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if name.eq_ignore_ascii_case("desktop.ini") {
                        continue;
                    }
                    items.push(StartupItem {
                        name,
                        location: label.to_string(),
                        kind: StartupKind::File,
                        hive: String::new(),
                        key_path: String::new(),
                        command: path.to_string_lossy().to_string(),
                        file_path: path.to_string_lossy().to_string(),
                        is_enabled: true,
                        disabled_by_tothboost: false,
                    });
                }
            }
        }

        // Add quarantined entries that are no longer present in the live lists.
        for entry in Self::load_manifest().entries {
            let already = items.iter().any(|i| {
                i.name.eq_ignore_ascii_case(&entry.name)
                    && i.kind
                        == if entry.kind == "registry" {
                            StartupKind::Registry
                        } else {
                            StartupKind::File
                        }
            });
            if already {
                continue;
            }
            items.push(StartupItem {
                name: entry.name,
                location: format!("{} (quarantined)", entry.location),
                kind: if entry.kind == "registry" {
                    StartupKind::Registry
                } else {
                    StartupKind::File
                },
                hive: entry.hive,
                key_path: entry.key_path,
                command: entry.command,
                file_path: entry.file_path,
                is_enabled: false,
                disabled_by_tothboost: false,
            });
        }

        items.extend(Self::scan_logon_tasks());

        items.sort_by(|a, b| {
            a.location
                .cmp(&b.location)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        items
    }

    /// Scheduled tasks that start at logon or boot. Hourly and daily maintenance
    /// tasks are left out: they are not startup programs.
    fn scan_logon_tasks() -> Vec<StartupItem> {
        let mut items = Vec::new();
        let Ok(output) = crate::power::run_hidden("schtasks.exe", &["/query", "/xml"]) else {
            return items;
        };

        for chunk in Self::split_task_xmls(&output) {
            let Some((task_path, enabled, command, trigger_kinds)) = Self::parse_task_xml(chunk)
            else {
                continue;
            };
            if !trigger_kinds
                .iter()
                .any(|t| t == "LogonTrigger" || t == "BootTrigger")
            {
                continue;
            }
            let name = task_path
                .rsplit('\\')
                .next()
                .filter(|p| !p.is_empty())
                .unwrap_or(task_path.as_str())
                .to_string();
            let when = trigger_kinds
                .iter()
                .filter_map(|t| match t.as_str() {
                    "LogonTrigger" => Some("Logon"),
                    "BootTrigger" => Some("Boot"),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(", ");
            items.push(StartupItem {
                name,
                location: format!("Scheduled task ({})", when),
                kind: StartupKind::ScheduledTask,
                hive: String::new(),
                key_path: task_path.clone(),
                command: if command.is_empty() {
                    task_path
                } else {
                    command
                },
                file_path: String::new(),
                is_enabled: enabled,
                disabled_by_tothboost: false,
            });
        }
        items
    }

    /// Splits `schtasks /query /xml` concatenated output into individual task blocks.
    fn split_task_xmls(raw: &str) -> Vec<&str> {
        let mut chunks = Vec::new();
        let mut pos = 0;
        while let Some(start) = raw[pos..].find("<Task ") {
            let abs_start = pos + start;
            if let Some(end) = raw[abs_start..].find("</Task>") {
                let abs_end = abs_start + end + "</Task>".len();
                chunks.push(&raw[abs_start..abs_end]);
                pos = abs_end;
            } else {
                chunks.push(&raw[abs_start..]);
                break;
            }
        }
        chunks
    }

    /// Minimal tag parser for task XML: extracts (URI, enabled, command, triggers).
    fn parse_task_xml(xml: &str) -> Option<(String, bool, String, Vec<String>)> {
        let uri = Self::tag_text(xml, "URI")
            .or_else(|| Self::tag_text(xml, "Uri"))
            .unwrap_or_default();
        if uri.is_empty() {
            return None;
        }

        let enabled = Self::tag_text(xml, "Enabled")
            .map(|val| !val.eq_ignore_ascii_case("false"))
            .unwrap_or(true);

        let command = Self::tag_text(xml, "Command")
            .map(|cmd| {
                if let Some(args) = Self::tag_text(xml, "Arguments") {
                    format!("{} {}", cmd, args)
                } else {
                    cmd
                }
            })
            .or_else(|| {
                Self::tag_text(xml, "ClassId").map(|cls| format!("COM handler {}", cls))
            })
            .unwrap_or_default();

        let mut triggers = Vec::new();
        for trigger_tag in [
            "LogonTrigger",
            "BootTrigger",
            "TimeTrigger",
            "CalendarTrigger",
            "IdleTrigger",
            "EventTrigger",
            "SessionStateChangeTrigger",
            "RegistrationTrigger",
            "WnfStateChangeTrigger",
        ] {
            if xml.contains(&format!("<{}", trigger_tag)) {
                triggers.push(trigger_tag.to_string());
            }
        }

        Some((uri, enabled, command, triggers))
    }

    fn tag_text(xml: &str, tag: &str) -> Option<String> {
        let open = format!("<{}>", tag);
        let close = format!("</{}>", tag);
        let start = xml.find(&open)? + open.len();
        let end = xml[start..].find(&close)? + start;
        let text = xml[start..end].trim();
        if text.is_empty() {
            None
        } else {
            Some(text.to_string())
        }
    }

    pub(crate) fn set_task_enabled(task_path: &str, enable: bool) -> Result<(), String> {
        let action = if enable { "/enable" } else { "/disable" };
        let output = crate::power::run_hidden("schtasks.exe", &["/change", action, "/tn", task_path])
            .map_err(|e| format!("schtasks: {}", e))?;
        if output.to_ascii_lowercase().contains("error") {
            Err(output.trim().to_string())
        } else {
            Ok(())
        }
    }

    /// Moves an enabled startup entry into quarantine.
    pub fn disable(item: &StartupItem) -> Result<(), String> {
        if !item.is_enabled {
            return Ok(());
        }

        let mut manifest = Self::load_manifest();
        manifest.entries.retain(|e| {
            !(e.kind == "registry" && item.kind == StartupKind::Registry
                && e.hive == item.hive
                && e.key_path == item.key_path
                && e.name.eq_ignore_ascii_case(&item.name))
        });

        match item.kind {
            StartupKind::ScheduledTask => {
                return Self::set_task_enabled(&item.key_path, false);
            }
            StartupKind::Registry => {
                let command = Self::read_single_value(&item.hive, &item.key_path, &item.name)
                    .unwrap_or_else(|| item.command.clone());
                Self::delete_value(&item.hive, &item.key_path, &item.name)?;
                manifest.entries.push(QuarantineEntry {
                    kind: "registry".into(),
                    name: item.name.clone(),
                    location: item.location.clone(),
                    hive: item.hive.clone(),
                    key_path: item.key_path.clone(),
                    command,
                    file_path: String::new(),
                    quarantined_path: String::new(),
                });
            }
            StartupKind::File => {
                let source = PathBuf::from(&item.file_path);
                if !source.exists() {
                    return Err(format!("File not found: {}", item.file_path));
                }
                let files_dir = Self::root().join("files");
                std::fs::create_dir_all(&files_dir)
                    .map_err(|e| format!("Cannot create quarantine folder: {}", e))?;
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let file_name = source
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "startup-item".into());
                let target = files_dir.join(format!("{}_{}", stamp, file_name));
                std::fs::rename(&source, &target)
                    .or_else(|_| {
                        std::fs::copy(&source, &target)
                            .and_then(|_| std::fs::remove_file(&source))
                    })
                    .map_err(|e| format!("Cannot quarantine {}: {}", source.display(), e))?;

                manifest.entries.push(QuarantineEntry {
                    kind: "file".into(),
                    name: item.name.clone(),
                    location: item.location.clone(),
                    hive: String::new(),
                    key_path: String::new(),
                    command: item.command.clone(),
                    file_path: item.file_path.clone(),
                    quarantined_path: target.to_string_lossy().to_string(),
                });
            }
        }

        Self::save_manifest(&manifest)
    }

    /// Restores a quarantined entry to its original location.
    pub fn enable(item: &StartupItem) -> Result<(), String> {
        if item.kind == StartupKind::ScheduledTask {
            return Self::set_task_enabled(&item.key_path, true);
        }

        let mut manifest = Self::load_manifest();
        let position = manifest.entries.iter().position(|e| {
            e.name.eq_ignore_ascii_case(&item.name)
                && ((e.kind == "registry" && item.kind == StartupKind::Registry)
                    || (e.kind == "file" && item.kind == StartupKind::File))
        });

        let Some(index) = position else {
            return Err("Entry is not in quarantine".into());
        };
        let entry = manifest.entries[index].clone();

        match entry.kind.as_str() {
            "registry" => {
                Self::write_value(&entry.hive, &entry.key_path, &entry.name, &entry.command)?;
            }
            "file" => {
                let source = PathBuf::from(&entry.quarantined_path);
                let target = PathBuf::from(&entry.file_path);
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::rename(&source, &target)
                    .or_else(|_| {
                        std::fs::copy(&source, &target)
                            .and_then(|_| std::fs::remove_file(&source))
                    })
                    .map_err(|e| format!("Cannot restore {}: {}", source.display(), e))?;
            }
            _ => return Err("Unknown quarantine entry".into()),
        }

        manifest.entries.remove(index);
        Self::save_manifest(&manifest)
    }

    /// Quarantines every startup entry whose command references `image_name`
    /// (e.g. "someapp.exe"). Used by the "Kill + Block" action so a blocked
    /// process cannot resurrect itself at the next logon.
    pub fn disable_matching(image_name: &str) -> usize {
        let needle = image_name.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return 0;
        }
        let mut count = 0usize;
        for item in Self::scan_all() {
            if item.is_enabled && item.command.to_ascii_lowercase().contains(&needle) {
                if Self::disable(&item).is_ok() {
                    count += 1;
                }
            }
        }
        count
    }

    fn startup_folders() -> Vec<PathBuf> {
        let mut folders = Vec::new();
        if let Ok(appdata) = std::env::var("APPDATA") {
            folders.push(
                Path::new(&appdata)
                    .join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
            );
        }
        if let Ok(program_data) = std::env::var("ProgramData") {
            folders.push(
                Path::new(&program_data)
                    .join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
            );
        }
        folders
    }

    fn hive_handle(hive: &str) -> HKEY {
        if hive.eq_ignore_ascii_case("HKLM") {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Name -> enabled, keyed by hive. The first byte of the StartupApproved
    /// binary is 2 (or 6) when Task Manager has disabled the app.
    fn read_startup_approved() -> std::collections::HashMap<(String, String), bool> {
        let mut result = std::collections::HashMap::new();
        for (hive, key_path) in APPROVED_KEYS {
            for (name, bytes) in Self::read_binary_values(hive, key_path) {
                let enabled = bytes.first().map(|flag| *flag != 2 && *flag != 6).unwrap_or(true);
                result.insert(((*hive).to_string(), name.to_ascii_lowercase()), enabled);
            }
        }
        result
    }

    fn read_binary_values(hive: &str, key_path: &str) -> Vec<(String, Vec<u8>)> {
        let mut result = Vec::new();
        unsafe {
            let mut key = HKEY::default();
            let path = Self::wide(key_path);
            if RegOpenKeyExW(Self::hive_handle(hive), PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key)
                .is_err()
            {
                return result;
            }
            let mut index = 0u32;
            loop {
                let mut name_buf = [0u16; 512];
                let mut name_len = name_buf.len() as u32;
                let mut type_val = 0u32;
                let mut data_buf = [0u8; 64];
                let mut data_len = data_buf.len() as u32;
                let ok = RegEnumValueW(
                    key,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    Some(&mut type_val),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                );
                if ok.is_err() {
                    break;
                }
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if !name.is_empty() && type_val == REG_BINARY.0 {
                    result.push((name, data_buf[..data_len as usize].to_vec()));
                }
                index += 1;
            }
            let _ = RegCloseKey(key);
        }
        result
    }

    fn read_values(hive: &str, key_path: &str) -> Vec<(String, String)> {
        let mut result = Vec::new();
        unsafe {
            let mut key = HKEY::default();
            let path = Self::wide(key_path);
            if RegOpenKeyExW(Self::hive_handle(hive), PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key)
                .is_err()
            {
                return result;
            }

            let mut index = 0u32;
            loop {
                let mut name_buf = [0u16; 512];
                let mut name_len = name_buf.len() as u32;
                let mut type_val = 0u32;
                let mut data_buf = [0u8; 4096];
                let mut data_len = data_buf.len() as u32;

                let ok = RegEnumValueW(
                    key,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    Some(&mut type_val),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                );
                if ok.is_err() {
                    break;
                }

                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let command = if type_val == REG_SZ.0 || type_val == REG_EXPAND_SZ.0 {
                    let slice = std::slice::from_raw_parts(
                        data_buf.as_ptr() as *const u16,
                        (data_len / 2) as usize,
                    );
                    let clean_len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    String::from_utf16_lossy(&slice[..clean_len])
                } else {
                    String::new()
                };

                if !name.is_empty() && !command.is_empty() {
                    result.push((name, command));
                }
                index += 1;
            }
            let _ = RegCloseKey(key);
        }
        result
    }

    fn read_single_value(hive: &str, key_path: &str, name: &str) -> Option<String> {
        Self::read_values(hive, key_path)
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, command)| command)
    }

    fn delete_value(hive: &str, key_path: &str, name: &str) -> Result<(), String> {
        unsafe {
            let mut key = HKEY::default();
            let path = Self::wide(key_path);
            let res = RegOpenKeyExW(
                Self::hive_handle(hive),
                PCWSTR(path.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut key,
            );
            if res.is_err() {
                return Err(format!(
                    "Cannot open {} (administrator required)",
                    key_path
                ));
            }
            let value_name = Self::wide(name);
            let del = RegDeleteValueW(key, PCWSTR(value_name.as_ptr()));
            let _ = RegCloseKey(key);
            del.ok()
                .map_err(|e| format!("Cannot remove '{}': {}", name, e))
        }
    }

    fn write_value(hive: &str, key_path: &str, name: &str, value: &str) -> Result<(), String> {
        unsafe {
            let mut key = HKEY::default();
            let path = Self::wide(key_path);
            let mut disposition = REG_CREATE_KEY_DISPOSITION(0);
            let res = RegCreateKeyExW(
                Self::hive_handle(hive),
                PCWSTR(path.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                Some(&mut disposition),
            );
            if res.is_err() {
                return Err(format!("Cannot create {}", key_path));
            }

            let value_name = Self::wide(name);
            let mut data: Vec<u16> = value.encode_utf16().collect();
            data.push(0);
            let bytes = std::slice::from_raw_parts(
                data.as_ptr() as *const u8,
                data.len() * std::mem::size_of::<u16>(),
            );
            let set = RegSetValueExW(key, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(key);
            set.ok()
                .map_err(|e| format!("Cannot restore '{}': {}", name, e))
        }
    }
}

/// Compatibility shim used by engine/snapshot/UI/tests: the underlying
/// implementation lives in [`StartupManager`].
pub struct StartupScanner;

impl StartupScanner {
    pub fn scan_all() -> Vec<StartupItem> {
        StartupManager::scan_all()
    }

    pub fn set_disabled(item: &StartupItem, disabled: bool) -> Result<(), String> {
        if disabled {
            StartupManager::disable(item)
        } else {
            StartupManager::enable(item)
        }
    }
}
