mod actions;
mod screens;
pub mod canvas;

pub use canvas::*;

use crate::engine::BoostEngine;
use crate::elevation::ElevationManager;
use crate::models::{
    ActionReport, ProcessItem, ProfileMeta, RestorePointItem, ScheduledTaskItem, ServiceItem,
    StartupItem, TweakItem,
};
use crate::scanner::SystemScanner;
use crate::snapshot::SnapshotService;
use crate::startup::StartupScanner;
use crate::tasks::TaskScanner;
use crate::tweaks::TweakCatalog;
use crate::utilities::UpdateResult;

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetDpiForSystem};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
pub const TIMER_PROCESSES: usize = 1;
pub const TIMER_JOBS: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    None,
    Processes,
    All,
    Profiles,
    RestorePoints,
}

pub enum JobResult {
    Data(Box<DataBundle>),
    Processes(Vec<ProcessItem>),
    Profiles(Vec<ProfileMeta>, String),
    RestorePoints(Vec<RestorePointItem>),
    Report(String, ActionReport, Refresh),
    Update(Box<UpdateResult>),
    Status(String, bool),
}

pub struct DataBundle {
    pub processes: Vec<ProcessItem>,
    pub services: Vec<ServiceItem>,
    pub startups: Vec<StartupItem>,
    pub tasks: Vec<ScheduledTaskItem>,
    pub tweaks: Vec<TweakItem>,
    pub profiles: Vec<ProfileMeta>,
    pub current_profile: String,
}

impl DataBundle {
    fn load() -> Self {
        let (profiles, current_profile) = crate::profile::ProfileService::list();
        DataBundle {
            processes: SystemScanner::scan_processes(),
            services: SystemScanner::scan_services(),
            startups: StartupScanner::scan_all(),
            tasks: TaskScanner::scan_all(),
            tweaks: TweakCatalog::all(),
            profiles,
            current_profile,
        }
    }
}

pub struct App {
    pub hwnd: HWND,
    pub tab: Tab,
    pub dpi: u32,
    pub fonts: Fonts,

    pub processes: Vec<ProcessItem>,
    pub services: Vec<ServiceItem>,
    pub startups: Vec<StartupItem>,
    pub tasks: Vec<ScheduledTaskItem>,
    pub tweaks: Vec<TweakItem>,
    pub profiles: Vec<ProfileMeta>,
    pub current_profile: String,
    pub restore_points: Vec<RestorePointItem>,

    pub checked: [HashSet<String>; 6],
    pub search: [String; 6],
    pub focus: Focus,
    pub show_system: bool,
    pub svc_filter: usize,
    pub startup_filter: usize,
    pub task_filter: usize,
    pub scroll: [i32; 6],
    pub max_scroll: [i32; 6],
    pub auto_refresh: bool,

    pub busy: i32,
    pub status: String,
    pub status_error: bool,
    pub modal: Option<Modal>,
    pub new_profile: String,
    pub new_restore: String,
    pub hits: Vec<Hit>,
    pub client_w: i32,
    pub client_h: i32,
    pub headless: bool,

    tx: Sender<JobResult>,
    rx: Receiver<JobResult>,
}

impl App {
    pub fn new(hwnd: HWND, auto_start: bool) -> Self {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi = if dpi == 0 {
            unsafe { GetDpiForSystem() }.max(96)
        } else {
            dpi.max(96)
        };
        let (tx, rx) = channel();
        let mut app = App {
            hwnd,
            tab: Tab::Processes,
            dpi,
            fonts: create_fonts(dpi),
            processes: Vec::new(),
            services: Vec::new(),
            startups: Vec::new(),
            tasks: Vec::new(),
            tweaks: Vec::new(),
            profiles: Vec::new(),
            current_profile: "Default".into(),
            restore_points: Vec::new(),
            checked: std::array::from_fn(|_| HashSet::new()),
            search: std::array::from_fn(|_| String::new()),
            focus: Focus::None,
            show_system: false,
            svc_filter: 0,
            startup_filter: 0,
            task_filter: 0,
            scroll: [0; 6],
            max_scroll: [0; 6],
            auto_refresh: true,
            busy: 0,
            status: "Starting TothBoost...".into(),
            status_error: false,
            modal: None,
            new_profile: String::new(),
            new_restore: String::new(),
            hits: Vec::new(),
            client_w: 1240,
            client_h: 780,
            headless: false,
            tx,
            rx,
        };
        if auto_start {
            app.start_initial_load();
        }
        app
    }

