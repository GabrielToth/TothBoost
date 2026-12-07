#![allow(dead_code)]
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum RiskLevel {
    Protected,
    Warning,
    Recommended,
    Optional,
    Info,
}

impl RiskLevel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Protected => "CRITICAL - Protected",
            Self::Warning => "Caution",
            Self::Recommended => "Recommended for Gaming",
            Self::Optional => "Optional",
            Self::Info => "Unclassified",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value.to_lowercase().as_str() {
            "protected" | "critico" | "crítico" => Self::Protected,
            "warn" | "warning" | "cautela" => Self::Warning,
            "recommended" | "recomendado" => Self::Recommended,
            "optional" | "opcional" => Self::Optional,
            _ => Self::Info,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessItem {
    pub pid: u32,
    pub name: String,
    pub memory_mb: u64,
    pub cpu_percent: f32,
    pub io_read_kbs: f32,
    pub io_write_kbs: f32,
    pub path: String,
    pub is_protected: bool,
}

impl ProcessItem {
    pub fn protection_label(&self) -> &'static str {
        if self.is_protected {
            "PROTECTED"
        } else {
            "Allowed"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceItem {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub image_path: String,
    pub start_type: u32,
    pub status: String,
    pub risk: RiskLevel,
    pub risk_reason: String,
    pub category: String,
    pub is_driver: bool,
    pub is_protected: bool,
}

impl ServiceItem {
    /// On = enabled (has a startup type other than Disabled).
    pub fn is_on(&self) -> bool {
        self.start_type != 4
    }

    pub fn start_label(&self) -> &'static str {
        match self.start_type {
            0 => "Boot Start",
            1 => "System Start",
            2 => "Automatic",
            3 => "Manual",
            4 => "Disabled",
            _ => "Unknown",
        }
    }

    pub fn is_running(&self) -> bool {
        self.status == "Running"
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum StartupKind {
    Registry,
    File,
    /// Logon or boot scheduled task. Disable uses `schtasks /Change /Disable`.
    ScheduledTask,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupItem {
    pub name: String,
    pub location: String,
    pub kind: StartupKind,
    /// "HKLM" or "HKCU" for registry entries.
    pub hive: String,
    /// Registry subkey (without hive) for registry entries.
    pub key_path: String,
    pub command: String,
    /// Absolute file path for Startup-folder entries.
    pub file_path: String,
    pub is_enabled: bool,
    /// True when the entry is held in TothBoost's reversible quarantine.
    #[serde(default)]
    pub disabled_by_tothboost: bool,
}

impl StartupItem {
    /// UI-facing enabled flag: `is_enabled` reflects the live Windows state,
    /// while `disabled_by_tothboost` marks entries held in TothBoost quarantine.
    pub fn is_on(&self) -> bool {
        self.is_enabled && !self.disabled_by_tothboost
    }

    pub fn status_label(&self) -> &'static str {
        if self.disabled_by_tothboost {
            "Disabled (Quarantine)"
        } else if !self.is_enabled {
            "Disabled"
        } else {
            "Active"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskItem {
    pub full_path: String,
    pub name: String,
    pub author: String,
    pub is_enabled: bool,
}

impl ScheduledTaskItem {
    pub fn state_label(&self) -> &'static str {
        if self.is_enabled {
            "Enabled"
        } else {
            "Disabled"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub is_applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ActionReport {
    pub total_actions: usize,
    pub success_count: usize,
    pub error_count: usize,
    pub messages: Vec<String>,
}

impl ActionReport {
    pub fn add(&mut self, target: &str, action: &str, success: bool, details: &str) {
        self.total_actions += 1;
        if success {
            self.success_count += 1;
        } else {
            self.error_count += 1;
        }
        if details.is_empty() {
            self.messages.push(format!(
                "[{}] {} - {}",
                if success { "OK" } else { "FAIL" },
                target,
                action
            ));
        } else {
            self.messages.push(format!(
                "[{}] {} - {}: {}",
                if success { "OK" } else { "FAIL" },
                target,
                action,
                details
            ));
        }
    }

    pub fn merge(&mut self, other: ActionReport) {
        self.total_actions += other.total_actions;
        self.success_count += other.success_count;
        self.error_count += other.error_count;
        self.messages.extend(other.messages);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileMeta {
    pub name: String,
    pub created_unix: i64,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub last_saved_unix: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileDocument {
    pub current: String,
    pub profiles: Vec<ProfileMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileServiceState {
    pub name: String,
    pub start_kind: u32,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileTaskState {
    pub full_path: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileStartupState {
    pub name: String,
    pub disabled_by_tothboost: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileTweakState {
    pub id: String,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileCapture {
    pub name: String,
    pub captured_unix: i64,
    pub services: Vec<ProfileServiceState>,
    pub tasks: Vec<ProfileTaskState>,
    pub startups: Vec<ProfileStartupState>,
    pub tweaks: Vec<ProfileTweakState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestorePointItem {
    #[serde(rename = "SequenceNumber", default)]
    pub sequence_number: i64,
    #[serde(rename = "Description", default)]
    pub description: String,
    #[serde(rename = "RestorePointType", default)]
    pub restore_point_type: serde_json::Value,
    #[serde(rename = "CreationTime", default)]
    pub creation_time: String,
}

impl RestorePointItem {
    pub fn type_label(&self) -> String {
        match &self.restore_point_type {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    }
}
