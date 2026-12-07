use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

// ---------------------------------------------------------------------------
// Theme (same palette as the old WPF project, drawn by GDI for a consistent
// look on every Windows version)
// ---------------------------------------------------------------------------
pub const BG0: u32 = 0x0B0F14;
pub const BG1: u32 = 0x11161D;
pub const BG2: u32 = 0x182030;
pub const BG3: u32 = 0x1F2937;
pub const BORDER: u32 = 0x242F3D;
pub const BORDER_SOFT: u32 = 0x1B2531;
pub const TEXT: u32 = 0xE6EDF3;
pub const TEXT_SUB: u32 = 0x9AA7B4;
pub const TEXT_DIM: u32 = 0x7C8896;
pub const ACCENT: u32 = 0x8B5CF6;
pub const ACCENT_DARK: u32 = 0x2E1065;
pub const GREEN: u32 = 0x22C55E;
pub const GREEN_DARK: u32 = 0x14532D;
pub const RED: u32 = 0xEF4444;
pub const RED_DARK: u32 = 0x3B1219;
pub const AMBER: u32 = 0xF59E0B;
pub const SKY: u32 = 0x38BDF8;
pub const ROW_ALT: u32 = 0x0E141C;

pub const HEADER_H: i32 = 64;
pub const SIDEBAR_W: i32 = 200;
pub const FOOTER_H: i32 = 30;
pub const PAD: i32 = 20;

fn cref(hex: u32) -> COLORREF {
    COLORREF(((hex & 0xFF) << 16) | (hex & 0x00FF_00) | ((hex >> 16) & 0xFF))
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Processes,
    Startup,
    Services,
    Tasks,
    Tweaks,
    Profiles,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Processes,
        Tab::Startup,
        Tab::Services,
        Tab::Tasks,
        Tab::Tweaks,
        Tab::Profiles,
    ];

    pub fn index(self) -> usize {
        match self {
            Tab::Processes => 0,
            Tab::Startup => 1,
            Tab::Services => 2,
            Tab::Tasks => 3,
            Tab::Tweaks => 4,
            Tab::Profiles => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tab::Processes => "Processes",
            Tab::Startup => "Startup Apps",
            Tab::Services => "Services",
            Tab::Tasks => "Scheduled Tasks",
            Tab::Tweaks => "System Tweaks",
            Tab::Profiles => "Profiles & Restore",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Tab::Processes => "Live process list with CPU, memory and disk I/O. Kill or restart non-critical apps.",
            Tab::Startup => "Automatic startup entries. Disabling moves the entry to a reversible quarantine - nothing is deleted.",
            Tab::Services => "Every Windows service and driver, classified by the embedded knowledge base.",
            Tab::Tasks => "Windows scheduled tasks. Enable or disable maintenance jobs without deleting them.",
            Tab::Tweaks => "Reversible system optimizations plus maintenance utilities.",
            Tab::Profiles => "Save/apply full machine profiles and manage Windows System Restore Points.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    None,
    Search(usize),
    NewProfile,
    NewRestore,
}

#[derive(Clone, Debug)]
pub enum Action {
    Tab(Tab),
    Focus(Focus),
    Refresh(Tab),
    ToggleAutoRefresh,

    SelectAll(Tab),
    ToggleCheck(Tab, String),
    FilterSvc(usize),
    FilterStartup(usize),
    FilterTask(usize),

    ProcKill(usize),
    ProcRestart(usize),
    ProcKillSelected,
    ProcRestartSelected,
    ToggleShowSystem,

    StartupToggle(usize),
    StartupDisableSelected,
    StartupEnableSelected,

    SvcToggle(usize),
    SvcDisableSelected,
    SvcEnableSelected,
    SvcApplyGameProfile,
    SvcRestoreBaseline,

    TaskToggle(usize),
    TaskDisableSelected,
    TaskEnableSelected,

    TweakApply(usize),
    TweakRevert(usize),
    CleanJunk,
    TrimMemory,
    FlushDns,

    ProfileCreate,
    ProfileSelect(usize),
    ProfileSave(usize),
    ProfileApply(usize),
    ProfileDelete(usize),

    RpCreate,
    RpRefresh,
    RpRestore(usize),
    RpDelete(usize),

    CheckUpdates,
    OpenUrl(String),

    ModalYes,
    ModalNo,
    ModalClose,

    // Internal actions executed after confirmation.
    DoProcKill(Vec<u32>),
    DoProcRestart(Vec<u32>),
    DoStartupDisable(Vec<usize>),
    DoStartupEnable(Vec<usize>),
    DoSvcDisable(Vec<String>),
    DoSvcEnable(Vec<String>),
    DoTaskDisable(Vec<String>),
    DoTaskEnable(Vec<String>),
    DoTweakApply(String),
    DoTweakRevert(String),
    DoCleanJunk,
    DoTrimMemory,
    DoFlushDns,
    DoApplyGameProfile,
    DoRestoreBaseline,
    DoSaveProfile(String),
    DoApplyProfile(String),
    DoCreateRestore(String),
    DoRestorePoint(i64),
    DoDeleteRestore(i64),
    DoDeleteProfile(String),
}

pub struct Hit {
    pub rect: Rect,
    pub action: Action,
    pub enabled: bool,
}

#[derive(Clone, Copy)]
pub struct Fonts {
    pub title: HFONT,
    pub h2: HFONT,
    pub body: HFONT,
    pub bold: HFONT,
    pub small: HFONT,
    pub mono: HFONT,
}

pub fn create_fonts(dpi: u32) -> Fonts {
    let h = |px: i32| -((px as f32 * dpi as f32 / 96.0).round() as i32);
    let make = |px: i32, weight: i32, face: &str| {
        let name: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateFontW(
                h(px),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
                PCWSTR(name.as_ptr()),
            )
        }
    };
    Fonts {
        title: make(21, 700, "Segoe UI"),
        h2: make(15, 700, "Segoe UI"),
        body: make(13, 400, "Segoe UI"),
        bold: make(13, 600, "Segoe UI"),
        small: make(11, 400, "Segoe UI"),
        mono: make(12, 400, "Consolas"),
    }
}

