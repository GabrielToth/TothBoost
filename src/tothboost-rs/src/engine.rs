use crate::models::{
    ActionReport, RiskLevel, ScheduledTaskItem, ServiceItem, StartupItem, TweakItem,
};
use crate::profile::ProfileService;
use crate::restore::RestorePointService;
use crate::service::ServiceManager;
use crate::snapshot::SnapshotService;
use crate::startup::StartupScanner;
use crate::tasks::TaskScanner;
use crate::tweaks::TweakCatalog;

pub struct BoostEngine;

impl BoostEngine {
    /// First-run setup: creates a Windows restore point and marks the machine initialized.
    /// Baseline capture is done by the caller once the scan results are available.
    pub fn initial_setup() -> (bool, String) {
        let (ok, message) = RestorePointService::create_initial_point();
        if ok {
            RestorePointService::mark_initialized();
        }
        (ok, message)
    }

    pub fn ensure_baseline(
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) {
        if SnapshotService::ensure_baseline(services, tasks, startups, tweaks) {
            let capture = ProfileService::capture_from_system("Default", services, tasks, startups, tweaks);
            ProfileService::save_capture(&capture);
            ProfileService::mark_saved("Default");
        }
    }

    pub fn capture_profile(
        name: &str,
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) -> ActionReport {
        let mut report = ActionReport::default();
        Self::ensure_baseline(services, tasks, startups, tweaks);
        let capture = ProfileService::capture_from_system(name, services, tasks, startups, tweaks);
        ProfileService::save_capture(&capture);
        ProfileService::mark_saved(name);
        report.add(
            &format!("Profile: {}", name),
            "saved",
            true,
            "Current state captured into profile.",
        );
        report
    }

    pub fn apply_profile(
        name: &str,
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) -> ActionReport {
        let mut report = ActionReport::default();
        Self::ensure_baseline(services, tasks, startups, tweaks);
        let Some(capture) = ProfileService::load_capture(name) else {
            report.add(
                name,
                "load profile",
                false,
                "Profile not found or contains no saved data.",
            );
            return report;
        };

        for saved in &capture.services {
            let Some(current) = services
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(&saved.name))
            else {
                continue;
            };
            if current.is_protected {
                continue;
            }
            if saved.start_kind == 4 {
                if current.start_type != 4 || current.is_running() {
                    report.merge(Self::disable_services(&[current.name.clone()], services));
                }
            } else if current.start_type != saved.start_kind {
                report.merge(Self::enable_services(
                    &[current.name.clone()],
                    saved.start_kind,
                    services,
                ));
            }
        }

        for saved in &capture.tasks {
            let Some(current) = tasks.iter().find(|t| t.full_path.eq_ignore_ascii_case(&saved.full_path)) else {
                continue;
            };
            if current.is_enabled != saved.enabled {
                match TaskScanner::set_enabled(&saved.full_path, saved.enabled) {
                    Ok(()) => report.add(
                        &saved.full_path,
                        if saved.enabled { "enabled" } else { "disabled" },
                        true,
                        "",
                    ),
                    Err(err) => report.add(&saved.full_path, "apply task profile", false, &err),
                }
            }
        }

        for saved in &capture.startups {
            let Some(current) = startups
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(&saved.name))
            else {
                continue;
            };
            if current.disabled_by_tothboost != saved.disabled_by_tothboost {
                match StartupScanner::set_disabled(current, saved.disabled_by_tothboost) {
                    Ok(()) => report.add(
                        &current.name,
                        if saved.disabled_by_tothboost { "disabled" } else { "enabled" },
                        true,
                        "",
                    ),
                    Err(err) => report.add(&current.name, "apply startup profile", false, &err),
                }
            }
        }

        for saved in &capture.tweaks {
            if let Some(tweak) = tweaks.iter().find(|t| t.id == saved.id) {
                if tweak.is_applied != saved.applied {
                    let res = if saved.applied {
                        TweakCatalog::apply(&saved.id)
                    } else {
                        TweakCatalog::revert(&saved.id)
                    };
                    report.merge(res);
                }
            }
        }

        ProfileService::select(name);
        report
    }

    pub fn disable_services(names: &[String], services: &[ServiceItem]) -> ActionReport {
        let mut report = ActionReport::default();
        if names.is_empty() {
            report.add("Selection", "no changes", true, "No items selected.");
            return report;
        }
        for name in names {
            let service = services.iter().find(|s| s.name == *name);
            if service.map(|s| s.is_protected).unwrap_or(false) {
                report.add(
                    name,
                    "blocked",
                    false,
                    "Protected service - disabling may damage Windows.",
                );
                continue;
            }
            if service.map(|s| s.start_type == 4 && !s.is_running()).unwrap_or(false) {
                report.add(name, "already disabled", true, "");
                continue;
            }
            match ServiceManager::disable(name) {
                Ok(()) => {
                    report.add(name, "disabled", true, "");
                    if service.map(|s| s.is_running()).unwrap_or(false) {
                        match ServiceManager::stop(name) {
                            Ok(()) => report.add(name, "stopped", true, ""),
                            Err(err) => report.add(name, "stop service", false, &err),
                        }
                    }
                }
                Err(err) => report.add(name, "disable service", false, &err),
            }
        }
        report
    }

    pub fn enable_services(
        names: &[String],
        target_start: u32,
        services: &[ServiceItem],
    ) -> ActionReport {
        let mut report = ActionReport::default();
        if names.is_empty() {
            report.add("Selection", "no changes", true, "No items selected.");
            return report;
        }
        for name in names {
            let service = services.iter().find(|s| s.name == *name);
            if service.map(|s| s.is_protected).unwrap_or(false) {
                report.add(name, "blocked", false, "Protected service.");
                continue;
            }
            match ServiceManager::set_start_u32(name, target_start) {
                Ok(()) => {
                    report.add(name, &format!("enabled ({})", start_label(target_start)), true, "");
                    match ServiceManager::start(name) {
                        Ok(()) => report.add(name, "started", true, ""),
                        Err(err) => report.add(name, "start service", false, &err),
                    }
                }
                Err(err) => report.add(name, "enable service", false, &err),
            }
        }
        report
    }

    pub fn apply_game_profile(services: &[ServiceItem]) -> ActionReport {
        let names: Vec<String> = services
            .iter()
            .filter(|s| s.risk == RiskLevel::Recommended && !s.is_protected)
            .map(|s| s.name.clone())
            .collect();
        Self::disable_services(&names, services)
    }

    pub fn restore_baseline(
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) -> ActionReport {
        Self::ensure_baseline(services, tasks, startups, tweaks);
        SnapshotService::restore("baseline", services, tasks, startups)
    }
}

fn start_label(start: u32) -> &'static str {
    match start {
        0 => "Boot",
        1 => "System",
        2 => "Automatic",
        3 => "Manual",
        4 => "Disabled",
        _ => "Unknown",
    }
}
