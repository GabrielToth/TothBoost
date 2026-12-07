use super::*;

const ROW_H: i32 = 30;
const HEAD_H: i32 = 28;

fn cols(x: i32, w: i32, fixed: &[i32]) -> Vec<(i32, i32)> {
    let mut spans = Vec::new();
    let mut cx = x;
    for fw in fixed {
        spans.push((cx, *fw));
        cx += *fw;
    }
    spans.push((cx, (x + w - cx).max(80)));
    spans
}

impl App {
    fn screen_title(&self, c: &mut Canvas, x: i32, y: i32, w: i32) -> i32 {
        c.text_l(Rect::new(x, y, w, 26), self.tab.label(), c.fonts.title, TEXT);
        c.text_l(
            Rect::new(x, y + 27, w, 18),
            self.tab.subtitle(),
            c.fonts.small,
            TEXT_SUB,
        );
        y + 54
    }

    fn draw_scrollbar(
        &self,
        c: &mut Canvas,
        x: i32,
        top: i32,
        view_h: i32,
        scroll: i32,
        total_h: i32,
    ) {
        if total_h <= view_h || view_h <= 0 {
            return;
        }
        c.fill(Rect::new(x - 7, top, 4, view_h), BG1);
        let thumb_h = ((view_h as f32 * view_h as f32) / total_h as f32)
            .max(24.0)
            .min(view_h as f32) as i32;
        let max_scroll = total_h - view_h;
        let pos = (scroll as f32 / max_scroll as f32 * (view_h - thumb_h) as f32) as i32;
        c.round(Rect::new(x - 7, top + pos, 4, thumb_h), BG3, 2);
    }

    fn empty_table(&self, c: &mut Canvas, x: i32, y: i32, w: i32) {
        c.text_c(
            Rect::new(x, y, w, 60),
            "Nothing matches the current search / filter.",
            c.fonts.body,
            TEXT_DIM,
        );
    }