    pub fn set_headless(&mut self, headless: bool) {
        self.headless = headless;
    }

    pub fn load_async(&mut self) {
        self.reload_all();
        self.spawn_restore_points();
    }

    pub fn busy_count(&self) -> i32 {
        self.busy
    }

    pub fn has_data(&self) -> bool {
        !self.services.is_empty()
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub fn render_to(&mut self, hdc: HDC, w: i32, h: i32) {
        let mut c = Canvas::new(hdc, self.dpi, self.fonts);
        self.draw(&mut c, w, h);
        self.hits = c.hits;
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn start_initial_load(&mut self) {
        if !crate::restore::RestorePointService::is_initialized() {
            self.busy += 1;
            self.status = "First run: creating a Windows System Restore Point and baseline...".into();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let (ok, message) = BoostEngine::initial_setup();
                let msg = if ok {
                    message
                } else {
                    format!("{} You can create a restore point manually in the Profiles tab.", message)
                };
                let _ = tx.send(JobResult::Status(msg, !ok));
            });
        }
        self.reload_all();
        self.spawn_restore_points();
    }

    pub fn reload_all(&mut self) {
        self.run_job("Scanning system...", || {
            JobResult::Data(Box::new(DataBundle::load()))
        });
    }

    pub fn spawn_processes(&mut self, silent: bool) {
        if silent {
            self.spawn_silent(|| JobResult::Processes(SystemScanner::scan_processes()));
        } else {
            self.run_job("Refreshing process list...", || {
                JobResult::Processes(SystemScanner::scan_processes())
            });
        }
    }

    pub fn spawn_profiles(&mut self) {
        self.spawn_silent(|| {
            let (profiles, current) = crate::profile::ProfileService::list();
            JobResult::Profiles(profiles, current)
        });
    }

    pub fn spawn_restore_points(&mut self) {
        self.spawn_silent(|| {
            JobResult::RestorePoints(crate::restore::RestorePointService::list_points())
        });
    }

    pub fn run_job<F>(&mut self, label: &str, f: F)
    where
        F: FnOnce() -> JobResult + Send + 'static,
    {
        self.status = label.to_string();
        self.status_error = false;
        self.spawn_silent(f);
        self.invalidate();
    }

    fn spawn_silent<F>(&mut self, f: F)
    where
        F: FnOnce() -> JobResult + Send + 'static,
    {
        self.busy += 1;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }

    pub fn poll_jobs(&mut self) {
        let mut any = false;
        loop {
            match self.rx.try_recv() {
                Ok(job) => {
                    self.busy = (self.busy - 1).max(0);
                    self.apply_job(job);
                    any = true;
                }
                Err(_) => break,
            }
        }
        if any {
            self.invalidate();
        }
    }

