use crate::models::{ActionReport, TweakItem};
use crate::util::{
    program_data_dir, reg_delete_value, reg_read_dword, reg_read_string, reg_write_dword,
    reg_write_string, run_command, to_wide,
};

use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct TweakCatalog;

impl TweakCatalog {
    pub fn all() -> Vec<TweakItem> {
        let catalog: [(&str, &str, &str, &str); 11] = [
            (
                "GameDvr",
                "Disable Background Recording (Game DVR)",
                "Prevents Xbox Game Bar from recording video/audio in background, freeing up CPU and GPU.",
                "Gaming",
            ),
            (
                "VisualEffects",
                "Visuals: Best Performance",
                "Disables system animations, transparency, and visual effects (reduces GPU/CPU workload).",
                "Visual",
            ),
            (
                "Telemetry",
                "Telemetry: Reduce Data Collection",
                "Sets AllowTelemetry = 0 via local policies. Reversible at any time.",
                "Privacy",
            ),
            (
                "Hibernate",
                "Disable Hibernation",
                "Removes hibernation file (hiberfil.sys) and frees up disk space. Note: PC will not hibernate.",
                "Power",
            ),
            (
                "UltimatePower",
                "Power Plan: Ultimate Performance",
                "Unlocks and activates Microsoft's 'Ultimate Performance' power plan for maximum FPS.",
                "Power",
            ),
            (
                "HighPerformance",
                "Power Plan: High Performance",
                "Activates Windows classic 'High Performance' power plan (removes CPU throttling).",
                "Power",
            ),
            (
                "BlackWallpaper",
                "Background: Solid Black Wallpaper",
                "Changes desktop wallpaper to solid black (ideal for OLED screens and less distraction). Reversible.",
                "Visual",
            ),
            (
                "Transparency",
                "Disable Transparency Effects",
                "Turns off Windows transparency and blur effects (acrylic). Reversible.",
                "Visual",
            ),
            (
                "Animations",
                "Disable Windows Animations",
                "Disables window, menu, tooltip, and UI animations for instantaneous system response. Reversible.",
                "Visual",
            ),
            (
                "Thumbnails",
                "Disable File Thumbnails",
                "Explorer displays icons instead of thumbnail previews and taskbar stops rendering live previews. Reversible.",
                "Visual",
            ),
            (
                "NetworkThrottling",
                "Disable Network Throttling for Gaming",
                "Disables Windows network throttling index and reserves 100% CPU responsiveness for active games.",
                "Gaming",
            ),
        ];

        catalog
            .iter()
            .map(|(id, name, description, category)| TweakItem {
                id: (*id).into(),
                name: (*name).into(),
                description: (*description).into(),
                category: (*category).into(),
                is_applied: Self::is_applied(id),
            })
            .collect()
    }

