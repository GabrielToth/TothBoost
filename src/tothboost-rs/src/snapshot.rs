use crate::models::{
    ActionReport, ScheduledTaskItem, ServiceItem, StartupItem, TweakItem,
};
use crate::profile::ProfileService;
use crate::tasks::TaskScanner;
use crate::tweaks::TweakCatalog;
use crate::util::{now_unix, program_data_dir};
use crate::startup::StartupScanner;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SnapshotDocument {
    pub name: String,
    pub created_unix: i64,
    pub host: String,
    pub services: Vec<crate::models::ProfileServiceState>,
    pub tasks: Vec<crate::models::ProfileTaskState>,
    pub startups: Vec<crate::models::ProfileStartupState>,
    pub tweaks: Vec<crate::models::ProfileTweakState>,
}

pub struct SnapshotService;

impl SnapshotService {
    pub fn root() -> PathBuf {
        let path = program_data_dir().join("Snapshots");
        let _ = std::fs::create_dir_all(&path);
        path
    }

    pub fn baseline_exists() -> bool {
        Self::root().join("baseline.json").exists()
    }

    fn path(name: &str) -> PathBuf {
        Self::root().join(format!("{}.json", name))
    }

    /// Creates the baseline once; never overwrites an existing baseline.
    pub fn ensure_baseline(
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) -> bool {
        if Self::baseline_exists() {
            return false;
        }
        Self::create("baseline", services, tasks, startups, tweaks);
        true
    }

    pub fn create(
        name: &str,
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) {
        let path = Self::path(name);
        if path.exists() && name == "baseline" {
            return;
        }
        let capture = ProfileService::capture_from_system(name, services, tasks, startups, tweaks);
        let doc = SnapshotDocument {
            name: name.into(),
            created_unix: now_unix(),
            host: std::env::var("COMPUTERNAME").unwrap_or_default(),
            services: capture.services,
            tasks: capture.tasks,
            startups: capture.startups,
            tweaks: capture.tweaks,
        };
        if let Ok(json) = serde_json::to_string_pretty(&doc) {
            let _ = std::fs::create_dir_all(Self::root());
            let _ = std::fs::write(path, json);
        }
    }

    pub fn load(name: &str) -> Option<SnapshotDocument> {
        let text = std::fs::read_to_string(Self::path(name)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn restore(
        name: &str,
        current_services: &[ServiceItem],
        current_tasks: &[ScheduledTaskItem],
        current_startups: &[StartupItem],
    ) -> ActionReport {
        let mut report = ActionReport::default();
        let Some(doc) = Self::load(name) else {
            report.add("Snapshot", "restore", false, &format!("Snapshot '{}' not found.", name));
            return report;
        };

        for saved in &doc.services {
            let Some(current) = current_services
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(&saved.name))
            else {
                continue;
            };
            if current.is_protected {
                continue;
            }
            if current.start_type != saved.start_kind {
                match crate::service::ServiceManager::set_start_u32(&saved.name, saved.start_kind) {
                    Ok(()) => report.add(
                        &saved.name,
                        &format!("startup set to {}", saved.start_kind),
                        true,
                        "",
                    ),
                    Err(err) => report.add(&saved.name, "restore service", false, &err),
                }
            }
            if saved.running && !current.is_running() {
                match crate::service::ServiceManager::start(&saved.name) {
                    Ok(()) => report.add(&saved.name, "started", true, ""),
                    Err(err) => report.add(&saved.name, "start service", false, &err),
                }
            } else if !saved.running && current.is_running() {
                match crate::service::ServiceManager::stop(&saved.name) {
                    Ok(()) => report.add(&saved.name, "stopped", true, ""),
                    Err(err) => report.add(&saved.name, "stop service", false, &err),
                }
            }
        }

        for saved in &doc.tasks {
            let Some(current) = current_tasks
                .iter()
                .find(|t| t.full_path.eq_ignore_ascii_case(&saved.full_path))
            else {
                continue;
            };
            if current.is_enabled != saved.enabled {
                match TaskScanner::set_enabled(&saved.full_path, saved.enabled) {
                    Ok(()) => report.add(
                        &saved.name_or_path(),
                        if saved.enabled { "enabled" } else { "disabled" },
                        true,
                        "",
                    ),
                    Err(err) => report.add(&saved.full_path, "restore task", false, &err),
                }
            }
        }

        for current in current_startups {
            let was_present = doc.startups.iter().any(|s| s.name.eq_ignore_ascii_case(&current.name));
            let should_disable = !was_present;
            if current.disabled_by_tothboost != should_disable {
                match StartupScanner::set_disabled(current, should_disable) {
                    Ok(()) => report.add(
                        &current.name,
                        if should_disable { "disabled" } else { "enabled" },
                        true,
                        "",
                    ),
                    Err(err) => report.add(&current.name, "restore startup", false, &err),
                }
            }
        }

        for tweak in TweakCatalog::all() {
            let was_applied = doc.tweaks.iter().any(|t| t.id == tweak.id && t.applied);
            let now_applied = tweak.is_applied;
            if was_applied != now_applied {
                let result = if was_applied {
                    TweakCatalog::apply(&tweak.id)
                } else {
                    TweakCatalog::revert(&tweak.id)
                };
                report.merge(result);
            }
        }

        report
    }
}

impl crate::models::ProfileTaskState {
    pub fn name_or_path(&self) -> String {
        self.full_path
            .trim_end_matches('\\')
            .rsplit('\\')
            .next()
            .unwrap_or(&self.full_path)
            .to_string()
    }
}
