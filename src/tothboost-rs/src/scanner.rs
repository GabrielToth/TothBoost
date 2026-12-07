#![allow(dead_code)]
use crate::models::{ProcessItem, RiskLevel, ServiceItem};
use crate::util::{from_wide, reg_read_dword, reg_read_string, reg_value_as_string, to_wide};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::*;

const SERVICES_ROOT: &str = "SYSTEM\\CurrentControlSet\\Services";

struct KbEntry {
    risk: RiskLevel,
    category: &'static str,
    reason: &'static str,
}

const KB_JSON: &str = include_str!("../knowledge.json");

#[derive(serde::Deserialize)]
struct RawKbEntry {
    name: String,
    risk: String,
    category: String,
    reason: String,
}

fn knowledge() -> &'static HashMap<String, KbEntry> {
    static KB: OnceLock<HashMap<String, KbEntry>> = OnceLock::new();
    KB.get_or_init(|| {
        let mut map: HashMap<String, KbEntry> = HashMap::new();
        if let Ok(entries) = serde_json::from_str::<Vec<RawKbEntry>>(KB_JSON) {
            for e in entries {
                let risk = RiskLevel::from_str(&e.risk);
                let category: &'static str = Box::leak(e.category.into_boxed_str());
                let reason: &'static str = Box::leak(e.reason.into_boxed_str());
                map.insert(e.name.to_lowercase(), KbEntry { risk, category, reason });
            }
        }
        map
    })
}

fn classify_service(svc: &mut ServiceItem) {
    if svc.is_driver {
        svc.risk = RiskLevel::Protected;
        svc.risk_reason = "Kernel Driver - disabling may cause BSOD and prevent Windows from booting.".into();
        svc.category = "Driver".into();
        svc.is_protected = true;
        return;
    }

    let lower = svc.name.to_lowercase();
    if let Some(entry) = knowledge().get(&lower) {
        svc.risk = entry.risk;
        svc.risk_reason = if entry.risk == RiskLevel::Info {
            "Cataloged service (Information).".into()
        } else {
            entry.reason.into()
        };
        svc.category = entry.category.into();
    } else if let Some((risk, category, reason)) = prefix_rule(&svc.name) {
        svc.risk = risk;
        svc.risk_reason = reason.into();
        svc.category = category.into();
    } else {
        svc.risk = RiskLevel::Info;
        svc.risk_reason = "Uncataloged service. No safety classification - modify at your own risk.".into();
        svc.category = "General".into();
    }
    svc.is_protected = svc.risk == RiskLevel::Protected;
}

fn prefix_rule(name: &str) -> Option<(RiskLevel, &'static str, &'static str)> {
    const RULES: &[(&str, RiskLevel, &str, &str)] = &[
        ("BluetoothUserService", RiskLevel::Optional, "Bluetooth", "Bluetooth User Service. Safe to disable if no Bluetooth devices are used."),
        ("OneSyncSvc", RiskLevel::Recommended, "Sync", "Email, contact, and calendar sync (per-user suffix)."),
        ("PimIndexMaintenanceSvc", RiskLevel::Recommended, "Contacts", "Contact indexing service (per-user suffix)."),
        ("vmic", RiskLevel::Optional, "Virtualization", "Hyper-V guest integration service. Safe to disable if not using virtual machines."),
        ("vmiconsole", RiskLevel::Info, "Virtualization", "Hyper-V integration console."),
        ("vmginn", RiskLevel::Info, "Virtualization", "Hyper-V guest integration."),
    ];
    RULES
        .iter()
        .find(|(prefix, _, _, _)| name.to_lowercase().starts_with(&prefix.to_lowercase()))
        .map(|(_, risk, cat, reason)| (*risk, *cat, *reason))
}

pub struct SystemScanner;