    fn apply_job(&mut self, job: JobResult) {
        match job {
            JobResult::Data(bundle) => {
                self.processes = bundle.processes;
                self.services = bundle.services;
                self.startups = bundle.startups;
                self.tasks = bundle.tasks;
                self.tweaks = bundle.tweaks;
                self.profiles = bundle.profiles;
                self.current_profile = bundle.current_profile;

                if !self.headless {
                    BoostEngine::ensure_baseline(
                        &self.services,
                        &self.tasks,
                        &self.startups,
                        &self.tweaks,
                    );
                }
                self.prune_selection();
                let baseline = if SnapshotService::baseline_exists() {
                    "baseline ready"
                } else {
                    "baseline missing"
                };
                self.status = format!(
                    "{} processes | {} services | {} startup items | {} tasks | {}",
                    self.processes.len(),
                    self.services.len(),
                    self.startups.len(),
                    self.tasks.len(),
                    baseline
                );
                self.status_error = false;
            }
            JobResult::Processes(list) => {
                self.processes = list;
                self.prune_selection();
                self.status = format!("{} processes listed.", self.processes.len());
                self.status_error = false;
            }
            JobResult::Profiles(profiles, current) => {
                self.profiles = profiles;
                if !current.is_empty() {
                    self.current_profile = current;
                }
            }
            JobResult::RestorePoints(points) => {
                self.restore_points = points;
            }
            JobResult::Report(title, report, refresh) => {
                self.show_report(title, report);
                match refresh {
                    Refresh::None => {}
                    Refresh::Processes => self.spawn_processes(true),
                    Refresh::All => self.reload_all(),
                    Refresh::Profiles => self.spawn_profiles(),
                    Refresh::RestorePoints => self.spawn_restore_points(),
                }
            }
            JobResult::Update(result) => {
                let result = *result;
                if !result.error.is_empty() {
                    self.modal = Some(Modal::info("Check for updates", result.error));
                } else {
                    let title = if result.has_update {
                        "Update available"
                    } else {
                        "TothBoost is up to date"
                    };
                    let mut message = format!(
                        "Current version: v{}\nLatest release: v{}",
                        result.current_version, result.latest_version
                    );
                    if result.has_update {
                        message.push_str("\n\nA newer release is available on GitHub.");
                        if !result.release_notes.trim().is_empty() {
                            let notes: String = result.release_notes.chars().take(1200).collect();
                            message.push_str("\n\nRelease notes:\n");
                            message.push_str(&notes);
                        }
                    }
                    let mut modal = Modal::info(title, message);
                    if result.has_update && !result.release_url.is_empty() {
                        modal.extra = Some((
                            "Open release page".into(),
                            Action::OpenUrl(result.release_url.clone()),
                        ));
                    }
                    self.modal = Some(modal);
                }
            }
            JobResult::Status(message, error) => {
                self.status = message;
                self.status_error = error;
            }
        }
    }

    // ---------------- input ----------------