    // -----------------------------------------------------------------------
    // Processes
    // -----------------------------------------------------------------------
    pub(super) fn draw_processes(&mut self, c: &mut Canvas, x: i32, y0: i32, w: i32, h: i32) {
        let bottom = y0 + h;
        let y = self.screen_title(c, x, y0, w);

        let search = Rect::new(x, y, 240, 30);
        c.search_box(
            search,
            &self.search[Tab::Processes.index()],
            self.focus == Focus::Search(Tab::Processes.index()),
            Action::Focus(Focus::Search(Tab::Processes.index())),
        );
        let mut bx = search.right() + 8;
        c.button(Rect::new(bx, y, 86, 30), "Refresh", Action::Refresh(Tab::Processes), ButtonKind::Secondary, true);
        bx += 92;
        c.button(Rect::new(bx, y, 90, 30), "Select all", Action::SelectAll(Tab::Processes), ButtonKind::Secondary, true);
        bx += 96;
        c.button(Rect::new(bx, y, 106, 30), "End selected", Action::ProcKillSelected, ButtonKind::Danger, true);
        bx += 112;
        c.button(Rect::new(bx, y, 118, 30), "Restart selected", Action::ProcRestartSelected, ButtonKind::Secondary, true);

        let y2 = y + 40;
        c.checkbox(
            Rect::new(x, y2, 20, 24),
            self.auto_refresh,
            Action::ToggleAutoRefresh,
            true,
        );
        c.text_l(Rect::new(x + 26, y2, 190, 24), "Auto-refresh (2s)", c.fonts.small, TEXT_SUB);
        c.checkbox(
            Rect::new(x + 230, y2, 20, 24),
            self.show_system,
            Action::ToggleShowSystem,
            true,
        );
        c.text_l(
            Rect::new(x + 256, y2, 240, 24),
            "Show protected Windows processes",
            c.fonts.small,
            TEXT_SUB,
        );

        let visible = self.visible_processes();
        let selected = self.checked_count(Tab::Processes);
        c.text_r(
            Rect::new(x + w - 310, y2, 310, 24),
            &format!(
                "{} listed / {} total | {} selected",
                visible.len(),
                self.processes.len(),
                selected
            ),
            c.fonts.small,
            TEXT_DIM,
        );

        let top = y2 + 30;
        let spans = cols(x, w, &[30, 58, 176, 78, 58, 108, 118]);
        let labels = ["", "PID", "PROCESS", "RAM", "CPU", "DISK I/O", "ACTIONS", "PATH"];
        c.fill(Rect::new(x, top, w, HEAD_H), BG2);
        for (i, label) in labels.iter().enumerate() {
            if label.is_empty() {
                continue;
            }
            c.text_l(
                Rect::new(spans[i].0 + 4, top, spans[i].1 - 8, HEAD_H),
                label,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.hline(x, x + w, top + HEAD_H, BORDER);

        let view_top = top + HEAD_H;
        let view_h = (bottom - view_top - 10).max(60);
        let total_h = visible.len() as i32 * ROW_H;
        let idx = Tab::Processes.index();
        self.max_scroll[idx] = (total_h - view_h).max(0);
        self.scroll[idx] = self.scroll[idx].clamp(0, self.max_scroll[idx]);
        let scroll = self.scroll[idx];

        c.clip(Rect::new(x, view_top, w, view_h));
        for (row, &pidx) in visible.iter().enumerate() {
            let ry = view_top + row as i32 * ROW_H - scroll;
            if ry + ROW_H < view_top || ry > view_top + view_h {
                continue;
            }
            let p = &self.processes[pidx];
            c.fill(
                Rect::new(x, ry, w, ROW_H),
                if row % 2 == 0 { BG1 } else { ROW_ALT },
            );
            c.hline(x, x + w, ry + ROW_H - 1, BORDER_SOFT);

            let key = p.pid.to_string();
            c.checkbox(
                Rect::new(spans[0].0 + 5, ry, 20, ROW_H),
                self.checked[idx].contains(&key),
                Action::ToggleCheck(Tab::Processes, key),
                true,
            );
            c.text_l(
                Rect::new(spans[1].0 + 4, ry, spans[1].1 - 8, ROW_H),
                &p.pid.to_string(),
                c.fonts.mono,
                TEXT_DIM,
            );
            c.text_l(
                Rect::new(spans[2].0 + 4, ry, spans[2].1 - 8, ROW_H),
                &p.name,
                c.fonts.bold,
                if p.is_protected { TEXT_SUB } else { TEXT },
            );
            c.text_l(
                Rect::new(spans[3].0 + 4, ry, spans[3].1 - 8, ROW_H),
                &format!("{} MB", p.memory_mb),
                c.fonts.body,
                TEXT,
            );
            let cpu = if p.cpu_percent < 0.0 {
                "-".to_string()
            } else {
                format!("{:.1}%", p.cpu_percent)
            };
            c.text_l(
                Rect::new(spans[4].0 + 4, ry, spans[4].1 - 8, ROW_H),
                &cpu,
                c.fonts.body,
                TEXT_SUB,
            );
            let io = if p.io_read_kbs < 0.0 {
                "-".to_string()
            } else {
                format!("{:.0} KB/s", p.io_read_kbs + p.io_write_kbs)
            };
            c.text_l(
                Rect::new(spans[5].0 + 4, ry, spans[5].1 - 8, ROW_H),
                &io,
                c.fonts.body,
                TEXT_SUB,
            );

            let act = spans[6];
            c.small_button(
                Rect::new(act.0 + 2, ry + 5, 46, 20),
                "End",
                Action::ProcKill(pidx),
                ButtonKind::Danger,
                !p.is_protected,
            );
            c.small_button(
                Rect::new(act.0 + 52, ry + 5, 60, 20),
                "Restart",
                Action::ProcRestart(pidx),
                ButtonKind::Secondary,
                !p.is_protected,
            );
            let path_text = if p.path.is_empty() {
                p.protection_label()
            } else {
                p.path.as_str()
            };
            c.text_l(
                Rect::new(spans[7].0 + 4, ry, spans[7].1 - 8, ROW_H),
                path_text,
                c.fonts.small,
                if p.is_protected { TEXT_DIM } else { TEXT_SUB },
            );
        }
        c.unclip();

        if visible.is_empty() {
            self.empty_table(c, x, view_top, w);
        }
        self.draw_scrollbar(c, x + w, view_top, view_h, scroll, total_h);
    }

    // -----------------------------------------------------------------------
    // Startup apps
    // -----------------------------------------------------------------------
    pub(super) fn draw_startups(&mut self, c: &mut Canvas, x: i32, y0: i32, w: i32, h: i32) {
        let bottom = y0 + h;
        let y = self.screen_title(c, x, y0, w);

        let search = Rect::new(x, y, 240, 30);
        c.search_box(
            search,
            &self.search[Tab::Startup.index()],
            self.focus == Focus::Search(Tab::Startup.index()),
            Action::Focus(Focus::Search(Tab::Startup.index())),
        );
        let mut bx = search.right() + 8;
        c.button(Rect::new(bx, y, 86, 30), "Refresh", Action::Refresh(Tab::Startup), ButtonKind::Secondary, true);
        bx += 92;
        c.button(Rect::new(bx, y, 90, 30), "Select all", Action::SelectAll(Tab::Startup), ButtonKind::Secondary, true);
        bx += 96;
        c.button(Rect::new(bx, y, 90, 30), "Enable", Action::StartupEnableSelected, ButtonKind::Success, true);
        bx += 96;
        c.button(Rect::new(bx, y, 170, 30), "Disable (quarantine)", Action::StartupDisableSelected, ButtonKind::Danger, true);

        let y2 = y + 40;
        let all = self.startups.len();
        let active = self.startups.iter().filter(|s| !s.disabled_by_tothboost).count();
        let disabled = all - active;
        let chips: [(&str, usize, usize); 3] = [
            ("All", 0, all),
            ("Active", 1, active),
            ("Disabled", 2, disabled),
        ];
        let mut cx = x;
        for (label, filter, count) in chips {
            let cw = 74 + (count.to_string().len() as i32 * 7);
            c.chip(
                Rect::new(cx, y2, cw, 24),
                label,
                Action::FilterStartup(filter),
                self.startup_filter == filter,
                count,
            );
            cx += cw + 6;
        }
        c.text_r(
            Rect::new(x + w - 360, y2, 360, 24),
            "Quarantine keeps every disabled item recoverable.",
            c.fonts.small,
            TEXT_DIM,
        );

        let top = y2 + 32;
        let spans = cols(x, w, &[30, 56, 190, 170, 150]);
        let labels = ["", "STATE", "NAME", "LOCATION", "STATUS", "COMMAND"];
        c.fill(Rect::new(x, top, w, HEAD_H), BG2);
        for (i, label) in labels.iter().enumerate() {
            if label.is_empty() {
                continue;
            }
            c.text_l(
                Rect::new(spans[i].0 + 4, top, spans[i].1 - 8, HEAD_H),
                label,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.hline(x, x + w, top + HEAD_H, BORDER);

        let view_top = top + HEAD_H;
        let view_h = (bottom - view_top - 10).max(60);
        let visible = self.visible_startups();
        let total_h = visible.len() as i32 * ROW_H;
        let idx = Tab::Startup.index();
        self.max_scroll[idx] = (total_h - view_h).max(0);
        self.scroll[idx] = self.scroll[idx].clamp(0, self.max_scroll[idx]);
        let scroll = self.scroll[idx];

        c.clip(Rect::new(x, view_top, w, view_h));
        for (row, &sidx) in visible.iter().enumerate() {
            let ry = view_top + row as i32 * ROW_H - scroll;
            if ry + ROW_H < view_top || ry > view_top + view_h {
                continue;
            }
            let item = &self.startups[sidx];
            c.fill(
                Rect::new(x, ry, w, ROW_H),
                if row % 2 == 0 { BG1 } else { ROW_ALT },
            );
            c.hline(x, x + w, ry + ROW_H - 1, BORDER_SOFT);

            let key = Self::startup_key(item);
            c.checkbox(
                Rect::new(spans[0].0 + 5, ry, 20, ROW_H),
                self.checked[idx].contains(&key),
                Action::ToggleCheck(Tab::Startup, key),
                true,
            );
            c.toggle(
                Rect::new(spans[1].0, ry, 50, ROW_H),
                !item.disabled_by_tothboost,
                Action::StartupToggle(sidx),
                true,
            );
            c.text_l(
                Rect::new(spans[2].0 + 4, ry, spans[2].1 - 8, ROW_H),
                &item.name,
                c.fonts.bold,
                TEXT,
            );
            c.text_l(
                Rect::new(spans[3].0 + 4, ry, spans[3].1 - 8, ROW_H),
                &item.location,
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(spans[4].0 + 4, ry, spans[4].1 - 8, ROW_H),
                item.status_label(),
                c.fonts.small,
                if item.disabled_by_tothboost { AMBER } else { GREEN },
            );
            c.text_l(
                Rect::new(spans[5].0 + 4, ry, spans[5].1 - 8, ROW_H),
                &item.command,
                c.fonts.small,
                TEXT_SUB,
            );
        }
        c.unclip();

        if visible.is_empty() {
            self.empty_table(c, x, view_top, w);
        }
        self.draw_scrollbar(c, x + w, view_top, view_h, scroll, total_h);
    }

    // -----------------------------------------------------------------------
    // Services
    // -----------------------------------------------------------------------
    pub(super) fn draw_services(&mut self, c: &mut Canvas, x: i32, y0: i32, w: i32, h: i32) {
        let bottom = y0 + h;
        let y = self.screen_title(c, x, y0, w);

        let search = Rect::new(x, y, 240, 30);
        c.search_box(
            search,
            &self.search[Tab::Services.index()],
            self.focus == Focus::Search(Tab::Services.index()),
            Action::Focus(Focus::Search(Tab::Services.index())),
        );
        let mut bx = search.right() + 8;
        c.button(Rect::new(bx, y, 86, 30), "Refresh", Action::Refresh(Tab::Services), ButtonKind::Secondary, true);
        bx += 92;
        c.button(Rect::new(bx, y, 90, 30), "Select all", Action::SelectAll(Tab::Services), ButtonKind::Secondary, true);
        bx += 96;
        c.button(Rect::new(bx, y, 90, 30), "Enable", Action::SvcEnableSelected, ButtonKind::Success, true);
        bx += 96;
        c.button(Rect::new(bx, y, 96, 30), "Disable", Action::SvcDisableSelected, ButtonKind::Danger, true);

        let y2 = y + 40;
        let counts = [
            ("All", 0, self.services.len()),
            (
                "Recommended",
                1,
                self.services
                    .iter()
                    .filter(|s| s.risk == crate::models::RiskLevel::Recommended)
                    .count(),
            ),
            (
                "Optional",
                2,
                self.services
                    .iter()
                    .filter(|s| s.risk == crate::models::RiskLevel::Optional)
                    .count(),
            ),
            (
                "Caution",
                3,
                self.services
                    .iter()
                    .filter(|s| s.risk == crate::models::RiskLevel::Warning)
                    .count(),
            ),
            (
                "Protected",
                4,
                self.services
                    .iter()
                    .filter(|s| s.risk == crate::models::RiskLevel::Protected)
                    .count(),
            ),
            (
                "Disabled",
                5,
                self.services.iter().filter(|s| s.start_type == 4).count(),
            ),
            (
                "Running",
                6,
                self.services.iter().filter(|s| s.is_running()).count(),
            ),
        ];
        let mut cx = x;
        for (label, filter, count) in counts {
            let cw = 54 + label.len() as i32 * 6 + count.to_string().len() as i32 * 7;
            c.chip(
                Rect::new(cx, y2, cw, 24),
                label,
                Action::FilterSvc(filter),
                self.svc_filter == filter,
                count,
            );
            cx += cw + 5;
        }

        let y3 = y2 + 34;
        c.button(Rect::new(x, y3, 150, 28), "Apply gaming profile", Action::SvcApplyGameProfile, ButtonKind::Primary, true);
        c.button(Rect::new(x + 158, y3, 144, 28), "Restore baseline", Action::SvcRestoreBaseline, ButtonKind::Secondary, true);
        c.text_r(
            Rect::new(x + w - 420, y3, 420, 28),
            &format!(
                "{} selected | {} visible",
                self.checked_count(Tab::Services),
                self.visible_services().len()
            ),
            c.fonts.small,
            TEXT_DIM,
        );

        let top = y3 + 36;
        let spans = cols(x, w, &[30, 56, 160, 180, 88, 70, 120, 95]);
        let labels = ["", "STATE", "NAME", "DISPLAY NAME", "START", "STATUS", "RISK", "CATEGORY", "DESCRIPTION"];
        c.fill(Rect::new(x, top, w, HEAD_H), BG2);
        for (i, label) in labels.iter().enumerate() {
            if label.is_empty() {
                continue;
            }
            c.text_l(
                Rect::new(spans[i].0 + 4, top, spans[i].1 - 8, HEAD_H),
                label,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.hline(x, x + w, top + HEAD_H, BORDER);

        let view_top = top + HEAD_H;
        let view_h = (bottom - view_top - 10).max(60);
        let visible = self.visible_services();
        let total_h = visible.len() as i32 * ROW_H;
        let idx = Tab::Services.index();
        self.max_scroll[idx] = (total_h - view_h).max(0);
        self.scroll[idx] = self.scroll[idx].clamp(0, self.max_scroll[idx]);
        let scroll = self.scroll[idx];

        c.clip(Rect::new(x, view_top, w, view_h));
        for (row, &sidx) in visible.iter().enumerate() {
            let ry = view_top + row as i32 * ROW_H - scroll;
            if ry + ROW_H < view_top || ry > view_top + view_h {
                continue;
            }
            let s = &self.services[sidx];
            c.fill(
                Rect::new(x, ry, w, ROW_H),
                if row % 2 == 0 { BG1 } else { ROW_ALT },
            );
            c.hline(x, x + w, ry + ROW_H - 1, BORDER_SOFT);

            c.checkbox(
                Rect::new(spans[0].0 + 5, ry, 20, ROW_H),
                self.checked[idx].contains(&s.name),
                Action::ToggleCheck(Tab::Services, s.name.clone()),
                true,
            );
            c.toggle(
                Rect::new(spans[1].0, ry, 50, ROW_H),
                s.is_on(),
                Action::SvcToggle(sidx),
                !s.is_protected,
            );
            c.text_l(
                Rect::new(spans[2].0 + 4, ry, spans[2].1 - 8, ROW_H),
                &s.name,
                c.fonts.bold,
                if s.is_protected { TEXT_SUB } else { TEXT },
            );
            c.text_l(
                Rect::new(spans[3].0 + 4, ry, spans[3].1 - 8, ROW_H),
                &s.display_name,
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(spans[4].0 + 4, ry, spans[4].1 - 8, ROW_H),
                s.start_label(),
                c.fonts.small,
                if s.start_type == 4 { AMBER } else { TEXT_SUB },
            );
            let status = if s.status.is_empty() {
                "-"
            } else {
                s.status.as_str()
            };
            c.text_l(
                Rect::new(spans[5].0 + 4, ry, spans[5].1 - 8, ROW_H),
                status,
                c.fonts.small,
                if s.is_running() { GREEN } else { TEXT_DIM },
            );
            c.text_l(
                Rect::new(spans[6].0 + 4, ry, spans[6].1 - 8, ROW_H),
                s.risk.label(),
                c.fonts.small,
                Canvas::risk_color(s.risk),
            );
            c.text_l(
                Rect::new(spans[7].0 + 4, ry, spans[7].1 - 8, ROW_H),
                &s.category,
                c.fonts.small,
                TEXT_SUB,
            );
            let description = if s.description.is_empty() {
                "-"
            } else if s.description.starts_with('@') {
                "System component"
            } else {
                s.description.as_str()
            };
            c.text_l(
                Rect::new(spans[8].0 + 4, ry, spans[8].1 - 8, ROW_H),
                description,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.unclip();

        if visible.is_empty() {
            self.empty_table(c, x, view_top, w);
        }
        self.draw_scrollbar(c, x + w, view_top, view_h, scroll, total_h);
    }

    // -----------------------------------------------------------------------
    // Scheduled tasks
    // -----------------------------------------------------------------------
    pub(super) fn draw_tasks(&mut self, c: &mut Canvas, x: i32, y0: i32, w: i32, h: i32) {
        let bottom = y0 + h;
        let y = self.screen_title(c, x, y0, w);

        let search = Rect::new(x, y, 240, 30);
        c.search_box(
            search,
            &self.search[Tab::Tasks.index()],
            self.focus == Focus::Search(Tab::Tasks.index()),
            Action::Focus(Focus::Search(Tab::Tasks.index())),
        );
        let mut bx = search.right() + 8;
        c.button(Rect::new(bx, y, 86, 30), "Refresh", Action::Refresh(Tab::Tasks), ButtonKind::Secondary, true);
        bx += 92;
        c.button(Rect::new(bx, y, 90, 30), "Select all", Action::SelectAll(Tab::Tasks), ButtonKind::Secondary, true);
        bx += 96;
        c.button(Rect::new(bx, y, 90, 30), "Enable", Action::TaskEnableSelected, ButtonKind::Success, true);
        bx += 96;
        c.button(Rect::new(bx, y, 96, 30), "Disable", Action::TaskDisableSelected, ButtonKind::Danger, true);

        let y2 = y + 40;
        let all = self.tasks.len();
        let enabled = self.tasks.iter().filter(|t| t.is_enabled).count();
        let chips: [(&str, usize, usize); 3] = [
            ("All", 0, all),
            ("Enabled", 1, enabled),
            ("Disabled", 2, all - enabled),
        ];
        let mut cx = x;
        for (label, filter, count) in chips {
            let cw = 54 + label.len() as i32 * 6 + count.to_string().len() as i32 * 7;
            c.chip(
                Rect::new(cx, y2, cw, 24),
                label,
                Action::FilterTask(filter),
                self.task_filter == filter,
                count,
            );
            cx += cw + 6;
        }
        c.text_r(
            Rect::new(x + w - 380, y2, 380, 24),
            &format!("{} selected", self.checked_count(Tab::Tasks)),
            c.fonts.small,
            TEXT_DIM,
        );

        let top = y2 + 32;
        let spans = cols(x, w, &[30, 56, 210, 80, 140]);
        let labels = ["", "STATE", "NAME", "STATUS", "AUTHOR", "PATH"];
        c.fill(Rect::new(x, top, w, HEAD_H), BG2);
        for (i, label) in labels.iter().enumerate() {
            if label.is_empty() {
                continue;
            }
            c.text_l(
                Rect::new(spans[i].0 + 4, top, spans[i].1 - 8, HEAD_H),
                label,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.hline(x, x + w, top + HEAD_H, BORDER);

        let view_top = top + HEAD_H;
        let view_h = (bottom - view_top - 10).max(60);
        let visible = self.visible_tasks();
        let total_h = visible.len() as i32 * ROW_H;
        let idx = Tab::Tasks.index();
        self.max_scroll[idx] = (total_h - view_h).max(0);
        self.scroll[idx] = self.scroll[idx].clamp(0, self.max_scroll[idx]);
        let scroll = self.scroll[idx];

        c.clip(Rect::new(x, view_top, w, view_h));
        for (row, &tidx) in visible.iter().enumerate() {
            let ry = view_top + row as i32 * ROW_H - scroll;
            if ry + ROW_H < view_top || ry > view_top + view_h {
                continue;
            }
            let t = &self.tasks[tidx];
            c.fill(
                Rect::new(x, ry, w, ROW_H),
                if row % 2 == 0 { BG1 } else { ROW_ALT },
            );
            c.hline(x, x + w, ry + ROW_H - 1, BORDER_SOFT);

            c.checkbox(
                Rect::new(spans[0].0 + 5, ry, 20, ROW_H),
                self.checked[idx].contains(&t.full_path),
                Action::ToggleCheck(Tab::Tasks, t.full_path.clone()),
                true,
            );
            c.toggle(
                Rect::new(spans[1].0, ry, 50, ROW_H),
                t.is_enabled,
                Action::TaskToggle(tidx),
                true,
            );
            c.text_l(
                Rect::new(spans[2].0 + 4, ry, spans[2].1 - 8, ROW_H),
                &t.name,
                c.fonts.bold,
                TEXT,
            );
            c.text_l(
                Rect::new(spans[3].0 + 4, ry, spans[3].1 - 8, ROW_H),
                t.state_label(),
                c.fonts.small,
                if t.is_enabled { GREEN } else { AMBER },
            );
            c.text_l(
                Rect::new(spans[4].0 + 4, ry, spans[4].1 - 8, ROW_H),
                &t.author,
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(spans[5].0 + 4, ry, spans[5].1 - 8, ROW_H),
                &t.full_path,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.unclip();

        if visible.is_empty() {
            self.empty_table(c, x, view_top, w);
        }
        self.draw_scrollbar(c, x + w, view_top, view_h, scroll, total_h);
    }

    // -----------------------------------------------------------------------
    // Tweaks / utilities
    // -----------------------------------------------------------------------
    pub(super) fn draw_tweaks(&mut self, c: &mut Canvas, x: i32, y0: i32, w: i32, h: i32) {
        let bottom = y0 + h;
        let y = self.screen_title(c, x, y0, w);

        c.button(Rect::new(x, y, 136, 32), "Clean junk files", Action::CleanJunk, ButtonKind::Primary, true);
        c.button(Rect::new(x + 144, y, 136, 32), "Trim memory", Action::TrimMemory, ButtonKind::Secondary, true);
        c.button(Rect::new(x + 288, y, 112, 32), "Flush DNS", Action::FlushDns, ButtonKind::Secondary, true);
        let applied = self.tweaks.iter().filter(|t| t.is_applied).count();
        c.text_l(
            Rect::new(x + 412, y, 200, 32),
            &format!("{} of {} tweaks applied", applied, self.tweaks.len()),
            c.fonts.small,
            TEXT_DIM,
        );

        let search = Rect::new(x + w - 240, y, 240, 32);
        c.search_box(
            search,
            &self.search[Tab::Tweaks.index()],
            self.focus == Focus::Search(Tab::Tweaks.index()),
            Action::Focus(Focus::Search(Tab::Tweaks.index())),
        );

        let top = y + 44;
        let spans = cols(x, w, &[250, 80, 90]);
        let action_x = x + w - 90;
        let labels = ["TWEAK", "CATEGORY", "STATUS", "DESCRIPTION"];
        c.fill(Rect::new(x, top, w, HEAD_H), BG2);
        for (i, label) in labels.iter().enumerate() {
            let width = if i == 3 { spans[3].1 - 96 } else { spans[i].1 - 8 };
            c.text_l(
                Rect::new(spans[i].0 + 4, top, width.max(40), HEAD_H),
                label,
                c.fonts.small,
                TEXT_DIM,
            );
        }
        c.text_r(
            Rect::new(action_x, top, 88, HEAD_H),
            "ACTION",
            c.fonts.small,
            TEXT_DIM,
        );
        c.hline(x, x + w, top + HEAD_H, BORDER);

        let view_top = top + HEAD_H;
        let view_h = (bottom - view_top - 10).max(60);
        let visible = self.visible_tweaks();
        let total_h = visible.len() as i32 * ROW_H;
        let idx = Tab::Tweaks.index();
        self.max_scroll[idx] = (total_h - view_h).max(0);
        self.scroll[idx] = self.scroll[idx].clamp(0, self.max_scroll[idx]);
        let scroll = self.scroll[idx];

        c.clip(Rect::new(x, view_top, w, view_h));
        for (row, &tidx) in visible.iter().enumerate() {
            let ry = view_top + row as i32 * ROW_H - scroll;
            if ry + ROW_H < view_top || ry > view_top + view_h {
                continue;
            }
            let t = &self.tweaks[tidx];
            c.fill(
                Rect::new(x, ry, w, ROW_H),
                if row % 2 == 0 { BG1 } else { ROW_ALT },
            );
            c.hline(x, x + w, ry + ROW_H - 1, BORDER_SOFT);
            c.text_l(
                Rect::new(spans[0].0 + 4, ry, spans[0].1 - 8, ROW_H),
                &t.name,
                c.fonts.bold,
                TEXT,
            );
            c.text_l(
                Rect::new(spans[1].0 + 4, ry, spans[1].1 - 8, ROW_H),
                &t.category,
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(spans[2].0 + 4, ry, spans[2].1 - 8, ROW_H),
                if t.is_applied { "Applied" } else { "Default" },
                c.fonts.small,
                if t.is_applied { GREEN } else { TEXT_DIM },
            );
            c.text_l(
                Rect::new(spans[3].0 + 4, ry, (spans[3].1 - 100).max(40), ROW_H),
                &t.description,
                c.fonts.small,
                TEXT_SUB,
            );
            if t.is_applied {
                c.small_button(
                    Rect::new(action_x, ry + 5, 84, 20),
                    "Revert",
                    Action::TweakRevert(tidx),
                    ButtonKind::Secondary,
                    true,
                );
            } else {
                c.small_button(
                    Rect::new(action_x, ry + 5, 84, 20),
                    "Apply",
                    Action::TweakApply(tidx),
                    ButtonKind::Primary,
                    true,
                );
            }
        }
        c.unclip();

        if visible.is_empty() {
            self.empty_table(c, x, view_top, w);
        }
        self.draw_scrollbar(c, x + w, view_top, view_h, scroll, total_h);
    }

    // -----------------------------------------------------------------------
    // Profiles & restore points
    // -----------------------------------------------------------------------
    pub(super) fn draw_profiles(&mut self, c: &mut Canvas, x: i32, y0: i32, w: i32, h: i32) {
        let y = self.screen_title(c, x, y0, w);

        c.text_l(Rect::new(x, y, 300, 22), "PROFILES", c.fonts.h2, TEXT);
        c.text_r(
            Rect::new(x + w - 420, y, 420, 22),
            &format!("Active profile: {}", self.current_profile),
            c.fonts.small,
            TEXT_SUB,
        );
        let input = Rect::new(x, y + 28, 280, 30);
        c.search_box(
            input,
            &self.new_profile,
            self.focus == Focus::NewProfile,
            Action::Focus(Focus::NewProfile),
        );
        c.button(Rect::new(input.right() + 8, y + 28, 96, 30), "Create", Action::ProfileCreate, ButtonKind::Primary, true);
        c.text_l(
            Rect::new(input.right() + 114, y + 28, 420, 30),
            "Profiles capture services, tasks, startup items and tweaks.",
            c.fonts.small,
            TEXT_DIM,
        );

        let top = y + 70;
        let name_w = 180;
        let created_w = 125;
        let saved_w = 125;
        let host_w = 110;
        let act_x = x + name_w + created_w + saved_w + host_w;
        let act_w = (x + w - act_x).max(270);
        c.fill(Rect::new(x, top, w, HEAD_H), BG2);
        let headers = [
            ("NAME", x, name_w),
            ("CREATED", x + name_w, created_w),
            ("LAST SAVED", x + name_w + created_w, saved_w),
            ("HOST", x + name_w + created_w + saved_w, host_w),
        ];
        for (label, cx, cw) in headers {
            c.text_l(Rect::new(cx + 4, top, cw - 8, HEAD_H), label, c.fonts.small, TEXT_DIM);
        }
        c.text_l(
            Rect::new(act_x + 4, top, act_w - 8, HEAD_H),
            "ACTIONS",
            c.fonts.small,
            TEXT_DIM,
        );
        c.hline(x, x + w, top + HEAD_H, BORDER);

        let mut ry = top + HEAD_H;
        c.clip(Rect::new(x, ry, w, (y0 + h - ry).max(60)));
        for (i, profile) in self.profiles.iter().enumerate() {
            let row_bg = if i % 2 == 0 { BG1 } else { ROW_ALT };
            c.fill(Rect::new(x, ry, w, 34), row_bg);
            c.hline(x, x + w, ry + 33, BORDER_SOFT);
            let active = profile.name.eq_ignore_ascii_case(&self.current_profile);
            c.text_l(
                Rect::new(x + 4, ry, name_w - 8, 34),
                &profile.name,
                c.fonts.bold,
                if active { ACCENT } else { TEXT },
            );
            c.text_l(
                Rect::new(x + name_w + 4, ry, created_w - 8, 34),
                &crate::util::format_unix(profile.created_unix),
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(x + name_w + created_w + 4, ry, saved_w - 8, 34),
                &profile
                    .last_saved_unix
                    .map(crate::util::format_unix)
                    .unwrap_or_else(|| "-".into()),
                c.fonts.small,
                TEXT_SUB,
            );
            let host = if profile.host.is_empty() {
                "-"
            } else {
                profile.host.as_str()
            };
            c.text_l(
                Rect::new(x + name_w + created_w + saved_w + 4, ry, host_w - 8, 34),
                host,
                c.fonts.small,
                TEXT_SUB,
            );
            c.small_button(
                Rect::new(act_x + 2, ry + 7, 58, 20),
                "Select",
                Action::ProfileSelect(i),
                ButtonKind::Secondary,
                !active,
            );
            c.small_button(
                Rect::new(act_x + 64, ry + 7, 58, 20),
                "Save",
                Action::ProfileSave(i),
                ButtonKind::Primary,
                true,
            );
            c.small_button(
                Rect::new(act_x + 126, ry + 7, 58, 20),
                "Apply",
                Action::ProfileApply(i),
                ButtonKind::Secondary,
                true,
            );
            c.small_button(
                Rect::new(act_x + 188, ry + 7, 64, 20),
                "Delete",
                Action::ProfileDelete(i),
                ButtonKind::Danger,
                !profile.is_default,
            );
            ry += 34;
        }
        c.unclip();

        ry += 18;
        c.text_l(Rect::new(x, ry, 340, 22), "SYSTEM RESTORE POINTS", c.fonts.h2, TEXT);
        let input = Rect::new(x, ry + 28, 300, 30);
        c.search_box(
            input,
            &self.new_restore,
            self.focus == Focus::NewRestore,
            Action::Focus(Focus::NewRestore),
        );
        c.button(Rect::new(input.right() + 8, ry + 28, 120, 30), "Create point", Action::RpCreate, ButtonKind::Primary, true);
        c.button(Rect::new(input.right() + 136, ry + 28, 90, 30), "Refresh", Action::RpRefresh, ButtonKind::Secondary, true);
        c.text_l(
            Rect::new(input.right() + 238, ry + 28, 360, 30),
            "Windows may limit restore points to one per 24 hours.",
            c.fonts.small,
            TEXT_DIM,
        );

        let rtop = ry + 70;
        let seq_w = 50;
        let r_created_w = 150;
        let type_w = 130;
        let r_act_x = x + w - 150;
        c.fill(Rect::new(x, rtop, w, HEAD_H), BG2);
        c.text_l(Rect::new(x + 4, rtop, seq_w - 8, HEAD_H), "#", c.fonts.small, TEXT_DIM);
        c.text_l(Rect::new(x + seq_w + 4, rtop, r_created_w - 8, HEAD_H), "CREATED", c.fonts.small, TEXT_DIM);
        c.text_l(
            Rect::new(x + seq_w + r_created_w + 4, rtop, type_w - 8, HEAD_H),
            "TYPE",
            c.fonts.small,
            TEXT_DIM,
        );
        c.text_l(
            Rect::new(x + seq_w + r_created_w + type_w + 4, rtop, (r_act_x - x - seq_w - r_created_w - type_w - 8).max(80), HEAD_H),
            "DESCRIPTION",
            c.fonts.small,
            TEXT_DIM,
        );
        c.text_l(Rect::new(r_act_x + 4, rtop, 142, HEAD_H), "ACTIONS", c.fonts.small, TEXT_DIM);
        c.hline(x, x + w, rtop + HEAD_H, BORDER);

        let mut rry = rtop + HEAD_H;
        c.clip(Rect::new(x, rry, w, (y0 + h - rry).max(40)));
        if self.restore_points.is_empty() {
            c.text_l(
                Rect::new(x + 4, rry + 8, w - 8, 26),
                "No restore points found. System Protection may be disabled on this machine.",
                c.fonts.small,
                TEXT_DIM,
            );
        }
        for (i, point) in self.restore_points.iter().enumerate() {
            if rry + 28 > y0 + h {
                break;
            }
            c.fill(
                Rect::new(x, rry, w, 28),
                if i % 2 == 0 { BG1 } else { ROW_ALT },
            );
            c.hline(x, x + w, rry + 27, BORDER_SOFT);
            c.text_l(
                Rect::new(x + 4, rry, seq_w - 8, 28),
                &point.sequence_number.to_string(),
                c.fonts.mono,
                TEXT_DIM,
            );
            c.text_l(
                Rect::new(x + seq_w + 4, rry, r_created_w - 8, 28),
                &point.creation_time,
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(x + seq_w + r_created_w + 4, rry, type_w - 8, 28),
                &point.type_label(),
                c.fonts.small,
                TEXT_SUB,
            );
            c.text_l(
                Rect::new(
                    x + seq_w + r_created_w + type_w + 4,
                    rry,
                    (r_act_x - x - seq_w - r_created_w - type_w - 8).max(80),
                    28,
                ),
                &point.description,
                c.fonts.small,
                TEXT,
            );
            c.small_button(
                Rect::new(r_act_x + 2, rry + 4, 76, 20),
                "Restore",
                Action::RpRestore(i),
                ButtonKind::Secondary,
                true,
            );
            c.small_button(
                Rect::new(r_act_x + 82, rry + 4, 62, 20),
                "Delete",
                Action::RpDelete(i),
                ButtonKind::Danger,
                true,
            );
            rry += 28;
        }
        c.unclip();
    }

    // -----------------------------------------------------------------------
    // Modal
    // -----------------------------------------------------------------------
    pub(super) fn draw_modal(&self, c: &mut Canvas, w: i32, h: i32) {
        let Some(modal) = &self.modal else {
            return;
        };
        c.fill(Rect::new(0, 0, w, h), 0x05080C);
        let pw = 680.min(w - 60);
        let ph = 470.min(h - 60);
        let px = (w - pw) / 2;
        let py = (h - ph) / 2;
        c.round(Rect::new(px, py, pw, ph), BG1, 8);
        c.frame(Rect::new(px, py, pw, ph), BORDER);
        c.fill(Rect::new(px, py, pw, 52), BG2);
        c.text_l(
            Rect::new(px + 20, py, pw - 40, 52),
            &modal.title,
            c.fonts.h2,
            TEXT,
        );
        c.hline(px, px + pw, py + 52, BORDER);

        let body_top = py + 68;
        let body_bottom = py + ph - 66;
        if modal.lines.is_empty() {
            c.text_wrap(
                Rect::new(px + 20, body_top, pw - 40, body_bottom - body_top),
                &modal.message,
                c.fonts.body,
                TEXT_SUB,
            );
        } else {
            if !modal.message.is_empty() {
                c.text_wrap(
                    Rect::new(px + 20, body_top, pw - 40, 50),
                    &modal.message,
                    c.fonts.body,
                    TEXT_SUB,
                );
            }
            let list_top = body_top;
            let line_h = 18;
            let max_lines = ((body_bottom - list_top) / line_h).max(1) as usize;
            let scroll = modal.scroll.max(0) as usize;
            c.clip(Rect::new(px + 20, list_top, pw - 40, body_bottom - list_top));
            for (i, line) in modal.lines.iter().skip(scroll).take(max_lines).enumerate() {
                let color = if line.starts_with("[FAIL]") {
                    RED
                } else if line.starts_with("[OK]") {
                    GREEN
                } else if i == 0 {
                    TEXT
                } else {
                    TEXT_SUB
                };
                c.text_l(
                    Rect::new(px + 20, list_top + i as i32 * line_h, pw - 40, line_h),
                    line,
                    if i == 0 { c.fonts.bold } else { c.fonts.small },
                    color,
                );
            }
            c.unclip();
            if modal.lines.len() > max_lines {
                c.text_l(
                    Rect::new(px + 20, body_bottom + 2, 320, 16),
                    "Scroll with the mouse wheel for more lines.",
                    c.fonts.small,
                    TEXT_DIM,
                );
            }
        }

        let by = py + ph - 50;
        if modal.yes_no {
            c.button(Rect::new(px + pw - 136, by, 116, 32), "Yes, continue", Action::ModalYes, ButtonKind::Primary, true);
            c.button(Rect::new(px + pw - 246, by, 100, 32), "Cancel", Action::ModalNo, ButtonKind::Secondary, true);
        } else {
            let mut right = px + pw - 20;
            c.button(Rect::new(right - 100, by, 100, 32), "Close", Action::ModalClose, ButtonKind::Primary, true);
            right -= 110;
            if let Some((label, action)) = &modal.extra {
                c.button(Rect::new(right - 180, by, 180, 32), label, action.clone(), ButtonKind::Secondary, true);
            }
        }
    }
}