impl SystemScanner {
    pub fn scan_processes() -> Vec<ProcessItem> {
        let mut processes = Vec::new();
        let mut pids = vec![0u32; 4096];
        let mut bytes_returned = 0u32;

        unsafe {
            if K32EnumProcesses(
                pids.as_mut_ptr(),
                (pids.len() * std::mem::size_of::<u32>()) as u32,
                &mut bytes_returned,
            )
            .as_bool()
            {
                pids.truncate(bytes_returned as usize / std::mem::size_of::<u32>());
                let now = std::time::Instant::now();
                let mut samples: HashMap<u32, Sample> = HashMap::new();

                for pid in pids.iter().copied() {
                    if pid == 0 {
                        continue;
                    }
                    let handle = match OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                        FALSE,
                        pid,
                    ) {
                        Ok(h) => h,
                        Err(_) => continue,
                    };

                    let mut name_buf = [0u16; 260];
                    let name_raw = if K32GetModuleBaseNameW(handle, HMODULE::default(), &mut name_buf) > 0 {
                        from_wide(&name_buf)
                    } else {
                        format!("PID {}", pid)
                    };
                    let mut path_buf = [0u16; 1024];
                    let path = if K32GetModuleFileNameExW(handle, HMODULE::default(), &mut path_buf) > 0 {
                        from_wide(&path_buf)
                    } else {
                        String::new()
                    };

                    let mut counters = PROCESS_MEMORY_COUNTERS::default();
                    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    let mem_mb = if K32GetProcessMemoryInfo(handle, &mut counters, counters.cb).as_bool() {
                        counters.WorkingSetSize as u64 / (1024 * 1024)
                    } else {
                        0
                    };

                    let name = if name_raw.to_lowercase().ends_with(".exe") || name_raw.starts_with("PID ") {
                        name_raw.clone()
                    } else {
                        format!("{}.exe", name_raw)
                    };
                    let base_name = name_raw.to_lowercase();

                    let unknown_name = name_raw.starts_with("PID ");
                    let mut is_protected = unknown_name || is_protected_process(&base_name, pid);
                    let mut cpu_percent = -1.0f32;
                    let mut io_read_kbs = -1.0f32;
                    let mut io_write_kbs = -1.0f32;

                    let mut creation = FILETIME::default();
                    let mut exit = FILETIME::default();
                    let mut kernel = FILETIME::default();
                    let mut user = FILETIME::default();
                    if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() {
                        let cpu100ns = (filetime_to_u64(kernel) + filetime_to_u64(user)) as u64;
                        let mut io = IO_COUNTERS::default();
                        let (read_bytes, write_bytes) =
                            if GetProcessIoCounters(handle, &mut io).is_ok() {
                                (io.ReadTransferCount, io.WriteTransferCount)
                            } else {
                                (0, 0)
                            };
                        samples.insert(
                            pid,
                            Sample {
                                cpu_100ns: cpu100ns,
                                read_bytes,
                                write_bytes,
                                at: now,
                            },
                        );

                        if let Some(prev) = previous_samples().lock().ok().and_then(|m| m.get(&pid).copied()) {
                            let seconds = now.duration_since(prev.at).as_secs_f32();
                            if seconds > 0.2 {
                                let cpu_seconds = (cpu100ns.saturating_sub(prev.cpu_100ns)) as f32 / 10_000_000.0;
                                let cores = std::thread::available_parallelism()
                                    .map(|c| c.get())
                                    .unwrap_or(1) as f32;
                                cpu_percent = (cpu_seconds / (seconds * cores) * 100.0).clamp(0.0, 100.0);
                                if read_bytes >= prev.read_bytes {
                                    io_read_kbs = (read_bytes - prev.read_bytes) as f32 / 1024.0 / seconds;
                                }
                                if write_bytes >= prev.write_bytes {
                                    io_write_kbs = (write_bytes - prev.write_bytes) as f32 / 1024.0 / seconds;
                                }
                            }
                        }
                    }

                    // A process we cannot even query is usually a protected system process.
                    if path.is_empty() && pid <= 4 {
                        is_protected = true;
                    }

                    processes.push(ProcessItem {
                        pid,
                        name,
                        memory_mb: mem_mb,
                        cpu_percent,
                        io_read_kbs,
                        io_write_kbs,
                        path,
                        is_protected,
                    });
                    let _ = CloseHandle(handle);
                }

                if let Ok(mut guard) = previous_samples().lock() {
                    *guard = samples;
                }
            }
        }
        processes.sort_by(|a, b| b.memory_mb.cmp(&a.memory_mb));
        processes
    }

    pub fn scan_services() -> Vec<ServiceItem> {
        let mut services = Vec::new();
        unsafe {
            let root_path = to_wide(SERVICES_ROOT);
            let mut root = HKEY::default();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(root_path.as_ptr()),
                0,
                KEY_READ,
                &mut root,
            )
            .is_err()
            {
                return services;
            }

            let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE).ok();

            let mut index = 0u32;
            loop {
                let mut name_buf = [0u16; 512];
                let mut name_len = (name_buf.len() - 1) as u32;
                let res = RegEnumKeyExW(
                    root,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                if res.is_err() {
                    break;
                }
                index += 1;
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if name.is_empty() {
                    continue;
                }

                let subkey = format!("{}\\{}", SERVICES_ROOT, name);
                let type_value = reg_read_dword(HKEY_LOCAL_MACHINE, &subkey, "Type").unwrap_or(0xFFFF_FFFF);
                let start = reg_read_dword(HKEY_LOCAL_MACHINE, &subkey, "Start").unwrap_or(3);
                let display = reg_read_string(HKEY_LOCAL_MACHINE, &subkey, "DisplayName").unwrap_or_default();
                let description = reg_read_string(HKEY_LOCAL_MACHINE, &subkey, "Description").unwrap_or_default();
                let image = reg_read_string(HKEY_LOCAL_MACHINE, &subkey, "ImagePath").unwrap_or_default();

                let is_driver = (type_value & 0x1) != 0 || (type_value & 0x2) != 0;
                let status = if is_driver {
                    String::new()
                } else {
                    query_service_state(scm, &name)
                };

                let mut item = ServiceItem {
                    name: name.clone(),
                    display_name: if display.is_empty() { name.clone() } else { display },
                    description,
                    image_path: image,
                    start_type: start,
                    status,
                    risk: RiskLevel::Info,
                    risk_reason: String::new(),
                    category: String::new(),
                    is_driver,
                    is_protected: false,
                };
                classify_service(&mut item);
                services.push(item);
            }

            if let Some(scm) = scm {
                let _ = CloseServiceHandle(scm);
            }
            let _ = RegCloseKey(root);
        }
        services
    }
}