    pub fn name(id: &str) -> String {
        Self::all()
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| t.name)
            .unwrap_or_else(|| id.to_string())
    }

    pub fn is_applied(id: &str) -> bool {
        match id {
            "GameDvr" => {
                reg_read_dword(HKEY_CURRENT_USER, "System\\GameConfigStore", "GameDVR_Enabled") == Some(0)
            }
            "VisualEffects" => {
                reg_read_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VisualEffects",
                    "VisualFXSetting",
                ) == Some(2)
            }
            "Telemetry" => {
                reg_read_dword(
                    HKEY_LOCAL_MACHINE,
                    "SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection",
                    "AllowTelemetry",
                ) == Some(0)
            }
            "Hibernate" => hibernate_enabled() == Some(false),
            "UltimatePower" => active_scheme()
                .map(|s| s.to_lowercase().contains("e9a42b02"))
                .unwrap_or(false),
            "HighPerformance" => active_scheme()
                .map(|s| s.to_lowercase().contains("8c5e7fda"))
                .unwrap_or(false),
            "BlackWallpaper" => reg_read_string(HKEY_CURRENT_USER, "Control Panel\\Desktop", "WallPaper")
                .map(|w| w.eq_ignore_ascii_case(&black_wallpaper_path().display().to_string()))
                .unwrap_or(false),
            "Transparency" => {
                reg_read_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                    "EnableTransparency",
                ) == Some(0)
            }
            "Animations" => animations_disabled(),
            "Thumbnails" => {
                reg_read_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
                    "IconsOnly",
                ) == Some(1)
            }
            "NetworkThrottling" => crate::utilities::network_throttling_disabled(),
            _ => false,
        }
    }

    pub fn apply(id: &str) -> ActionReport {
        let mut report = ActionReport::default();
        let name = Self::name(id);
        let result: std::result::Result<(), String> = match id {
            "GameDvr" => (|| {
                reg_write_dword(HKEY_CURRENT_USER, "System\\GameConfigStore", "GameDVR_Enabled", 0)?;
                reg_write_dword(
                    HKEY_LOCAL_MACHINE,
                    "SOFTWARE\\Policies\\Microsoft\\Windows\\GameDVR",
                    "AllowGameDVR",
                    0,
                )
            })(),
            "VisualEffects" => reg_write_dword(
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VisualEffects",
                "VisualFXSetting",
                2,
            ),
            "Telemetry" => reg_write_dword(
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection",
                "AllowTelemetry",
                0,
            ),
            "Hibernate" => command_checked("powercfg", &["-h", "off"]),
            "UltimatePower" => (|| {
                let _ = run_command("powercfg", &["-duplicatescheme", "e9a42b02-d5df-448d-aa00-03f14749eb61"]);
                command_checked("powercfg", &["-setactive", "e9a42b02-d5df-448d-aa00-03f14749eb61"])
            })(),
            "HighPerformance" => command_checked(
                "powercfg",
                &["-setactive", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"],
            ),
            "BlackWallpaper" => apply_black_wallpaper(),
            "Transparency" => reg_write_dword(
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                "EnableTransparency",
                0,
            ),
            "Animations" => set_animations(false),
            "Thumbnails" => (|| {
                reg_write_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
                    "IconsOnly",
                    1,
                )?;
                reg_write_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
                    "TaskbarAnimations",
                    0,
                )
            })(),
            "NetworkThrottling" => crate::utilities::set_network_throttling_disabled(true),
            _ => Err("Unknown tweak.".into()),
        };

        match result {
            Ok(()) => report.add(&name, "applied", true, ""),
            Err(err) => report.add(&name, "apply tweak", false, &err),
        }
        report
    }

    pub fn revert(id: &str) -> ActionReport {
        let mut report = ActionReport::default();
        let name = Self::name(id);
        let result: std::result::Result<(), String> = match id {
            "GameDvr" => (|| {
                reg_write_dword(HKEY_CURRENT_USER, "System\\GameConfigStore", "GameDVR_Enabled", 1)?;
                reg_delete_value(
                    HKEY_LOCAL_MACHINE,
                    "SOFTWARE\\Policies\\Microsoft\\Windows\\GameDVR",
                    "AllowGameDVR",
                )
            })(),
            "VisualEffects" => reg_write_dword(
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VisualEffects",
                "VisualFXSetting",
                0,
            ),
            "Telemetry" => reg_delete_value(
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection",
                "AllowTelemetry",
            ),
            "Hibernate" => command_checked("powercfg", &["-h", "on"]),
            "UltimatePower" | "HighPerformance" => command_checked(
                "powercfg",
                &["-setactive", "381b4222-f694-41f0-9685-ff5bb260df2e"],
            ),
            "BlackWallpaper" => revert_black_wallpaper(),
            "Transparency" => reg_write_dword(
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                "EnableTransparency",
                1,
            ),
            "Animations" => set_animations(true),
            "Thumbnails" => (|| {
                reg_write_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
                    "IconsOnly",
                    0,
                )?;
                reg_write_dword(
                    HKEY_CURRENT_USER,
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
                    "TaskbarAnimations",
                    1,
                )
            })(),
            "NetworkThrottling" => crate::utilities::set_network_throttling_disabled(false),
            _ => Err("Unknown tweak.".into()),
        };

        match result {
            Ok(()) => report.add(&name, "reverted", true, ""),
            Err(err) => report.add(&name, "revert tweak", false, &err),
        }
        report
    }
}