    pub fn on_click(&mut self, px: i32, py: i32) {
        let x = (px as f32 * 96.0 / self.dpi as f32).round() as i32;
        let y = (py as f32 * 96.0 / self.dpi as f32).round() as i32;
        let modal_open = self.modal.is_some();
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|h| {
                h.enabled
                    && h.rect.contains(x, y)
                    && (!modal_open
                        || matches!(
                            h.action,
                            Action::ModalYes
                                | Action::ModalNo
                                | Action::ModalClose
                                | Action::OpenUrl(_)
                        ))
            })
            .map(|h| h.action.clone());
        if let Some(action) = hit {
            self.execute(action);
        }
    }

    pub fn on_wheel(&mut self, delta: i32) {
        if let Some(modal) = &mut self.modal {
            if !modal.lines.is_empty() {
                let step = if delta < 0 { 3 } else { -3 };
                modal.scroll = (modal.scroll + step).max(0);
                self.invalidate();
            }
            return;
        }
        let idx = self.tab.index();
        let step = if delta < 0 { -54 } else { 54 };
        let max = self.max_scroll[idx];
        self.scroll[idx] = (self.scroll[idx] + step).clamp(0, max.max(0));
        self.invalidate();
    }

    pub fn on_char(&mut self, ch: u32) {
        if self.focus == Focus::None || ch < 32 || ch == 127 {
            return;
        }
        if let Some(c) = char::from_u32(ch) {
            match self.focus {
                Focus::Search(idx) => {
                    let s = &mut self.search[idx];
                    if s.chars().count() < 80 {
                        s.push(c);
                    }
                }
                Focus::NewProfile => {
                    if self.new_profile.chars().count() < 40 {
                        self.new_profile.push(c);
                    }
                }
                Focus::NewRestore => {
                    if self.new_restore.chars().count() < 60 {
                        self.new_restore.push(c);
                    }
                }
                Focus::None => {}
            }
            self.invalidate();
        }
    }

    pub fn on_key(&mut self, vk: u32) {
        match vk {
            0x08 => {
                // Backspace
                match self.focus {
                    Focus::Search(idx) => {
                        self.search[idx].pop();
                    }
                    Focus::NewProfile => {
                        self.new_profile.pop();
                    }
                    Focus::NewRestore => {
                        self.new_restore.pop();
                    }
                    Focus::None => {}
                }
                self.invalidate();
            }
            0x0D => {
                // Enter
                match self.focus {
                    Focus::NewProfile => self.execute(Action::ProfileCreate),
                    Focus::NewRestore => self.execute(Action::RpCreate),
                    Focus::Search(_) => self.focus = Focus::None,
                    Focus::None => {}
                }
                self.invalidate();
            }
            0x1B => {
                // Escape
                if self.modal.is_some() {
                    self.modal = None;
                }
                self.focus = Focus::None;
                self.invalidate();
            }
            _ => {}
        }
    }

    pub fn on_timer(&mut self, timer_id: usize) {
        if timer_id == TIMER_PROCESSES {
            if self.tab == Tab::Processes && self.auto_refresh && self.busy == 0 {
                self.spawn_processes(true);
            }
        } else if timer_id == TIMER_JOBS {
            self.poll_jobs();
        }
    }

    pub fn on_dpi_changed(&mut self, dpi: u32) {
        if dpi < 96 || dpi == self.dpi {
            return;
        }
        let old = self.fonts;
        self.dpi = dpi;
        self.fonts = create_fonts(dpi);
        unsafe {
            let _ = DeleteObject(old.title);
            let _ = DeleteObject(old.h2);
            let _ = DeleteObject(old.body);
            let _ = DeleteObject(old.bold);
            let _ = DeleteObject(old.small);
            let _ = DeleteObject(old.mono);
        }
        self.invalidate();
    }

    pub fn on_size(&mut self) {
        self.invalidate();
    }

    // ---------------- reports / modal ----------------

    pub fn toast(&mut self, message: &str, error: bool) {
        self.status = message.to_string();
        self.status_error = error;
        self.invalidate();
    }

    pub fn confirm(&mut self, title: &str, message: String, action: Action) {
        self.modal = Some(Modal::confirm(title, message, action));
        self.invalidate();
    }

    pub fn show_report(&mut self, title: String, report: ActionReport) {
        let mut lines = report.messages;
        if lines.is_empty() {
            lines.push("No changes were required.".into());
        }
        let summary = format!(
            "{} action(s) - {} succeeded, {} failed",
            report.total_actions, report.success_count, report.error_count
        );
        lines.insert(0, summary);
        lines.insert(1, String::new());
        self.modal = Some(Modal::report(&title, lines));
        self.status = format!(
            "Done: {} succeeded, {} failed.",
            report.success_count, report.error_count
        );
        self.status_error = report.error_count > 0;
    }

    // ---------------- selection / filters ----------------

    pub fn startup_key(item: &StartupItem) -> String {
        format!("{}|{}", item.name, item.location)
    }

    fn prune_selection(&mut self) {
        let procs: HashSet<String> = self.processes.iter().map(|p| p.pid.to_string()).collect();
        self.checked[Tab::Processes.index()].retain(|k| procs.contains(k));
        let svcs: HashSet<String> = self.services.iter().map(|s| s.name.clone()).collect();
        self.checked[Tab::Services.index()].retain(|k| svcs.contains(k));
        let startups: HashSet<String> = self.startups.iter().map(Self::startup_key).collect();
        self.checked[Tab::Startup.index()].retain(|k| startups.contains(k));
        let tasks: HashSet<String> = self.tasks.iter().map(|t| t.full_path.clone()).collect();
        self.checked[Tab::Tasks.index()].retain(|k| tasks.contains(k));
    }

    pub fn visible_processes(&self) -> Vec<usize> {
        let q = self.search[Tab::Processes.index()].to_lowercase();
        self.processes
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                if !self.show_system && p.is_protected {
                    return false;
                }
                q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.path.to_lowercase().contains(&q)
                    || p.pid.to_string().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn visible_services(&self) -> Vec<usize> {
        let q = self.search[Tab::Services.index()].to_lowercase();
        self.services
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let matches_filter = match self.svc_filter {
                    1 => s.risk == crate::models::RiskLevel::Recommended,
                    2 => s.risk == crate::models::RiskLevel::Optional,
                    3 => s.risk == crate::models::RiskLevel::Warning,
                    4 => s.risk == crate::models::RiskLevel::Protected,
                    5 => s.start_type == 4,
                    6 => s.is_running(),
                    _ => true,
                };
                matches_filter
                    && (q.is_empty()
                        || s.name.to_lowercase().contains(&q)
                        || s.display_name.to_lowercase().contains(&q)
                        || s.description.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn visible_startups(&self) -> Vec<usize> {
        let q = self.search[Tab::Startup.index()].to_lowercase();
        self.startups
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let matches_filter = match self.startup_filter {
                    1 => !s.disabled_by_tothboost,
                    2 => s.disabled_by_tothboost,
                    _ => true,
                };
                matches_filter
                    && (q.is_empty()
                        || s.name.to_lowercase().contains(&q)
                        || s.command.to_lowercase().contains(&q)
                        || s.location.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn visible_tasks(&self) -> Vec<usize> {
        let q = self.search[Tab::Tasks.index()].to_lowercase();
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let matches_filter = match self.task_filter {
                    1 => t.is_enabled,
                    2 => !t.is_enabled,
                    _ => true,
                };
                matches_filter
                    && (q.is_empty()
                        || t.name.to_lowercase().contains(&q)
                        || t.full_path.to_lowercase().contains(&q)
                        || t.author.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn visible_tweaks(&self) -> Vec<usize> {
        let q = self.search[Tab::Tweaks.index()].to_lowercase();
        self.tweaks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                q.is_empty()
                    || t.name.to_lowercase().contains(&q)
                    || t.category.to_lowercase().contains(&q)
                    || t.description.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn checked_count(&self, tab: Tab) -> usize {
        self.checked[tab.index()].len()
    }

    pub fn baseline_exists(&self) -> bool {
        SnapshotService::baseline_exists()
    }

    pub fn is_admin(&self) -> bool {
        ElevationManager::is_elevated()
    }

    // ---------------- paint ----------------

    pub fn paint(&mut self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        let _ = unsafe { GetClientRect(hwnd, &mut rc) };
        let pw = rc.right.max(1);
        let ph = rc.bottom.max(1);
        let mem = unsafe { CreateCompatibleDC(hdc) };
        let bmp = unsafe { CreateCompatibleBitmap(hdc, pw, ph) };
        let old = unsafe { SelectObject(mem, bmp) };
        let mut c = Canvas::new(mem, self.dpi, self.fonts);
        let lw = (pw as f32 * 96.0 / self.dpi as f32).round() as i32;
        let lh = (ph as f32 * 96.0 / self.dpi as f32).round() as i32;
        self.draw(&mut c, lw, lh);
        unsafe {
            let _ = BitBlt(hdc, 0, 0, pw, ph, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(mem);
            let _ = EndPaint(hwnd, &ps);
        }
        self.hits = c.hits;
    }

    fn draw(&mut self, c: &mut Canvas, w: i32, h: i32) {
        self.client_w = w;
        self.client_h = h;
        c.fill(Rect::new(0, 0, w, h), BG0);
        self.draw_header(c, w);
        self.draw_sidebar(c, h);
        self.draw_footer(c, w, h);

        let x = SIDEBAR_W + PAD;
        let y = HEADER_H + 16;
        let cw = w - x - PAD;
        let ch = h - y - FOOTER_H - 8;
        match self.tab {
            Tab::Processes => self.draw_processes(c, x, y, cw, ch),
            Tab::Startup => self.draw_startups(c, x, y, cw, ch),
            Tab::Services => self.draw_services(c, x, y, cw, ch),
            Tab::Tasks => self.draw_tasks(c, x, y, cw, ch),
            Tab::Tweaks => self.draw_tweaks(c, x, y, cw, ch),
            Tab::Profiles => self.draw_profiles(c, x, y, cw, ch),
        }

        if self.modal.is_some() {
            self.draw_modal(c, w, h);
        }
    }

    fn draw_header(&self, c: &mut Canvas, w: i32) {
        c.fill(Rect::new(0, 0, w, HEADER_H), BG1);
        c.hline(0, w, HEADER_H - 1, BORDER);

        c.round(Rect::new(18, 14, 38, 38), ACCENT_DARK, 9);
        c.text_c(Rect::new(18, 14, 38, 38), "TB", c.fonts.h2, ACCENT);

        c.text_l(
            Rect::new(68, 12, 330, 24),
            "TOTHBOOST",
            c.fonts.title,
            TEXT,
        );
        c.text_l(
            Rect::new(68, 36, 380, 18),
            "Windows 10/11 Performance Optimizer for Gaming",
            c.fonts.small,
            TEXT_SUB,
        );

        let mut right = w - 18;
        let updates = Rect::new(right - 128, 17, 128, 30);
        c.button(
            updates,
            "Check updates",
            Action::CheckUpdates,
            ButtonKind::Primary,
            true,
        );
        right = updates.x - 10;

        let baseline = Rect::new(right - 112, 17, 112, 30);
        if self.baseline_exists() {
            c.badge(baseline, "BASELINE READY", GREEN, GREEN_DARK);
        } else {
            c.badge(baseline, "NO BASELINE", AMBER, 0x3A2A07);
        }
        right = baseline.x - 10;

        let admin = Rect::new(right - 118, 17, 118, 30);
        if self.is_admin() {
            c.badge(admin, "ADMINISTRATOR", GREEN, GREEN_DARK);
        } else {
            c.badge(admin, "NOT ELEVATED", RED, RED_DARK);
        }
    }

    fn draw_sidebar(&self, c: &mut Canvas, h: i32) {
        c.fill(Rect::new(0, HEADER_H, SIDEBAR_W, h - HEADER_H - FOOTER_H), BG1);
        c.hline(SIDEBAR_W - 1, SIDEBAR_W - 1, HEADER_H, BORDER);
        c.text_l(
            Rect::new(20, HEADER_H + 14, SIDEBAR_W - 30, 18),
            "SYSTEM",
            c.fonts.small,
            TEXT_DIM,
        );
        let mut y = HEADER_H + 38;
        for tab in Tab::ALL {
            let r = Rect::new(0, y, SIDEBAR_W - 1, 44);
            if tab == self.tab {
                c.fill(r, BG2);
                c.fill(Rect::new(0, y, 3, 44), ACCENT);
            }
            let count = match tab {
                Tab::Processes => self.processes.len(),
                Tab::Startup => self.startups.len(),
                Tab::Services => self.services.len(),
                Tab::Tasks => self.tasks.len(),
                Tab::Tweaks => self.tweaks.iter().filter(|t| t.is_applied).count(),
                Tab::Profiles => self.profiles.len(),
            };
            c.text_l(
                Rect::new(22, y, SIDEBAR_W - 70, 44),
                tab.label(),
                if tab == self.tab { c.fonts.bold } else { c.fonts.body },
                if tab == self.tab { TEXT } else { TEXT_SUB },
            );
            c.text_r(
                Rect::new(SIDEBAR_W - 46, y, 26, 44),
                &count.to_string(),
                c.fonts.small,
                TEXT_DIM,
            );
            c.hits.push(Hit {
                rect: r,
                action: Action::Tab(tab),
                enabled: true,
            });
            y += 44;
        }

        let box_y = h - FOOTER_H - 112;
        if box_y > y + 10 {
            c.round(Rect::new(12, box_y, SIDEBAR_W - 25, 96), BG2, 6);
            c.text_l(
                Rect::new(22, box_y + 8, SIDEBAR_W - 45, 18),
                "SAFE BY DESIGN",
                c.fonts.small,
                ACCENT,
            );
            c.text_wrap(
                Rect::new(22, box_y + 27, SIDEBAR_W - 45, 62),
                "Nothing is deleted. Startup items go to quarantine and the baseline can always be restored.",
                c.fonts.small,
                TEXT_SUB,
            );
        }
    }

    fn draw_footer(&self, c: &mut Canvas, w: i32, h: i32) {
        let y = h - FOOTER_H;
        c.fill(Rect::new(0, y, w, FOOTER_H), BG1);
        c.hline(0, w, y, BORDER);
        let status = if self.busy > 0 && !self.status.starts_with("Scanning") {
            format!("{}  [working: {} job(s)]", self.status, self.busy)
        } else {
            self.status.clone()
        };
        c.text_l(
            Rect::new(16, y, w - 260, FOOTER_H),
            &status,
            c.fonts.small,
            if self.status_error { RED } else { TEXT_SUB },
        );
        c.text_r(
            Rect::new(w - 250, y, 234, FOOTER_H),
            &format!(
                "v{}  |  {} processes",
                env!("CARGO_PKG_VERSION"),
                self.processes.len()
            ),
            c.fonts.small,
            TEXT_DIM,
        );
    }

}