#[derive(Clone, Copy)]
struct Sample {
    cpu_100ns: u64,
    read_bytes: u64,
    write_bytes: u64,
    at: std::time::Instant,
}

fn previous_samples() -> &'static Mutex<HashMap<u32, Sample>> {
    static SAMPLES: OnceLock<Mutex<HashMap<u32, Sample>>> = OnceLock::new();
    SAMPLES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

fn is_protected_process(lower_name: &str, pid: u32) -> bool {
    if pid <= 4 {
        return true;
    }
    const PROTECTED: &[&str] = &[
        "system",
        "idle",
        "registry",
        "memory compression",
        "smss.exe",
        "csrss.exe",
        "wininit.exe",
        "services.exe",
        "lsass.exe",
        "winlogon.exe",
        "svchost.exe",
        "fontdrvhost.exe",
        "dwm.exe",
        "spoolsv.exe",
        "sihost.exe",
        "explorer.exe",
        "ctfmon.exe",
        "taskhostw.exe",
        "runtimebroker.exe",
        "securityhealthservice.exe",
        "msmpeng.exe",
        "nissrv.exe",
        "audiodg.exe",
        "conhost.exe",
    ];
    PROTECTED.contains(&lower_name)
}

fn query_service_state(scm: Option<SC_HANDLE>, name: &str) -> String {
    let Some(scm) = scm else {
        return "Unknown".into();
    };
    let wide = to_wide(name);
    unsafe {
        match OpenServiceW(scm, PCWSTR(wide.as_ptr()), SERVICE_QUERY_STATUS) {
            Ok(svc) => {
                let mut status = SERVICE_STATUS::default();
                let res = QueryServiceStatus(svc, &mut status);
                let _ = CloseServiceHandle(svc);
                if res.is_err() {
                    return "Unknown".into();
                }
                match status.dwCurrentState {
                    SERVICE_RUNNING => "Running".into(),
                    SERVICE_STOPPED => "Stopped".into(),
                    SERVICE_START_PENDING => "Starting".into(),
                    SERVICE_STOP_PENDING => "Stopping".into(),
                    SERVICE_PAUSED => "Paused".into(),
                    _ => "Unknown".into(),
                }
            }
            Err(_) => "Unknown".into(),
        }
    }
}

/// Reads a registry string value preserving its declared type (used by startup quarantine).
pub fn read_registry_value_as_text(hive: HKEY, key: &str, value: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
    let Some((kind, data)) = crate::util::reg_read_value(hive, key, value) else {
        return None;
    };
    if reg_value_as_string(kind, &data).is_some() && !data.is_empty() {
        Some((kind, data))
    } else {
        None
    }
}
