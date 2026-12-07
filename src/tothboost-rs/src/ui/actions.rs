use super::*;
use crate::engine::BoostEngine;
use crate::models::ActionReport;
use crate::power::ProcessController;
use crate::profile::ProfileService;
use crate::restore::RestorePointService;
use crate::startup::StartupScanner;
use crate::tasks::TaskScanner;
use crate::tweaks::TweakCatalog;
use crate::utilities;

impl App {
    pub fn execute(&mut self, action: Action) {
        match action {
            Action::Tab(tab) => {
                self.tab = tab;
                self.focus = Focus::None;
                if tab == Tab::Profiles && self.restore_points.is_empty() {
                    self.spawn_restore_points();
                }
            }
            Action::Focus(focus) => {
                self.focus = focus;
            }
            Action::Refresh(tab) => match tab {
                Tab::Processes => self.spawn_processes(false),
                Tab::Profiles => self.spawn_profiles(),
                Tab::Tweaks => self.reload_all(),
                _ => self.reload_all(),
            },
            Action::ToggleAutoRefresh => {
                self.auto_refresh = !self.auto_refresh;
                self.toast(
                    if self.auto_refresh {
                        "Auto-refresh enabled (2s)."
                    } else {
                        "Auto-refresh disabled."
                    },
                    false,
                );
            }
            Action::ToggleShowSystem => {
                self.show_system = !self.show_system;
            }
            Action::FilterSvc(filter) => {
                self.svc_filter = filter;
                self.scroll[Tab::Services.index()] = 0;
            }
            Action::FilterStartup(filter) => {
                self.startup_filter = filter;
                self.scroll[Tab::Startup.index()] = 0;
            }
            Action::FilterTask(filter) => {
                self.task_filter = filter;
                self.scroll[Tab::Tasks.index()] = 0;
            }
            Action::SelectAll(tab) => self.select_all(tab),
            Action::ToggleCheck(tab, key) => {
                let set = &mut self.checked[tab.index()];
                if !set.remove(&key) {
                    set.insert(key);
                }
            }

            Action::ProcKill(index) => {
                if let Some(p) = self.processes.get(index) {
                    if p.is_protected {
                        self.toast("Protected Windows process - kill blocked.", true);
                        return;
                    }
                    let pid = p.pid;
                    let name = p.name.clone();
                    self.confirm(
                        "End process",
                        format!("Kill '{}' (PID {})? Unsaved work will be lost.", name, pid),
                        Action::DoProcKill(vec![pid]),
                    );
                }
            }
            Action::ProcRestart(index) => {
                if let Some(p) = self.processes.get(index) {
                    if p.is_protected || p.path.is_empty() {
                        self.toast("This process cannot be restarted.", true);
                        return;
                    }
                    let pid = p.pid;
                    let name = p.name.clone();
                    self.confirm(
                        "Restart process",
                        format!("Restart '{}' (PID {})?", name, pid),
                        Action::DoProcRestart(vec![pid]),
                    );
                }
            }
            Action::ProcKillSelected => {
                let pids = self.selected_process_pids();
                if pids.is_empty() {
                    self.toast("No processes selected.", true);
                    return;
                }
                self.confirm(
                    "End selected processes",
                    format!("Kill {} selected process(es)?", pids.len()),
                    Action::DoProcKill(pids),
                );
            }
            Action::ProcRestartSelected => {
                let pids = self.selected_process_pids();
                if pids.is_empty() {
                    self.toast("No processes selected.", true);
                    return;
                }
                self.confirm(
                    "Restart selected processes",
                    format!("Restart {} selected process(es)?", pids.len()),
                    Action::DoProcRestart(pids),
                );
            }

            Action::StartupToggle(index) => {
                if let Some(item) = self.startups.get(index) {
                    let disable = !item.disabled_by_tothboost;
                    let name = item.name.clone();
                    let action = if disable {
                        Action::DoStartupDisable(vec![index])
                    } else {
                        Action::DoStartupEnable(vec![index])
                    };
                    self.confirm(
                        if disable { "Disable startup item" } else { "Enable startup item" },
                        format!(
                            "{} '{}'? {}",
                            if disable { "Disable" } else { "Enable" },
                            name,
                            if disable {
                                "The item is moved to a reversible quarantine (nothing is deleted)."
                            } else {
                                "The item is restored from quarantine."
                            }
                        ),
                        action,
                    );
                }
            }
            Action::StartupDisableSelected => {
                let indices = self.selected_startup_indices();
                if indices.is_empty() {
                    self.toast("No startup items selected.", true);
                    return;
                }
                self.confirm(
                    "Disable startup items",
                    format!(
                        "Disable {} startup item(s)? They are quarantined and can be re-enabled at any time.",
                        indices.len()
                    ),
                    Action::DoStartupDisable(indices),
                );
            }
            Action::StartupEnableSelected => {
                let indices = self.selected_startup_indices();
                if indices.is_empty() {
                    self.toast("No startup items selected.", true);
                    return;
                }
                self.confirm(
                    "Enable startup items",
                    format!("Restore {} item(s) from quarantine?", indices.len()),
                    Action::DoStartupEnable(indices),
                );
            }

            Action::SvcToggle(index) => {
                let Some(svc) = self.services.get(index) else { return };
                let name = svc.name.clone();
                if svc.is_protected {
                    self.toast("Protected service - modification blocked.", true);
                    return;
                }
                if svc.start_type == 4 {
                    self.confirm(
                        "Enable service",
                        format!(
                            "Enable '{}' with Manual startup? It will not run at boot unless needed.",
                            name
                        ),
                        Action::DoSvcEnable(vec![name]),
                    );
                } else {
                    self.confirm(
                        "Disable service",
                        format!(
                            "Disable '{}' and stop it? This is fully reversible from the baseline.",
                            name
                        ),
                        Action::DoSvcDisable(vec![name]),
                    );
                }
            }
            Action::SvcDisableSelected => {
                let names: Vec<String> = self
                    .services
                    .iter()
                    .filter(|s| self.checked[Tab::Services.index()].contains(&s.name))
                    .map(|s| s.name.clone())
                    .collect();
                if names.is_empty() {
                    self.toast("No services selected.", true);
                    return;
                }
                let protected = self
                    .services
                    .iter()
                    .filter(|s| self.checked[Tab::Services.index()].contains(&s.name) && s.is_protected)
                    .count();
                let mut message = format!("Disable {} service(s)?", names.len());
                if protected > 0 {
                    message.push_str(&format!(
                        "\n\n{} protected service(s) in the selection will be skipped.",
                        protected
                    ));
                }
                self.confirm("Disable services", message, Action::DoSvcDisable(names));
            }
            Action::SvcEnableSelected => {
                let names: Vec<String> = self
                    .services
                    .iter()
                    .filter(|s| self.checked[Tab::Services.index()].contains(&s.name))
                    .map(|s| s.name.clone())
                    .collect();
                if names.is_empty() {
                    self.toast("No services selected.", true);
                    return;
                }
                self.confirm(
                    "Enable services",
                    format!("Enable {} service(s) with Manual startup?", names.len()),
                    Action::DoSvcEnable(names),
                );
            }
            Action::SvcApplyGameProfile => {
                let count = self
                    .services
                    .iter()
                    .filter(|s| {
                        s.risk == crate::models::RiskLevel::Recommended && !s.is_protected
                    })
                    .count();
                self.confirm(
                    "Apply gaming profile",
                    format!(
                        "Disable {} service(s) classified as 'Recommended for Gaming'?\n\nProtected services are never touched and the original state is restored by 'Restore baseline'.",
                        count
                    ),
                    Action::DoApplyGameProfile,
                );
            }
            Action::SvcRestoreBaseline => {
                self.confirm(
                    "Restore baseline",
                    "Restore every saved setting from the baseline snapshot?\n\nServices, scheduled tasks, startup items and tweaks will return to the state captured before the first optimization.".into(),
                    Action::DoRestoreBaseline,
                );
            }

            Action::TaskToggle(index) => {
                if let Some(task) = self.tasks.get(index) {
                    let enable = !task.is_enabled;
                    let path = task.full_path.clone();
                    let action = if enable {
                        Action::DoTaskEnable(vec![path.clone()])
                    } else {
                        Action::DoTaskDisable(vec![path.clone()])
                    };
                    self.confirm(
                        if enable { "Enable task" } else { "Disable task" },
                        format!("{} scheduled task '{}'?", if enable { "Enable" } else { "Disable" }, path),
                        action,
                    );
                }
            }
            Action::TaskDisableSelected => {
                let paths = self.selected_task_paths();
                if paths.is_empty() {
                    self.toast("No tasks selected.", true);
                    return;
                }
                self.confirm(
                    "Disable tasks",
                    format!("Disable {} scheduled task(s)?", paths.len()),
                    Action::DoTaskDisable(paths),
                );
            }
            Action::TaskEnableSelected => {
                let paths = self.selected_task_paths();
                if paths.is_empty() {
                    self.toast("No tasks selected.", true);
                    return;
                }
                self.confirm(
                    "Enable tasks",
                    format!("Enable {} scheduled task(s)?", paths.len()),
                    Action::DoTaskEnable(paths),
                );
            }

            Action::TweakApply(index) => {
                if let Some(tweak) = self.tweaks.get(index) {
                    if tweak.is_applied {
                        return;
                    }
                    self.confirm(
                        "Apply tweak",
                        format!("Apply '{}'?\n\n{}", tweak.name, tweak.description),
                        Action::DoTweakApply(tweak.id.clone()),
                    );
                }
            }
            Action::TweakRevert(index) => {
                if let Some(tweak) = self.tweaks.get(index) {
                    if !tweak.is_applied {
                        return;
                    }
                    self.confirm(
                        "Revert tweak",
                        format!("Revert '{}' back to the Windows default?", tweak.name),
                        Action::DoTweakRevert(tweak.id.clone()),
                    );
                }
            }
            Action::CleanJunk => {
                self.confirm(
                    "Clean junk files",
                    "Scan temporary folders and delete junk files?\n\nOnly caches and temporary files are removed; personal files are never touched.".into(),
                    Action::DoCleanJunk,
                );
            }
            Action::TrimMemory => {
                self.execute(Action::DoTrimMemory);
            }
            Action::FlushDns => {
                self.execute(Action::DoFlushDns);
            }

            Action::ProfileCreate => {
                let name = self.new_profile.trim().to_string();
                if name.is_empty() {
                    self.toast("Type a profile name first.", true);
                    return;
                }
                let meta = ProfileService::create(&name);
                self.current_profile = meta.name.clone();
                self.new_profile.clear();
                self.spawn_profiles();
                self.toast(&format!("Profile '{}' created.", meta.name), false);
            }
            Action::ProfileSelect(index) => {
                if let Some(profile) = self.profiles.get(index) {
                    ProfileService::select(&profile.name);
                    self.current_profile = profile.name.clone();
                    self.toast(&format!("Active profile: {}", profile.name), false);
                }
            }
            Action::ProfileSave(index) => {
                if let Some(profile) = self.profiles.get(index) {
                    let name = profile.name.clone();
                    self.confirm(
                        "Save profile",
                        format!(
                            "Overwrite profile '{}' with the current state of services, tasks, startup items and tweaks?",
                            name
                        ),
                        Action::DoSaveProfile(name),
                    );
                }
            }
            Action::ProfileApply(index) => {
                if let Some(profile) = self.profiles.get(index) {
                    let name = profile.name.clone();
                    self.confirm(
                        "Apply profile",
                        format!(
                            "Apply profile '{}'?\n\nThis changes services, scheduled tasks, startup items and tweaks to the saved state.",
                            name
                        ),
                        Action::DoApplyProfile(name),
                    );
                }
            }
            Action::ProfileDelete(index) => {
                if let Some(profile) = self.profiles.get(index) {
                    if profile.is_default {
                        self.toast("The Default profile cannot be deleted.", true);
                        return;
                    }
                    let name = profile.name.clone();
                    self.confirm(
                        "Delete profile",
                        format!("Delete profile '{}'? The saved capture file is removed.", name),
                        Action::DoDeleteProfile(name),
                    );
                }
            }

            Action::RpCreate => {
                let description = if self.new_restore.trim().is_empty() {
                    "Manual checkpoint".to_string()
                } else {
                    self.new_restore.trim().to_string()
                };
                self.confirm(
                    "Create restore point",
                    format!("Create a Windows System Restore Point named '{}'?", description),
                    Action::DoCreateRestore(description),
                );
            }
            Action::RpRefresh => {
                self.spawn_restore_points();
                self.toast("Refreshing restore points...", false);
            }
            Action::RpRestore(index) => {
                if let Some(point) = self.restore_points.get(index) {
                    let seq = point.sequence_number;
                    self.confirm(
                        "Restore Windows",
                        format!(
                            "Restore the computer to point #{} ({})?\n\nWindows will restart after the restoration. Close your documents first.",
                            seq, point.description
                        ),
                        Action::DoRestorePoint(seq),
                    );
                }
            }
            Action::RpDelete(index) => {
                if let Some(point) = self.restore_points.get(index) {
                    let seq = point.sequence_number;
                    self.confirm(
                        "Delete restore point",
                        format!("Delete restore point #{} ({})?", seq, point.description),
                        Action::DoDeleteRestore(seq),
                    );
                }
            }

            Action::CheckUpdates => {
                self.run_job("Checking GitHub for updates...", || {
                    JobResult::Update(Box::new(utilities::check_for_updates()))
                });
            }
            Action::OpenUrl(url) => utilities::open_url(&url),

            Action::ModalYes => {
                let pending = self.modal.as_mut().and_then(|m| m.pending.take());
                self.modal = None;
                if let Some(action) = pending {
                    self.execute(action);
                }
            }
            Action::ModalNo | Action::ModalClose => {
                self.modal = None;
            }

            // -------- confirmed internal actions --------
            Action::DoProcKill(pids) => {
                if pids.is_empty() {
                    self.toast("No processes selected.", true);
                    return;
                }
                self.run_job("Killing process(es)...", move || {
                    let mut report = ActionReport::default();
                    for pid in pids {
                        match ProcessController::kill_process(pid) {
                            Ok(()) => report.add(&format!("PID {}", pid), "killed", true, ""),
                            Err(err) => report.add(&format!("PID {}", pid), "kill", false, &err),
                        }
                    }
                    JobResult::Report("Kill process".into(), report, Refresh::Processes)
                });
            }
            Action::DoProcRestart(pids) => {
                let targets: Vec<(u32, String, bool)> = self
                    .processes
                    .iter()
                    .filter(|p| pids.contains(&p.pid))
                    .map(|p| (p.pid, p.path.clone(), p.is_protected))
                    .collect();
                if targets.is_empty() {
                    self.toast("No processes selected.", true);
                    return;
                }
                self.run_job("Restarting process(es)...", move || {
                    let mut report = ActionReport::default();
                    for (pid, path, protected) in targets {
                        match ProcessController::restart_process(pid, &path, protected) {
                            Ok(()) => report.add(&format!("PID {}", pid), "restarted", true, ""),
                            Err(err) => report.add(&format!("PID {}", pid), "restart", false, &err),
                        }
                    }
                    JobResult::Report("Restart process".into(), report, Refresh::Processes)
                });
            }
            Action::DoStartupDisable(indices) => {
                let items: Vec<crate::models::StartupItem> = indices
                    .iter()
                    .filter_map(|i| self.startups.get(*i).cloned())
                    .collect();
                self.run_job("Disabling startup items...", move || {
                    let mut report = ActionReport::default();
                    for item in items {
                        match StartupScanner::set_disabled(&item, true) {
                            Ok(()) => report.add(&item.name, "disabled (quarantine)", true, ""),
                            Err(err) => report.add(&item.name, "disable", false, &err),
                        }
                    }
                    JobResult::Report("Disable startup items".into(), report, Refresh::All)
                });
            }
            Action::DoStartupEnable(indices) => {
                let items: Vec<crate::models::StartupItem> = indices
                    .iter()
                    .filter_map(|i| self.startups.get(*i).cloned())
                    .collect();
                self.run_job("Restoring startup items...", move || {
                    let mut report = ActionReport::default();
                    for item in items {
                        match StartupScanner::set_disabled(&item, false) {
                            Ok(()) => report.add(&item.name, "enabled (restored)", true, ""),
                            Err(err) => report.add(&item.name, "enable", false, &err),
                        }
                    }
                    JobResult::Report("Enable startup items".into(), report, Refresh::All)
                });
            }
            Action::DoSvcDisable(names) => {
                let services = self.services.clone();
                self.run_job("Disabling services...", move || {
                    let report = BoostEngine::disable_services(&names, &services);
                    JobResult::Report("Disable services".into(), report, Refresh::All)
                });
            }
            Action::DoSvcEnable(names) => {
                let services = self.services.clone();
                self.run_job("Enabling services...", move || {
                    let report = BoostEngine::enable_services(&names, 3, &services);
                    JobResult::Report("Enable services".into(), report, Refresh::All)
                });
            }
            Action::DoTaskDisable(paths) => {
                self.run_job("Disabling scheduled tasks...", move || {
                    let mut report = ActionReport::default();
                    for path in paths {
                        match TaskScanner::set_enabled(&path, false) {
                            Ok(()) => report.add(&path, "disabled", true, ""),
                            Err(err) => report.add(&path, "disable", false, &err),
                        }
                    }
                    JobResult::Report("Disable scheduled tasks".into(), report, Refresh::All)
                });
            }
            Action::DoTaskEnable(paths) => {
                self.run_job("Enabling scheduled tasks...", move || {
                    let mut report = ActionReport::default();
                    for path in paths {
                        match TaskScanner::set_enabled(&path, true) {
                            Ok(()) => report.add(&path, "enabled", true, ""),
                            Err(err) => report.add(&path, "enable", false, &err),
                        }
                    }
                    JobResult::Report("Enable scheduled tasks".into(), report, Refresh::All)
                });
            }
            Action::DoTweakApply(id) => {
                self.run_job("Applying tweak...", move || {
                    let report = TweakCatalog::apply(&id);
                    JobResult::Report("Apply tweak".into(), report, Refresh::All)
                });
            }
            Action::DoTweakRevert(id) => {
                self.run_job("Reverting tweak...", move || {
                    let report = TweakCatalog::revert(&id);
                    JobResult::Report("Revert tweak".into(), report, Refresh::All)
                });
            }
            Action::DoCleanJunk => {
                self.run_job("Cleaning junk files...", || {
                    let scan = utilities::scan_junk();
                    let result = utilities::clean_junk();
                    let mut report = ActionReport::default();
                    report.add(
                        "Junk files",
                        "cleaned",
                        result.errors == 0,
                        &format!(
                            "{} file(s) deleted, {} freed ({} files, {} found before cleaning{})",
                            result.files_deleted,
                            utilities::format_mb(result.bytes_freed),
                            scan.total_files,
                            utilities::format_mb(scan.total_bytes),
                            if result.errors > 0 {
                                format!(", {} locked/skipped", result.errors)
                            } else {
                                String::new()
                            }
                        ),
                    );
                    JobResult::Report("Clean junk files".into(), report, Refresh::None)
                });
            }
            Action::DoTrimMemory => {
                self.run_job("Trimming working sets...", || {
                    let result = utilities::trim_memory();
                    let mut report = ActionReport::default();
                    report.add(
                        "Memory",
                        "trimmed",
                        true,
                        &format!(
                            "{} process(es) trimmed, {} released",
                            result.processes_trimmed,
                            utilities::format_mb(result.bytes_freed)
                        ),
                    );
                    JobResult::Report("Trim memory".into(), report, Refresh::None)
                });
            }
            Action::DoFlushDns => {
                self.run_job("Flushing DNS cache...", || {
                    let result = utilities::flush_dns();
                    let mut report = ActionReport::default();
                    report.add("DNS cache", "flushed", result.success, &result.message);
                    JobResult::Report("Flush DNS".into(), report, Refresh::None)
                });
            }
            Action::DoApplyGameProfile => {
                let services = self.services.clone();
                self.run_job("Applying gaming profile...", move || {
                    let report = BoostEngine::apply_game_profile(&services);
                    JobResult::Report("Apply gaming profile".into(), report, Refresh::All)
                });
            }
            Action::DoRestoreBaseline => {
                let services = self.services.clone();
                let tasks = self.tasks.clone();
                let startups = self.startups.clone();
                let tweaks = self.tweaks.clone();
                self.run_job("Restoring baseline...", move || {
                    let report =
                        BoostEngine::restore_baseline(&services, &tasks, &startups, &tweaks);
                    JobResult::Report("Restore baseline".into(), report, Refresh::All)
                });
            }
            Action::DoSaveProfile(name) => {
                let services = self.services.clone();
                let tasks = self.tasks.clone();
                let startups = self.startups.clone();
                let tweaks = self.tweaks.clone();
                self.run_job("Saving profile...", move || {
                    let report = BoostEngine::capture_profile(
                        &name, &services, &tasks, &startups, &tweaks,
                    );
                    JobResult::Report("Save profile".into(), report, Refresh::Profiles)
                });
            }
            Action::DoApplyProfile(name) => {
                let services = self.services.clone();
                let tasks = self.tasks.clone();
                let startups = self.startups.clone();
                let tweaks = self.tweaks.clone();
                self.run_job("Applying profile...", move || {
                    let report = BoostEngine::apply_profile(
                        &name, &services, &tasks, &startups, &tweaks,
                    );
                    JobResult::Report("Apply profile".into(), report, Refresh::All)
                });
            }
            Action::DoDeleteProfile(name) => {
                if ProfileService::delete(&name) {
                    self.spawn_profiles();
                    self.toast(&format!("Profile '{}' deleted.", name), false);
                } else {
                    self.toast("Profile could not be deleted.", true);
                }
            }
            Action::DoCreateRestore(description) => {
                self.run_job("Creating restore point (this can take a minute)...", move || {
                    let (ok, message) = RestorePointService::create_point(&description);
                    let mut report = ActionReport::default();
                    report.add("System Restore", "create point", ok, &message);
                    JobResult::Report("Create restore point".into(), report, Refresh::RestorePoints)
                });
            }
            Action::DoRestorePoint(sequence) => {
                self.run_job("Starting system restoration...", move || {
                    let (ok, message) = RestorePointService::restore_to_point(sequence);
                    let mut report = ActionReport::default();
                    report.add("System Restore", "restore", ok, &message);
                    JobResult::Report("Restore Windows".into(), report, Refresh::RestorePoints)
                });
            }
            Action::DoDeleteRestore(sequence) => {
                self.run_job("Deleting restore point...", move || {
                    let (ok, message) = RestorePointService::delete_point(sequence);
                    let mut report = ActionReport::default();
                    report.add("System Restore", "delete point", ok, &message);
                    JobResult::Report("Delete restore point".into(), report, Refresh::RestorePoints)
                });
            }
        }
        self.invalidate();
    }