pub struct Canvas {
    pub hdc: HDC,
    pub dpi: i32,
    pub fonts: Fonts,
    pub hits: Vec<Hit>,
}

impl Canvas {
    pub fn new(hdc: HDC, dpi: u32, fonts: Fonts) -> Self {
        unsafe {
            SelectObject(hdc, GetStockObject(NULL_PEN));
        }
        Self {
            hdc,
            dpi: dpi.max(96) as i32,
            fonts,
            hits: Vec::new(),
        }
    }

    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.dpi as f32 / 96.0).round() as i32
    }

    fn rc(&self, r: Rect) -> RECT {
        RECT {
            left: self.px(r.x),
            top: self.px(r.y),
            right: self.px(r.x + r.w),
            bottom: self.px(r.y + r.h),
        }
    }

    pub fn fill(&mut self, r: Rect, hex: u32) {
        let brush = unsafe { CreateSolidBrush(cref(hex)) };
        let rc = self.rc(r);
        unsafe {
            FillRect(self.hdc, &rc, brush);
            let _ = DeleteObject(brush);
        }
    }

    pub fn frame(&mut self, r: Rect, hex: u32) {
        let brush = unsafe { CreateSolidBrush(cref(hex)) };
        let rc = self.rc(r);
        unsafe {
            FrameRect(self.hdc, &rc, brush);
            let _ = DeleteObject(brush);
        }
    }

    pub fn round(&mut self, r: Rect, hex: u32, radius: i32) {
        let brush = unsafe { CreateSolidBrush(cref(hex)) };
        let rad = self.px(radius);
        unsafe {
            let old = SelectObject(self.hdc, brush);
            let _ = RoundRect(
                self.hdc,
                self.px(r.x),
                self.px(r.y),
                self.px(r.x + r.w),
                self.px(r.y + r.h),
                rad * 2,
                rad * 2,
            );
            SelectObject(self.hdc, old);
            let _ = DeleteObject(brush);
        }
    }

    pub fn hline(&mut self, x1: i32, x2: i32, y: i32, hex: u32) {
        let pen = unsafe { CreatePen(PS_SOLID, 1, cref(hex)) };
        unsafe {
            let old = SelectObject(self.hdc, pen);
            let _ = MoveToEx(self.hdc, self.px(x1), self.px(y), None);
            let _ = LineTo(self.hdc, self.px(x2), self.px(y));
            SelectObject(self.hdc, old);
            let _ = DeleteObject(pen);
        }
    }

    fn thick_line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, hex: u32, width: i32) {
        let pen = unsafe { CreatePen(PS_SOLID, self.px(width), cref(hex)) };
        unsafe {
            let old = SelectObject(self.hdc, pen);
            let _ = MoveToEx(self.hdc, self.px(x1), self.px(y1), None);
            let _ = LineTo(self.hdc, self.px(x2), self.px(y2));
            SelectObject(self.hdc, old);
            let _ = DeleteObject(pen);
        }
    }

    pub fn text(&mut self, r: Rect, s: &str, font: HFONT, color: u32, flags: DRAW_TEXT_FORMAT) {
        if s.is_empty() || r.w <= 0 || r.h <= 0 {
            return;
        }
        let mut wide: Vec<u16> = s.encode_utf16().collect();
        let mut rc = self.rc(r);
        unsafe {
            let old = SelectObject(self.hdc, font);
            let _ = SetBkMode(self.hdc, TRANSPARENT);
            SetTextColor(self.hdc, cref(color));
            DrawTextW(self.hdc, &mut wide, &mut rc, flags);
            SelectObject(self.hdc, old);
        }
    }

    pub fn text_l(&mut self, r: Rect, s: &str, font: HFONT, color: u32) {
        self.text(
            r,
            s,
            font,
            color,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    pub fn text_c(&mut self, r: Rect, s: &str, font: HFONT, color: u32) {
        self.text(
            r,
            s,
            font,
            color,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    pub fn text_r(&mut self, r: Rect, s: &str, font: HFONT, color: u32) {
        self.text(
            r,
            s,
            font,
            color,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    pub fn text_wrap(&mut self, r: Rect, s: &str, font: HFONT, color: u32) {
        self.text(r, s, font, color, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
    }

    pub fn clip(&mut self, r: Rect) {
        unsafe {
            SaveDC(self.hdc);
            IntersectClipRect(
                self.hdc,
                self.px(r.x),
                self.px(r.y),
                self.px(r.x + r.w),
                self.px(r.y + r.h),
            );
        }
    }

    pub fn unclip(&mut self) {
        unsafe {
            let _ = RestoreDC(self.hdc, -1);
        }
    }

    // ---------------- widgets ----------------

    pub fn button(&mut self, r: Rect, label: &str, action: Action, kind: ButtonKind, enabled: bool) {
        let (bg, fg, border) = if !enabled {
            (BG1, TEXT_DIM, BORDER_SOFT)
        } else {
            match kind {
                ButtonKind::Primary => (ACCENT_DARK, 0xEDE9FE, ACCENT),
                ButtonKind::Secondary => (BG2, TEXT, BORDER),
                ButtonKind::Danger => (RED_DARK, RED, 0x7F1D1D),
                ButtonKind::Success => (GREEN_DARK, GREEN, GREEN),
            }
        };
        self.round(r, bg, 5);
        self.frame(r, border);
        self.text_c(r, label, self.fonts.bold, fg);
        self.hits.push(Hit {
            rect: r,
            action,
            enabled,
        });
    }

    pub fn small_button(
        &mut self,
        r: Rect,
        label: &str,
        action: Action,
        kind: ButtonKind,
        enabled: bool,
    ) {
        let (bg, fg, border) = if !enabled {
            (BG1, TEXT_DIM, BORDER_SOFT)
        } else {
            match kind {
                ButtonKind::Primary => (ACCENT_DARK, 0xEDE9FE, ACCENT),
                ButtonKind::Secondary => (BG2, TEXT_SUB, BORDER),
                ButtonKind::Danger => (RED_DARK, RED, 0x7F1D1D),
                ButtonKind::Success => (GREEN_DARK, GREEN, GREEN),
            }
        };
        self.round(r, bg, 4);
        self.frame(r, border);
        self.text_c(r, label, self.fonts.small, fg);
        self.hits.push(Hit {
            rect: r,
            action,
            enabled,
        });
    }

    pub fn chip(&mut self, r: Rect, label: &str, action: Action, active: bool, count: usize) {
        let text = if count > 0 {
            format!("{} {}", label, count)
        } else {
            label.to_string()
        };
        self.round(r, if active { BG3 } else { BG1 }, 12);
        self.frame(r, if active { ACCENT } else { BORDER_SOFT });
        self.text_c(
            r,
            &text,
            self.fonts.small,
            if active { TEXT } else { TEXT_SUB },
        );
        self.hits.push(Hit {
            rect: r,
            action,
            enabled: true,
        });
    }

    pub fn checkbox(&mut self, r: Rect, checked: bool, action: Action, enabled: bool) {
        let box_r = Rect::new(r.x, r.y + (r.h - 16) / 2, 16, 16);
        self.round(box_r, if checked { ACCENT } else { BG1 }, 3);
        self.frame(box_r, if checked { ACCENT } else { BORDER });
        if checked {
            self.thick_line(r.x + 4, r.y + r.h / 2, r.x + 7, r.y + r.h / 2 + 3, 0xFFFFFF, 2);
            self.thick_line(r.x + 7, r.y + r.h / 2 + 3, r.x + 12, r.y + r.h / 2 - 3, 0xFFFFFF, 2);
        }
        self.hits.push(Hit {
            rect: r,
            action,
            enabled,
        });
    }

    pub fn toggle(&mut self, r: Rect, on: bool, action: Action, enabled: bool) {
        let pill = Rect::new(r.x + (r.w - 38) / 2, r.y + (r.h - 18) / 2, 38, 18);
        self.round(
            pill,
            if !enabled {
                BG1
            } else if on {
                0x15803D
            } else {
                BG3
            },
            9,
        );
        self.frame(pill, if on { GREEN } else { BORDER });
        let knob_x = if on { pill.right() - 17 } else { pill.x + 2 };
        self.round(Rect::new(knob_x, pill.y + 2, 14, 14), TEXT, 7);
        self.hits.push(Hit {
            rect: r,
            action,
            enabled,
        });
    }

    pub fn search_box(&mut self, r: Rect, text: &str, focused: bool, action: Action) {
        self.round(r, BG1, 5);
        self.frame(r, if focused { ACCENT } else { BORDER });
        let inner = Rect::new(r.x + 10, r.y, r.w - 20, r.h);
        if text.is_empty() && !focused {
            self.text_l(inner, "Search...", self.fonts.body, TEXT_DIM);
        } else {
            let shown = if focused {
                format!("{}|", text)
            } else {
                text.to_string()
            };
            self.text_l(inner, &shown, self.fonts.body, TEXT);
        }
        self.hits.push(Hit {
            rect: r,
            action,
            enabled: true,
        });
    }

    pub fn badge(&mut self, r: Rect, label: &str, fg: u32, bg: u32) {
        self.round(r, bg, 4);
        self.frame(r, fg);
        self.text_c(r, label, self.fonts.small, fg);
    }

    pub fn risk_color(risk: RiskLevel) -> u32 {
        match risk {
            RiskLevel::Protected => RED,
            RiskLevel::Warning => AMBER,
            RiskLevel::Recommended => GREEN,
            RiskLevel::Optional => SKY,
            RiskLevel::Info => TEXT_DIM,
        }
    }
}

use crate::models::RiskLevel;

#[derive(Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Danger,
    Success,
}

pub struct Modal {
    pub title: String,
    pub message: String,
    pub yes_no: bool,
    pub pending: Option<Action>,
    pub lines: Vec<String>,
    pub scroll: i32,
    pub extra: Option<(String, Action)>,
}

impl Modal {
    pub fn info(title: &str, message: String) -> Self {
        Self {
            title: title.into(),
            message,
            yes_no: false,
            pending: None,
            lines: Vec::new(),
            scroll: 0,
            extra: None,
        }
    }

    pub fn confirm(title: &str, message: String, action: Action) -> Self {
        Self {
            title: title.into(),
            message,
            yes_no: true,
            pending: Some(action),
            lines: Vec::new(),
            scroll: 0,
            extra: None,
        }
    }

    pub fn report(title: &str, lines: Vec<String>) -> Self {
        Self {
            title: title.into(),
            message: String::new(),
            yes_no: false,
            pending: None,
            lines,
            scroll: 0,
            extra: None,
        }
    }
}
