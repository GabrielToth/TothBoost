use crate::models::RestorePointItem;
use crate::util::{format_unix, reg_read_dword, reg_write_dword, run_powershell};
use serde_json::Value;

use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const MARKER_KEY: &str = "SOFTWARE\\TothBoost";

pub struct RestorePointService;

impl RestorePointService {
    pub fn is_initialized() -> bool {
        reg_read_dword(HKEY_LOCAL_MACHINE, MARKER_KEY, "Initialized") == Some(1)
    }

    pub fn mark_initialized() {
        let _ = reg_write_dword(HKEY_LOCAL_MACHINE, MARKER_KEY, "Initialized", 1);
        let _ = crate::util::reg_write_string(
            HKEY_LOCAL_MACHINE,
            MARKER_KEY,
            "InitializedAt",
            &format_unix(crate::util::now_unix()),
        );
    }

    pub fn create_initial_point() -> (bool, String) {
        if Self::is_initialized() {
            return (true, "First run already completed on this computer.".into());
        }
        Self::create_point("Initial Baseline")
    }

    pub fn create_point(description: &str) -> (bool, String) {
        let desc = if description.trim().is_empty() {
            "TothBoost - Safety Point".to_string()
        } else {
            format!("TothBoost - {}", description.trim())
        };
        let escaped = desc.replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference='Continue';\
             try {{ Enable-ComputerRestore -Drive 'C:\\' -ErrorAction SilentlyContinue | Out-Null }} catch {{ }};\
             try {{ Checkpoint-Computer -Description '{}' -RestorePointType 'MODIFY_SETTINGS' -ErrorAction Stop; 'OK' }} catch {{ 'FAIL: ' + $_.Exception.Message }}",
            escaped
        );
        let (_, output) = run_powershell(&script);
        if output.contains("OK") {
            (true, format!("System Restore Point '{}' created successfully.", desc))
        } else {
            let message = output.trim();
            (
                false,
                format!(
                    "Could not create restore point: {}",
                    if message.is_empty() { "PowerShell did not return output." } else { message }
                ),
            )
        }
    }

    pub fn list_points() -> Vec<RestorePointItem> {
        let script = "Get-ComputerRestorePoint -ErrorAction SilentlyContinue | Select-Object SequenceNumber, Description, EventType, RestorePointType, CreationTime | ConvertTo-Json -Compress";
        let (exit, output) = run_powershell(script);
        if exit != 0 || output.trim().is_empty() {
            return Vec::new();
        }
        let trimmed = output.trim();
        let start = trimmed.find('[').or_else(|| trimmed.find('{'));
        let Some(start) = start else {
            return Vec::new();
        };
        let mut points: Vec<RestorePointItem> = match serde_json::from_str::<Value>(&trimmed[start..]) {
            Ok(Value::Array(values)) => values
                .iter()
                .filter_map(|v| serde_json::from_value::<RestorePointItem>(v.clone()).ok())
                .collect(),
            Ok(value @ Value::Object(_)) => serde_json::from_value(value)
                .map(|p| vec![p])
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        for point in points.iter_mut() {
            point.creation_time = prettify_date(&point.creation_time);
        }
        points.sort_by(|a, b| b.sequence_number.cmp(&a.sequence_number));
        points
    }

    pub fn restore_to_point(sequence: i64) -> (bool, String) {
        let script = format!(
            "try {{ Restore-Computer -RestorePoint {} -Confirm:$false; 'OK' }} catch {{ 'FAIL: ' + $_.Exception.Message }}",
            sequence
        );
        let (_, output) = run_powershell(&script);
        if output.contains("OK") {
            (
                true,
                format!(
                    "System restoration to point #{} initiated. Computer will restart.",
                    sequence
                ),
            )
        } else {
            (false, format!("Could not initiate restoration: {}", output.trim()))
        }
    }

    pub fn delete_point(sequence: i64) -> (bool, String) {
        let script = format!(
            "try {{ Get-WmiObject -Class SystemRestore | Where-Object {{ $_.SequenceNumber -eq {} }} | ForEach-Object {{ $_.Delete() }}; 'OK' }} catch {{ 'FAIL: ' + $_.Exception.Message }}",
            sequence
        );
        let (_, output) = run_powershell(&script);
        if output.contains("OK") {
            (true, format!("Restore point #{} deleted successfully.", sequence))
        } else {
            (false, format!("Could not delete restore point: {}", output.trim()))
        }
    }
}

fn prettify_date(raw: &str) -> String {
    // Windows PowerShell serializes DateTime as "/Date(1699999999000)/".
    if let Some(inner) = raw.strip_prefix("/Date(") {
        let digits: String = inner.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
        if let Ok(ms) = digits.parse::<i64>() {
            return format_unix(ms / 1000);
        }
    }
    if raw.is_empty() {
        "-".into()
    } else {
        raw.to_string()
    }
}