    fn select_all(&mut self, tab: Tab) {
        let keys: Vec<String> = match tab {
            Tab::Processes => self
                .visible_processes()
                .iter()
                .map(|i| self.processes[*i].pid.to_string())
                .collect(),
            Tab::Startup => self
                .visible_startups()
                .iter()
                .map(|i| Self::startup_key(&self.startups[*i]))
                .collect(),
            Tab::Services => self
                .visible_services()
                .iter()
                .map(|i| self.services[*i].name.clone())
                .collect(),
            Tab::Tasks => self
                .visible_tasks()
                .iter()
                .map(|i| self.tasks[*i].full_path.clone())
                .collect(),
            _ => Vec::new(),
        };
        let set = &mut self.checked[tab.index()];
        let all_checked = !keys.is_empty() && keys.iter().all(|k| set.contains(k));
        if all_checked {
            for key in keys {
                set.remove(&key);
            }
        } else {
            for key in keys {
                set.insert(key);
            }
        }
    }

    fn selected_process_pids(&self) -> Vec<u32> {
        self.processes
            .iter()
            .filter(|p| {
                self.checked[Tab::Processes.index()].contains(&p.pid.to_string()) && !p.is_protected
            })
            .map(|p| p.pid)
            .collect()
    }

    fn selected_startup_indices(&self) -> Vec<usize> {
        self.startups
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                self.checked[Tab::Startup.index()].contains(&Self::startup_key(s))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn selected_task_paths(&self) -> Vec<String> {
        self.tasks
            .iter()
            .filter(|t| self.checked[Tab::Tasks.index()].contains(&t.full_path))
            .map(|t| t.full_path.clone())
            .collect()
    }
}