fn command_checked(program: &str, args: &[&str]) -> std::result::Result<(), String> {
    let (exit, output) = run_command(program, args);
    if exit == 0 {
        Ok(())
    } else {
        Err(format!("{} failed ({}): {}", program, exit, output.trim()))
    }
}

fn hibernate_enabled() -> Option<bool> {
    reg_read_dword(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Control\\Power",
        "HibernateEnabled",
    )
    .map(|v| v != 0)
}

fn active_scheme() -> Option<String> {
    let (exit, output) = run_command("powercfg", &["-getactivescheme"]);
    if exit == 0 {
        Some(output)
    } else {
        None
    }
}

fn black_wallpaper_path() -> std::path::PathBuf {
    program_data_dir().join("black.png")
}

const BLACK_PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

fn apply_black_wallpaper() -> std::result::Result<(), String> {
    let path = black_wallpaper_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create data folder: {}", e))?;
    }
    if !path.exists() {
        let bytes = decode_base64(BLACK_PNG_BASE64);
        std::fs::write(&path, bytes).map_err(|e| format!("Cannot write wallpaper: {}", e))?;
    }
    let original = reg_read_string(HKEY_CURRENT_USER, "Control Panel\\Desktop", "WallPaper").unwrap_or_default();
    let new_path = path.display().to_string();
    if !original.eq_ignore_ascii_case(&new_path) {
        let _ = reg_write_string(
            HKEY_CURRENT_USER,
            "Software\\TothBoost\\Tweaks",
            "Wallpaper",
            &original,
        );
    }
    set_wallpaper(&new_path)
}

fn revert_black_wallpaper() -> std::result::Result<(), String> {
    let original = reg_read_string(HKEY_CURRENT_USER, "Software\\TothBoost\\Tweaks", "Wallpaper")
        .unwrap_or_default();
    if !original.is_empty() && std::path::Path::new(&original).exists() {
        set_wallpaper(&original)
    } else {
        set_wallpaper("")
    }
}

fn set_wallpaper(path: &str) -> std::result::Result<(), String> {
    let wide = to_wide(path);
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut std::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("SystemParametersInfo failed: {}", e))
    }
}

#[repr(C)]
struct AnimationInfo {
    cb_size: u32,
    min_animate: i32,
}

fn animations_disabled() -> bool {
    let mut info = AnimationInfo {
        cb_size: std::mem::size_of::<AnimationInfo>() as u32,
        min_animate: 1,
    };
    unsafe {
        if SystemParametersInfoW(
            SPI_GETANIMATION,
            std::mem::size_of::<AnimationInfo>() as u32,
            Some(&mut info as *mut _ as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_err()
        {
            return false;
        }
    }
    info.min_animate == 0
}

fn set_animations(enable: bool) -> std::result::Result<(), String> {
    let info = AnimationInfo {
        cb_size: std::mem::size_of::<AnimationInfo>() as u32,
        min_animate: if enable { 1 } else { 0 },
    };
    unsafe {
        SystemParametersInfoW(
            SPI_SETANIMATION,
            std::mem::size_of::<AnimationInfo>() as u32,
            Some(&info as *const _ as *mut std::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("SystemParametersInfo failed: {}", e))
    }
}

fn decode_base64(input: &str) -> Vec<u8> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in input.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() {
            continue;
        }
        let Some(index) = TABLE.iter().position(|&c| c == ch) else {
            continue;
        };
        buffer = (buffer << 6) | index as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    out
}
