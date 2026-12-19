// === START: [2026-11-30] Модуль вкладок и Split-дерева (выделен из app.rs) ===
use super::SshApp;
use crate::profile::SavedSplitNode;
use crate::rdp::RdpStatus;
use crate::session::{Session, SessionConnState};
#[cfg(not(target_os = "android"))]
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
#[cfg(target_os = "android")]
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::HashSet;

// === START: [2026-11-27] Поддержка Split Panes (SplitNode, Tab) и рассылки команд (BroadcastMode) ===
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BroadcastMode {
    Off,
    All,
    Selected,
}

#[derive(Clone)]
pub enum SplitNode {
    Leaf(usize),
    Split {
        horizontal: bool,
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    pub(super) fn split_leaf(&mut self, target: usize, new_idx: usize, horizontal: bool) -> bool {
        match self {
            SplitNode::Leaf(idx) if *idx == target => {
                *self = SplitNode::Split {
                    horizontal,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(target)),
                    second: Box::new(SplitNode::Leaf(new_idx)),
                };
                true
            }
            SplitNode::Leaf(_) => false,
            SplitNode::Split { first, second, .. } => {
                first.split_leaf(target, new_idx, horizontal)
                    || second.split_leaf(target, new_idx, horizontal)
            }
        }
    }

// === START: [2026-12-18] Построение сбалансированной пропорциональной сетки сплитов для N панелей ===
    pub fn balanced_grid(count: usize) -> Self {
        if count <= 1 {
            return SplitNode::Leaf(0);
        }
        let cols = (count as f32).sqrt().ceil() as usize;
        let rows = count.div_ceil(cols);
        let base = count / rows;
        let rem = count % rows;
        let mut row_nodes = Vec::with_capacity(rows);
        let mut next_idx = 0usize;
        for r in 0..rows {
            let row_len = base + usize::from(r < rem);
            let indices: Vec<usize> = (next_idx..next_idx + row_len).collect();
            next_idx += row_len;
            row_nodes.push(Self::build_weighted_slice(&indices, true));
        }
        Self::build_weighted_nodes(row_nodes, false)
    }

    fn build_weighted_slice(indices: &[usize], horizontal: bool) -> Self {
        if indices.len() <= 1 {
            return SplitNode::Leaf(indices.first().copied().unwrap_or(0));
        }
        let mid = indices.len() / 2;
        let (left, right) = indices.split_at(mid);
        let ratio = (left.len() as f32 / indices.len() as f32).clamp(0.15, 0.85);
        SplitNode::Split {
            horizontal,
            ratio,
            first: Box::new(Self::build_weighted_slice(left, horizontal)),
            second: Box::new(Self::build_weighted_slice(right, horizontal)),
        }
    }

    fn build_weighted_nodes(mut nodes: Vec<SplitNode>, horizontal: bool) -> Self {
        if nodes.len() <= 1 {
            return nodes.pop().unwrap_or(SplitNode::Leaf(0));
        }
        let total = nodes.len();
        let mid = total / 2;
        let right = nodes.split_off(mid);
        let left = nodes;
        let ratio = (left.len() as f32 / total as f32).clamp(0.15, 0.85);
        SplitNode::Split {
            horizontal,
            ratio,
            first: Box::new(Self::build_weighted_nodes(left, horizontal)),
            second: Box::new(Self::build_weighted_nodes(right, horizontal)),
        }
    }
// === END: [2026-12-18] Построение сбалансированной пропорциональной сетки сплитов для N панелей ===

    pub(super) fn remove_leaf(self, target: usize) -> Option<SplitNode> {
        match self {
            SplitNode::Leaf(idx) => {
                if idx == target {
                    None
                } else if idx > target {
                    Some(SplitNode::Leaf(idx - 1))
                } else {
                    Some(SplitNode::Leaf(idx))
                }
            }
            SplitNode::Split {
                horizontal,
                ratio,
                first,
                second,
            } => {
                let f = first.remove_leaf(target);
                let s = second.remove_leaf(target);
                match (f, s) {
                    (None, None) => None,
                    (Some(node), None) | (None, Some(node)) => Some(node),
                    (Some(nf), Some(ns)) => Some(SplitNode::Split {
                        horizontal,
                        ratio,
                        first: Box::new(nf),
                        second: Box::new(ns),
                    }),
                }
            }
        }
    }

    pub(super) fn to_saved(&self) -> SavedSplitNode {
        match self {
            SplitNode::Leaf(idx) => SavedSplitNode::Leaf(*idx),
            SplitNode::Split {
                horizontal,
                ratio,
                first,
                second,
            } => SavedSplitNode::Split {
                horizontal: *horizontal,
                ratio: *ratio,
                first: Box::new(first.to_saved()),
                second: Box::new(second.to_saved()),
            },
        }
    }

    pub(super) fn from_saved(s: &SavedSplitNode) -> Self {
        match s {
            SavedSplitNode::Leaf(idx) => SplitNode::Leaf(*idx),
            SavedSplitNode::Split {
                horizontal,
                ratio,
                first,
                second,
            } => SplitNode::Split {
                horizontal: *horizontal,
                ratio: *ratio,
                first: Box::new(SplitNode::from_saved(first)),
                second: Box::new(SplitNode::from_saved(second)),
            },
        }
    }
}

pub struct Tab {
    pub title: String,
    pub panes: Vec<Session>,
    pub layout: SplitNode,
    pub active_pane: usize,
    pub broadcast_mode: BroadcastMode,
    pub broadcast_targets: HashSet<usize>,
}

impl Tab {
    pub fn from_session(s: Session) -> Self {
        let title = s.title.clone();
        Self {
            title,
            panes: vec![s],
            layout: SplitNode::Leaf(0),
            active_pane: 0,
            broadcast_mode: BroadcastMode::Off,
            broadcast_targets: HashSet::new(),
        }
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.panes.get(self.active_pane)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut Session> {
        self.panes.get_mut(self.active_pane)
    }

    pub fn split_active(&mut self, horizontal: bool, new_s: Session) {
        let new_idx = self.panes.len();
        self.panes.push(new_s);
        if !self.layout.split_leaf(self.active_pane, new_idx, horizontal) {
            self.layout = SplitNode::Leaf(0);
        }
        self.active_pane = new_idx;
    }

    pub fn close_pane(&mut self, idx: usize) -> bool {
        if idx >= self.panes.len() {
            return self.panes.is_empty();
        }
        self.panes.remove(idx);
        if self.panes.is_empty() {
            return true;
        }
        let old_layout = std::mem::replace(&mut self.layout, SplitNode::Leaf(0));
        self.layout = old_layout.remove_leaf(idx).unwrap_or(SplitNode::Leaf(0));

        let mut new_targets = HashSet::new();
        for &t in &self.broadcast_targets {
            if t < idx {
                new_targets.insert(t);
            } else if t > idx {
                new_targets.insert(t - 1);
            }
        }
        self.broadcast_targets = new_targets;

        if self.active_pane >= self.panes.len() {
            self.active_pane = self.panes.len() - 1;
        } else if self.active_pane > idx {
            self.active_pane -= 1;
        }
        false
    }

    pub fn target_pane_indices(&self) -> Vec<usize> {
        match self.broadcast_mode {
            BroadcastMode::Off => vec![self.active_pane],
            BroadcastMode::All => (0..self.panes.len()).collect(),
            BroadcastMode::Selected => {
                // Если у активного окна кнопка 📡 выключена — ввод идёт ТОЛЬКО в это активное окно.
                // Если включена — ввод рассылается во все окна, у которых включена 📡.
                if !self.broadcast_targets.contains(&self.active_pane) {
                    return vec![self.active_pane];
                }
                let mut v: Vec<usize> = self
                    .broadcast_targets
                    .iter()
                    .copied()
                    .filter(|&i| i < self.panes.len())
                    .collect();
                v.sort_unstable();
                if v.is_empty() && self.active_pane < self.panes.len() {
                    v.push(self.active_pane);
                }
                v
            }
        }
    }

    pub fn send_input_targets(&mut self, data: &[u8]) {
        for idx in self.target_pane_indices() {
            if let Some(p) = self.panes.get_mut(idx) {
                p.send_input(data);
            }
        }
    }

    pub fn send_paste_targets(&mut self, text: &str) {
        for idx in self.target_pane_indices() {
            if let Some(p) = self.panes.get(idx) {
                p.send_paste_safe(text);
            }
        }
    }

    pub fn has_unread(&self) -> bool {
        self.panes.iter().any(|p| p.has_unread)
    }

    pub fn max_progress(&self) -> Option<f32> {
        self.panes
            .iter()
            .filter_map(|p| p.active_progress())
            .reduce(f32::max)
    }

    pub fn any_notify(&self) -> bool {
        self.panes.iter().any(|p| p.notify_on_finish)
    }

    pub fn set_all_notify(&mut self, val: bool) {
        for p in &mut self.panes {
            p.notify_on_finish = val;
        }
    }

    pub fn poll_all(
        &mut self,
        is_tab_active: bool,
        app_focused: bool,
        cfg: &crate::profile::NotifyConfig<'_>,
        ssh_auto_reconnect: bool,
    ) {
        let suppress = is_tab_active && app_focused;
        for p in &mut self.panes {
            p.poll_activity_and_notify(is_tab_active, suppress, cfg);
            p.tick_auto_reconnect(ssh_auto_reconnect);
        }
    }

// === START: [2026-11-30] In-place переподключение SSH с сохранением истории и индикатор статуса вкладки ===
    pub fn reconnect_pane(&mut self, idx: usize, ctx: Option<egui::Context>) {
        if let Some(old_s) = self.panes.get_mut(idx) {
            if old_s.is_ssh() {
                old_s.reconnect_ssh_in_place(false);
            } else if let Some(new_s) = old_s.reconnect_clone(ctx) {
                *old_s = new_s;
            }
        }
    }

    pub fn ssh_conn_badge(&self) -> Option<(Color32, Option<String>)> {
        let mut connecting = false;
        for p in &self.panes {
            if let Some(rdp) = p.rdp_ref() {
                match rdp.get_status() {
                    RdpStatus::Error(e) => {
                        return Some((Color32::from_rgb(248, 113, 113), Some(format!("RDP: {e}"))));
                    }
                    RdpStatus::Closed => {
                        return Some((
                            Color32::from_rgb(156, 163, 175),
                            Some("RDP: сессия закрыта".to_string()),
                        ));
                    }
                    RdpStatus::NeedPassword => {
                        return Some((
                            Color32::from_rgb(250, 204, 21),
                            Some("RDP: требуется пароль".to_string()),
                        ));
                    }
                    RdpStatus::Connecting | RdpStatus::NeedReconnect => {
                        connecting = true;
                    }
                    RdpStatus::Connected => {}
                }
                continue;
            }
            if !p.is_ssh() {
                continue;
            }
            match p.conn_state() {
                SessionConnState::Disconnected { reason, clean_exit } => {
                    let col = if clean_exit {
                        Color32::from_rgb(156, 163, 175)
                    } else {
                        Color32::from_rgb(248, 113, 113)
                    };
                    return Some((col, Some(reason)));
                }
                SessionConnState::Connecting => {
                    connecting = true;
                }
                _ => {}
            }
        }
        if connecting {
            Some((Color32::from_rgb(250, 204, 21), None))
        } else {
            None
        }
    }
// === END: [2026-11-30] In-place переподключение SSH с сохранением истории и индикатор статуса вкладки ===

    pub fn reconnect_all(&mut self, ctx: Option<egui::Context>) {
        for idx in 0..self.panes.len() {
            self.reconnect_pane(idx, ctx.clone());
        }
    }
}
// === END: [2026-11-27] Поддержка Split Panes (SplitNode, Tab) и рассылки команд (BroadcastMode) ===

impl SshApp {
    pub(super) fn render_top_bar(&mut self, ui: &mut egui::Ui, palette: &crate::terminal::ThemePalette) {
        let ctx = &ui.ctx().clone();
// === START: [2026-12-01] Безопасный верхний отступ панели под статус-баром Android (реальная высота) ===
        #[cfg(target_os = "android")]
        let top_bar_margin = {
            let inset_pt = if self.profile_store.android_hide_status_bar {
                0.0
            } else {
                let raw = (crate::android_top_inset_px() as f32 / ctx.pixels_per_point())
                    .clamp(0.0, 80.0);
                if raw >= 12.0 {
                    raw
                } else {
                    26.0
                }
            };
            let top_margin = (inset_pt.round() as i32 + 8).clamp(8, 100) as i8;
            egui::Margin {
                left: 10,
                right: 10,
                top: top_margin,
                bottom: 8,
            }
        };
        // === START: [2026-12-18] Автокомпенсация перекрытия заголовка окна на Windows (RDP / WGL) ===
        #[cfg(target_os = "windows")]
        let top_bar_margin = {
            let overlap_px = crate::windows_caption_overlap_px();
            let extra_pt = if overlap_px > 0 {
                (overlap_px as f32 / ctx.pixels_per_point()).ceil() as i32
            } else {
                0
            };
            egui::Margin {
                left: 8,
                right: 8,
                top: (5 + extra_pt).clamp(5, 72) as i8,
                bottom: 5,
            }
        };
        #[cfg(not(any(target_os = "android", target_os = "windows")))]
        let top_bar_margin = egui::Margin::symmetric(8, 5);
        // === END: [2026-12-18] Автокомпенсация перекрытия заголовка окна на Windows (RDP / WGL) ===
// === END: [2026-12-01] Безопасный верхний отступ панели под статус-баром Android (реальная высота) ===
        // === START: [2026-12-04] Сохранение нижней границы верхней панели для позиционирования модалок ===
        let top_resp = egui::Panel::top("top_unified_bar")
            .frame(
                egui::Frame::NONE
                    .fill(palette.ui_bar_bg)
                    .inner_margin(top_bar_margin)
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(32, 36, 46))),
            )
            .show(ui, |ui| {
// === START: [2026-12-18] Адаптивная верхняя панель для узких портретных экранов ===
                let compact_bar = ui.available_width() < 620.0;
                ui.horizontal(|ui| {
// === START: [2026-12-18] Кнопка сворачивания/разворачивания левой боковой панели профилей (векторная иконка) ===
                    let sidebar_open = self.profile_store.profiles_sidebar_open;
                    let sidebar_tip = format!(
                        "Панель профилей ({})",
                        self.profile_store
                            .hotkeys
                            .toggle_profiles_panel
                            .display_label_for(self.profile_store.hotkeys.primary_modifier)
                    );
                    let sidebar_clicked = if compact_bar {
                        super::ui_kit::toolbar_icon_button(
                            ui,
                            super::ui_kit::UiIcon::ProfilesSidebar,
                            Vec2::splat(26.0),
                            sidebar_open,
                            &sidebar_tip,
                        )
                        .clicked()
                    } else {
                        super::ui_kit::icon_label_button(
                            ui,
                            super::ui_kit::UiIcon::ProfilesSidebar,
                            if sidebar_open {
                                Color32::WHITE
                            } else {
                                Color32::from_rgb(96, 165, 250)
                            },
                            "Профили",
                            sidebar_open,
                            Color32::from_rgb(203, 213, 225),
                            Sense::click(),
                        )
                        .on_hover_text(&sidebar_tip)
                        .clicked()
                    };
                    if sidebar_clicked {
                        self.profile_store.profiles_sidebar_open = !sidebar_open;
                        let _ = self.profile_store.save();
                    }
                    ui.separator();
// === END: [2026-12-18] Кнопка сворачивания/разворачивания левой боковой панели профилей (векторная иконка) ===
                    let mut tab_to_close: Option<usize> = None;
                    let mut tab_to_reconnect: Option<usize> = None;
                    let mut swap_tabs: Option<(usize, usize)> = None;
                    let mut start_rename: Option<usize> = None;
                    let mut save_after_rename = false;
                    let mut tab_rects: Vec<(usize, Rect)> = Vec::new();
                    let num_tabs = self.tabs.len();

                    let mut render_tabs = |ui: &mut egui::Ui| {
                        for i in 0..num_tabs {
                        let is_active = i == self.active_tab_index;

                        if self.renaming_tab_index == Some(i) {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.renaming_tab_buf)
                                    .desired_width(120.0),
                            );
                            if self.renaming_just_started {
                                resp.request_focus();
                                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                                    let len = self.renaming_tab_buf.chars().count();
                                    state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(0),
                                            egui::text::CCursor::new(len),
                                        ),
                                    ));
                                    state.store(ui.ctx(), resp.id);
                                }
                                self.renaming_just_started = false;
                            }
                            let enter = ui.input(|inp| inp.key_pressed(egui::Key::Enter));
                            let esc = ui.input(super::hotkeys::escape_pressed);
                            if enter || resp.lost_focus() {
                                let new_name = self.renaming_tab_buf.trim().to_string();
                                if !new_name.is_empty() {
                                    self.tabs[i].title = new_name;
                                    save_after_rename = true;
                                }
                                self.renaming_tab_index = None;
                                self.suppress_terminal_input_frames = 2;
                            } else if esc {
                                self.renaming_tab_index = None;
                                self.suppress_terminal_input_frames = 2;
                            }
                        } else {
// === START: [2026-11-27] Полоса прогресса сверху, подчёркивание активности снизу и настройка 🔔 в контекстном меню вкладки ===
                            let notify_icon = if self.tabs[i].any_notify() { "🔔 " } else { "" };
                            let pane_badge = if self.tabs[i].panes.len() > 1 {
                                format!(" [{}]", self.tabs[i].panes.len())
                            } else {
                                String::new()
                            };
                            let label_text = format!("{}  {}{}{}", i + 1, notify_icon, self.tabs[i].title, pane_badge);
                            let unread = self.tabs[i].has_unread();
                            let text_col = if is_active {
                                Color32::WHITE
                            } else if unread {
                                Color32::from_rgb(226, 232, 240)
                            } else {
                                Color32::from_rgb(155, 165, 180)
                            };
// === START: [2026-11-30] Цветная точка статуса SSH (обрыв / подключение) на заголовке вкладки ===
                            let conn_badge = self.tabs[i].ssh_conn_badge();
                            let tab_resp = if let Some((dot_col, _)) = &conn_badge {
                                let mut job = egui::text::LayoutJob::default();
                                let body_font = ui
                                    .style()
                                    .text_styles
                                    .get(&egui::TextStyle::Button)
                                    .cloned()
                                    .unwrap_or_else(|| FontId::proportional(14.0));
                                job.append(
                                    "● ",
                                    0.0,
                                    egui::TextFormat {
                                        font_id: body_font.clone(),
                                        color: *dot_col,
                                        ..Default::default()
                                    },
                                );
                                job.append(
                                    &label_text,
                                    0.0,
                                    egui::TextFormat {
                                        font_id: body_font,
                                        color: text_col,
                                        ..Default::default()
                                    },
                                );
// === START: [2026-12-01] На Android чистый Sense::click() для надёжного тапа по вкладкам ===
                                let btn = ui.add(egui::Button::selectable(is_active, job));
                                #[cfg(not(target_os = "android"))]
                                let btn = btn.interact(Sense::click_and_drag());
                                btn
                            } else {
                                let rich = if is_active {
                                    RichText::new(label_text).color(text_col).strong()
                                } else {
                                    RichText::new(label_text).color(text_col)
                                };
                                let btn = ui.add(egui::Button::selectable(is_active, rich));
                                #[cfg(not(target_os = "android"))]
                                let btn = btn.interact(Sense::click_and_drag());
                                btn
                            };
// === END: [2026-12-01] На Android чистый Sense::click() для надёжного тапа по вкладкам ===
                            let tab_resp = if let Some((_, Some(reason))) = conn_badge {
                                let tip = if reason.starts_with("RDP:") {
                                    reason
                                } else {
                                    format!("SSH отключён: {reason}")
                                };
                                tab_resp.on_hover_text(tip)
                            } else {
                                tab_resp
                            };
// === END: [2026-11-30] Цветная точка статуса SSH (обрыв / подключение) на заголовке вкладки ===
                            let t_rect = tab_resp.rect;
                            tab_rects.push((i, t_rect));

                            // Полоса прогресса сверху над заголовком вкладки (как в Tabby)
                            if let Some(pct) = self.tabs[i].max_progress() {
                                let p_rect = Rect::from_min_max(
                                    t_rect.min,
                                    Pos2::new(t_rect.min.x + t_rect.width() * pct.clamp(0.05, 1.0), t_rect.min.y + 2.5),
                                );
                                ui.painter().rect_filled(p_rect, 0.0, Color32::from_rgb(56, 189, 248));
                            }

                            // Подчёркивание снизу для новой активности в неактивной вкладке
                            if unread && !is_active {
                                let u_rect = Rect::from_min_max(
                                    Pos2::new(t_rect.min.x, t_rect.max.y - 2.0),
                                    t_rect.max,
                                );
                                ui.painter().rect_filled(u_rect, 0.0, Color32::from_rgb(59, 130, 246));
                            }

                            if tab_resp.clicked() {
                                self.active_tab_index = i;
                                self.clear_selection();
                            }
                            if tab_resp.double_clicked() {
                                start_rename = Some(i);
                            }
                            if tab_resp.drag_started() {
                                self.dragging_tab_index = Some(i);
                                self.active_tab_index = i;
                            }

                            tab_resp.context_menu(|ui| {
                                if ui.button("✏ Переименовать").clicked() {
                                    start_rename = Some(i);
                                    ui.close();
                                }
                                if ui.button("🔄 Переподключить вкладку").clicked() {
                                    tab_to_reconnect = Some(i);
                                    ui.close();
                                }
                                let mut notify_val = self.tabs[i].any_notify();
                                if ui
                                    .checkbox(&mut notify_val, "🔔 Уведомить о завершении команды")
                                    .changed()
                                {
                                    self.tabs[i].set_all_notify(notify_val);
                                }
                                ui.separator();
                                if i > 0 && ui.button("◀ Сдвинуть влево (Cmd+Shift+←)").clicked() {
                                    swap_tabs = Some((i, i - 1));
                                    ui.close();
                                }
                                if i + 1 < num_tabs && ui.button("▶ Сдвинуть вправо (Cmd+Shift+→)").clicked() {
                                    swap_tabs = Some((i, i + 1));
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("❌ Закрыть вкладку").clicked() {
                                    tab_to_close = Some(i);
                                    ui.close();
                                }
                            });
// === END: [2026-11-27] Полоса прогресса сверху, подчёркивание активности снизу и настройка 🔔 в контекстном меню вкладки ===

                            if is_active && ui.small_button("×").clicked() {
                                tab_to_close = Some(i);
                            }
                        }
                    }
                    };

                    if compact_bar {
                        let tabs_max_w = (ui.available_width() - 185.0).max(110.0);
                        egui::ScrollArea::horizontal()
                            .id_salt("top_tabs_scroll")
                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                            .max_width(tabs_max_w)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    render_tabs(ui);
                                });
                            });
                    } else {
                        render_tabs(ui);
                    }
// === END: [2026-12-18] Адаптивная верхняя панель для узких портретных экранов ===

                    // Плавная перестановка по координате курсора относительно центров соседних вкладок
                    if let Some(drag_idx) = self.dragging_tab_index {
                        let primary_down = ctx.input(|inp| inp.pointer.primary_down());
                        if primary_down {
                            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                            if let Some(pos) = ctx.input(|inp| inp.pointer.hover_pos()) {
                                if drag_idx > 0 {
                                    if let Some((_, left_r)) = tab_rects.iter().find(|(idx, _)| *idx == drag_idx - 1) {
                                        if pos.x < left_r.center().x {
                                            swap_tabs = Some((drag_idx, drag_idx - 1));
                                            self.dragging_tab_index = Some(drag_idx - 1);
                                        }
                                    }
                                }
                                if swap_tabs.is_none() && drag_idx + 1 < num_tabs {
                                    if let Some((_, right_r)) = tab_rects.iter().find(|(idx, _)| *idx == drag_idx + 1) {
                                        if pos.x > right_r.center().x {
                                            swap_tabs = Some((drag_idx, drag_idx + 1));
                                            self.dragging_tab_index = Some(drag_idx + 1);
                                        }
                                    }
                                }
                            }
                        } else {
                            self.dragging_tab_index = None;
                            self.save_tabs_state();
                        }
                    }
// === END: [2026-11-27] Плавное перетаскивание вкладок мышью по центрам прямоугольников ===

                    if let Some(i) = start_rename {
                        self.renaming_tab_index = Some(i);
                        self.renaming_tab_buf = self.tabs[i].title.clone();
                        self.renaming_just_started = true;
                    }
                    if let Some((a, b)) = swap_tabs {
                        self.tabs.swap(a, b);
                        if self.active_tab_index == a {
                            self.active_tab_index = b;
                        } else if self.active_tab_index == b {
                            self.active_tab_index = a;
                        }
                        self.save_tabs_state();
                    }
                    if save_after_rename {
                        self.save_tabs_state();
                    }

                    if let Some(idx) = tab_to_reconnect {
                        let ctx_opt = Some(ctx.clone());
                        if let Some(t) = self.tabs.get_mut(idx) {
                            t.reconnect_all(ctx_opt);
                        }
                    }
                    if let Some(idx) = tab_to_close {
                        self.active_tab_index = idx;
                        self.close_current_tab();
                    }

                    // --- ПРАВАЯ ЧАСТЬ: Все управляющие кнопки в одну строку справа ---
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
// === START: [2026-12-18] Компактная правая панель кнопок для узких портретных экранов ===
                        if compact_bar {
                            if ui.button("⚙").on_hover_text("Настройки").clicked() {
                                self.show_settings_modal = true;
                            }
                            #[cfg(target_os = "android")]
                            if ui
                                .button("⌨")
                                .on_hover_text("Показать/скрыть экранную клавиатуру")
                                .clicked()
                            {
                                crate::android_toggle_soft_keyboard();
                            }
                            ui.menu_button("...", |ui| {
                                #[cfg(target_os = "android")]
                                {
                                    let lang_lbl = if self.android_ru_layout {
                                        "Язык ввода: RU"
                                    } else {
                                        "Язык ввода: EN"
                                    };
                                    if ui.button(lang_lbl).clicked() {
                                        self.android_ru_layout = !self.android_ru_layout;
                                        ui.close();
                                    }
                                    ui.separator();
                                }
                                let is_ssh_active = self
                                    .tabs
                                    .get_mut(self.active_tab_index)
                                    .and_then(|t| t.active_session_mut())
                                    .map(|s| s.is_ssh())
                                    .unwrap_or(false);
                                if is_ssh_active && ui.button("📁 Файлы (SFTP)").clicked() {
                                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                                        if let Some(sess) = tab.active_session_mut() {
                                            sess.sftp_open = !sess.sftp_open;
                                            if sess.sftp_open {
                                                sess.tunnels_open = false;
                                                self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
                                                self.sftp_last_sig = (String::new(), 0);
                                                sess.open_sftp_at_terminal_cwd();
                                            }
                                        }
                                    }
                                    ui.close();
                                }
                                if is_ssh_active && ui.button("⇄ Туннели (SSH)").clicked() {
                                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                                        if let Some(sess) = tab.active_session_mut() {
                                            sess.tunnels_open = !sess.tunnels_open;
                                            if sess.tunnels_open {
                                                sess.sftp_open = false;
                                            }
                                        }
                                    }
                                    ui.close();
                                }
                                if ui.button("▸ Разделить по горизонтали").clicked() {
                                    self.pending_split = Some(true);
                                    self.open_quick_connect();
                                    ui.close();
                                }
                                if ui.button("⊟ Разделить по вертикали").clicked() {
                                    self.pending_split = Some(false);
                                    self.open_quick_connect();
                                    ui.close();
                                }
                                if ui.button("🔄 Переподключить").clicked() {
                                    if let Some(t) = self.tabs.get_mut(self.active_tab_index) {
                                        t.reconnect_all(Some(ctx.clone()));
                                    }
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("❓ Горячие клавиши").clicked() {
                                    self.show_settings_modal = true;
                                    self.settings_tab = super::SettingsTab::Hotkeys;
                                    ui.close();
                                }
                            });
                            if ui
                                .button(
                                    RichText::new("🔌").color(Color32::from_rgb(130, 225, 165)),
                                )
                                .on_hover_text("Быстрое подключение")
                                .clicked()
                            {
                                self.pending_split = None;
                                self.open_quick_connect();
                            }
                            if ui
                                .button("➕")
                                .on_hover_text("Новая локальная вкладка")
                                .clicked()
                            {
                                self.open_local_tab();
                            }
                            return;
                        }
// === END: [2026-12-18] Компактная правая панель кнопок для узких портретных экранов ===
                        if ui.button("⚙").on_hover_text("Настройки и профили").clicked() {
                            self.show_settings_modal = true;
                        }
                        #[cfg(target_os = "android")]
                        {
                            if ui
                                .button("⌨")
                                .on_hover_text("Показать/скрыть экранную клавиатуру")
                                .clicked()
                            {
                                crate::android_toggle_soft_keyboard();
                            }
                            let lang_lbl = if self.android_ru_layout { "RU" } else { "EN" };
                            if ui
                                .button(lang_lbl)
                                .on_hover_text("Язык ввода (переключение: ⌘ Command + Пробел)")
                                .clicked()
                            {
                                self.android_ru_layout = !self.android_ru_layout;
                            }
                        }

                        // === START: [2026-12-04] Настройка размера шрифта убрана с верхней панели (остаётся в Настройках) ===
                        // === END: [2026-12-04] Настройка размера шрифта убрана с верхней панели (остаётся в Настройках) ===

                        ui.separator();

                        // Кнопки SFTP Файлы и SSH-туннели для текущей активной панели
                        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                            if let Some(sess) = tab.active_session_mut() {
                                if sess.is_ssh() {
                                    let active_tun = sess.active_tunnels_count();
                                    let tun_lbl = if active_tun > 0 {
                                        format!("⇄ Туннели ({active_tun})")
                                    } else {
                                        "⇄ Туннели".to_string()
                                    };
                                    let tun_btn = if sess.tunnels_open || active_tun > 0 {
                                        RichText::new(tun_lbl)
                                            .color(Color32::from_rgb(74, 222, 128))
                                            .strong()
                                    } else {
                                        RichText::new(tun_lbl)
                                            .color(Color32::from_rgb(226, 232, 240))
                                    };
                                    if ui.button(tun_btn).clicked() {
                                        sess.tunnels_open = !sess.tunnels_open;
                                        if sess.tunnels_open
                                            && ui.ctx().content_rect().width() < 900.0
                                        {
                                            sess.sftp_open = false;
                                        }
                                    }

                                    let btn = if sess.sftp_open {
                                        RichText::new("📁 Файлы").color(Color32::from_rgb(96, 165, 250)).strong()
                                    } else {
                                        RichText::new("📁 Файлы").color(Color32::from_rgb(226, 232, 240))
                                    };
                                    if ui.button(btn).clicked() {
                                        sess.sftp_open = !sess.sftp_open;
                                        if sess.sftp_open {
                                            if ui.ctx().content_rect().width() < 900.0 {
                                                sess.tunnels_open = false;
                                            }
                                            self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
                                            self.sftp_last_sig = (String::new(), 0);
                                            sess.open_sftp_at_terminal_cwd();
                                        }
                                    }
                                }
                            }
                        }

// === START: [2026-11-27] Кнопки Broadcast и Split в верхней панели ===
                        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                            if tab.panes.len() > 1 {
                                let b_text = match tab.broadcast_mode {
                                    BroadcastMode::Off => RichText::new("📡 Выкл")
                                        .color(Color32::from_rgb(155, 165, 180)),
                                    BroadcastMode::All => RichText::new(format!("📡 Все ({})", tab.panes.len()))
                                        .color(Color32::from_rgb(251, 146, 60))
                                        .strong(),
                                    BroadcastMode::Selected => {
                                        let cnt = tab.target_pane_indices().len();
                                        RichText::new(format!("📡 Выбр ({}/{})", cnt, tab.panes.len()))
                                            .color(Color32::from_rgb(250, 204, 21))
                                            .strong()
                                    }
                                };
                                ui.menu_button(b_text, |ui| {
                                    if ui
                                        .selectable_label(tab.broadcast_mode == BroadcastMode::Off, "Выкл (только активная)")
                                        .clicked()
                                    {
                                        tab.broadcast_mode = BroadcastMode::Off;
                                        ui.close();
                                    }
                                    if ui
                                        .selectable_label(tab.broadcast_mode == BroadcastMode::All, "📡 Во все панели вкладки")
                                        .clicked()
                                    {
                                        tab.broadcast_mode = BroadcastMode::All;
                                        tab.broadcast_targets = (0..tab.panes.len()).collect();
                                        ui.close();
                                    }
                                    if ui
                                        .selectable_label(tab.broadcast_mode == BroadcastMode::Selected, "📡 В выбранные панели:")
                                        .clicked()
                                    {
                                        tab.broadcast_mode = BroadcastMode::Selected;
                                    }
                                    ui.separator();
                                    for idx in 0..tab.panes.len() {
                                        let mut checked = tab.broadcast_mode == BroadcastMode::All
                                            || (tab.broadcast_mode == BroadcastMode::Selected
                                                && tab.broadcast_targets.contains(&idx));
                                        let label = format!("[{}] {}", idx + 1, tab.panes[idx].title);
                                        if ui.checkbox(&mut checked, label).changed() {
                                            if tab.broadcast_mode == BroadcastMode::All {
                                                tab.broadcast_targets = (0..tab.panes.len()).collect();
                                            }
                                            tab.broadcast_mode = BroadcastMode::Selected;
                                            if checked {
                                                tab.broadcast_targets.insert(idx);
                                            } else {
                                                tab.broadcast_targets.remove(&idx);
                                            }
                                        }
                                    }
                                });
                            }
                        }

                        if !self.tabs.is_empty() {
                            if ui
                                .button("🔄")
                                .on_hover_text("Переподключить все панели вкладки")
                                .clicked()
                            {
                                let ctx_opt = Some(ctx.clone());
                                if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                                    tab.reconnect_all(ctx_opt);
                                }
                            }
// === START: [2026-12-13] Векторные иконки сплита на кнопках верхней панели для всех платформ ===
                            let primary_mod = self.profile_store.hotkeys.primary_modifier;
                            let split_down_tip = format!(
                                "Разделить вниз ({})",
                                self.profile_store
                                    .hotkeys
                                    .split_down
                                    .display_label_for(primary_mod)
                            );
                            let split_right_tip = format!(
                                "Разделить вправо ({})",
                                self.profile_store
                                    .hotkeys
                                    .split_right
                                    .display_label_for(primary_mod)
                            );
                            if super::ui_kit::toolbar_icon_button(
                                ui,
                                super::ui_kit::UiIcon::SplitDown,
                                Vec2::new(24.0, ui.spacing().interact_size.y.max(20.0)),
                                false,
                                &split_down_tip,
                            )
                            .clicked()
                            {
                                self.pending_split = Some(false);
                                self.open_quick_connect();
                            }
                            if super::ui_kit::toolbar_icon_button(
                                ui,
                                super::ui_kit::UiIcon::SplitRight,
                                Vec2::new(24.0, ui.spacing().interact_size.y.max(20.0)),
                                false,
                                &split_right_tip,
                            )
                            .clicked()
                            {
                                self.pending_split = Some(true);
                                self.open_quick_connect();
                            }
// === END: [2026-12-13] Векторные иконки сплита на кнопках верхней панели для всех платформ ===
                        }
// === END: [2026-11-27] Кнопки Broadcast и Split в верхней панели ===

                        let qc_tip = format!(
                            "Быстрое подключение ({})",
                            self.profile_store
                                .hotkeys
                                .quick_connect
                                .display_label_for(self.profile_store.hotkeys.primary_modifier)
                        );
                        if ui
                            .button(
                                RichText::new("🔌 Подключиться")
                                    .color(Color32::from_rgb(74, 222, 128)),
                            )
                            .on_hover_text(qc_tip)
                            .clicked()
                        {
                            self.pending_split = None;
                            self.open_quick_connect();
                        }

// === START: [2026-12-13] Индикатор прав администратора и ПКМ-выбор оболочки Windows на кнопке + Вкладка ===
                        if crate::session::is_windows_admin() {
                            ui.label(
                                RichText::new("🛡 Admin")
                                    .small()
                                    .color(Color32::from_rgb(250, 204, 21)),
                            )
                            .on_hover_text("Remote Shell запущен с правами администратора");
                        }

                        let add_tab_resp = ui
                            .button("➕ Вкладка")
                            .on_hover_text(if cfg!(target_os = "windows") {
                                "Новая локальная консоль (Ctrl+T, ПКМ — выбор PowerShell / cmd / Admin)"
                            } else {
                                "Новая локальная консоль (Cmd+T)"
                            });
                        if add_tab_resp.clicked() {
                            self.open_local_tab();
                        }
                        #[cfg(target_os = "windows")]
                        add_tab_resp.context_menu(|ui| {
                            for &sh in crate::profile::WindowsLocalShell::all() {
                                if ui.button(format!("▸ {}", sh.label())).clicked() {
                                    self.open_local_tab_with_shell(sh);
                                    ui.close();
                                }
                            }
                            ui.separator();
                            let def_sh = self.profile_store.windows_local_shell;
                            if ui
                                .button(format!("🛡 {} от администратора (внешнее окно)", def_sh.short_title()))
                                .clicked()
                            {
                                let _ = crate::session::launch_external_admin_shell(def_sh);
                                ui.close();
                            }
                            if !crate::session::is_windows_admin()
                                && ui
                                    .button("🛡 Перезапустить Remote Shell от администратора")
                                    .clicked()
                            {
                                if crate::session::relaunch_as_admin().is_ok() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                ui.close();
                            }
                        });
// === END: [2026-12-13] Индикатор прав администратора и ПКМ-выбор оболочки Windows на кнопке + Вкладка ===
                    });
                });
            });
        self.top_bar_bottom_y = top_resp.response.rect.max.y;
        // === END: [2026-12-04] Сохранение нижней границы верхней панели для позиционирования модалок ===
    }

// === START: [2026-12-04] Нижняя панель быстрых клавиш (Extra Keys Bar) для Android ===
    #[cfg(target_os = "android")]
    pub(super) fn push_virtual_key(&mut self, key: egui::Key, ctx: &egui::Context) {
        let mods = egui::Modifiers {
            ctrl: self.vmod_ctrl,
            alt: self.vmod_alt,
            mac_cmd: self.vmod_cmd,
            command: self.vmod_cmd,
            shift: self.vmod_shift,
        };
        self.pending_virtual_events.push(egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: mods,
        });
        self.pending_virtual_events.push(egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: false,
            repeat: false,
            modifiers: mods,
        });
        self.vmod_ctrl = false;
        self.vmod_alt = false;
        self.vmod_cmd = false;
        self.vmod_shift = false;
        ctx.request_repaint();
    }

    #[cfg(target_os = "android")]
    pub(super) fn push_virtual_text(&mut self, s: &str, ctx: &egui::Context) {
        self.pending_virtual_events
            .push(egui::Event::Text(s.to_string()));
        ctx.request_repaint();
    }

    #[cfg(target_os = "android")]
    pub(super) fn render_android_extra_keys_bar(
        &mut self,
        ui: &mut egui::Ui,
        palette: &crate::terminal::ThemePalette,
    ) {
        let ctx = ui.ctx().clone();
        let ime_px = crate::android_ime_bottom_inset_px();
        let show_extra = crate::android_show_extra_keys()
            || self.profile_store.android_always_show_extra_keys
            || self.android_extra_keys_expanded;
        let ime_pt = (ime_px as f32 / ctx.pixels_per_point()).clamp(0.0, 600.0);
        if !show_extra {
            self.vmod_ctrl = false;
            self.vmod_alt = false;
            self.vmod_cmd = false;
            self.vmod_shift = false;
            self.android_extra_fn_row = false;
            if ime_pt > 1.0 {
                egui::Panel::bottom("android_ime_bottom_spacer")
                    .frame(egui::Frame::NONE.fill(palette.bg))
                    .show(ui, |ui| {
                        ui.add_space(ime_pt);
                    });
            }
            return;
        }

// === START: [2026-12-18] Делегирование рендера Extra Keys в модуль extra_keys ===
        egui::Panel::bottom("android_extra_keys_bar")
            .frame(
                egui::Frame::NONE
                    .fill(palette.ui_bar_bg)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(36, 42, 54))),
            )
            .show(ui, |ui| {
                super::extra_keys::render_android_extra_keys_bar(self, &ctx, ui);
                if ime_pt > 1.0 {
                    ui.add_space(ime_pt);
                }
            });
    }
// === END: [2026-12-18] Делегирование рендера Extra Keys в модуль extra_keys ===
// === END: [2026-12-04] Нижняя панель быстрых клавиш (Extra Keys Bar) для Android ===
}

// === START: [2026-12-13] Векторная кнопка разделения окна (вправо/вниз) без зависимости от шрифтовых глифов ===
#[allow(dead_code)]
fn split_icon_button(ui: &mut egui::Ui, split_right: bool, tip: &str) -> bool {
    let desired_size = Vec2::new(24.0, ui.spacing().interact_size.y.max(20.0));
    let (rect, resp) = ui.allocate_exact_size(desired_size, Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&resp);
        ui.painter().rect(
            rect,
            visuals.corner_radius,
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
        let stroke = Stroke::new(1.25_f32, visuals.fg_stroke.color);
        ui.painter()
            .rect_stroke(icon_rect, 1.5, stroke, egui::StrokeKind::Inside);
        if split_right {
            let mx = icon_rect.center().x;
            ui.painter().line_segment(
                [Pos2::new(mx, icon_rect.min.y + 1.0), Pos2::new(mx, icon_rect.max.y - 1.0)],
                stroke,
            );
        } else {
            let my = icon_rect.center().y;
            ui.painter().line_segment(
                [Pos2::new(icon_rect.min.x + 1.0, my), Pos2::new(icon_rect.max.x - 1.0, my)],
                stroke,
            );
        }
    }
    resp.on_hover_text(tip).clicked()
}
// === END: [2026-12-13] Векторная кнопка разделения окна (вправо/вниз) без зависимости от шрифтовых глифов ===

// === START: [2026-11-30] Unit-тесты SplitNode (split_leaf и remove_leaf с переиндексацией) ===
#[cfg(test)]
mod tests {
    use super::SplitNode;

    #[test]
    fn split_and_remove_leaf_reindexes_tree() {
        let mut root = SplitNode::Leaf(0);
        assert!(root.split_leaf(0, 1, true));
        assert!(root.split_leaf(1, 2, false));

        // Удаляем средний лист (1) -> лист 2 должен переиндексироваться в 1, а правое поддерево свернуться
        let after = root.remove_leaf(1).expect("tree should remain");
        match after {
            SplitNode::Split {
                horizontal: true,
                first,
                second,
                ..
            } => {
                assert!(matches!(*first, SplitNode::Leaf(0)));
                assert!(matches!(*second, SplitNode::Leaf(1)));
            }
            _ => panic!("expected horizontal split with reindexed leaves"),
        }
    }

    #[test]
    fn remove_last_leaf_returns_none() {
        let root = SplitNode::Leaf(0);
        assert!(root.remove_leaf(0).is_none());
    }

// === START: [2026-12-18] Тест пропорциональной сетки SplitNode::balanced_grid ===
    fn collect_leaves(node: &SplitNode, out: &mut Vec<usize>) {
        match node {
            SplitNode::Leaf(idx) => out.push(*idx),
            SplitNode::Split { first, second, .. } => {
                collect_leaves(first, out);
                collect_leaves(second, out);
            }
        }
    }

    #[test]
    fn balanced_grid_creates_equal_leaves_and_proportions() {
        for count in [1usize, 2, 3, 4, 6, 9] {
            let tree = SplitNode::balanced_grid(count);
            let mut leaves = Vec::new();
            collect_leaves(&tree, &mut leaves);
            leaves.sort_unstable();
            let expected: Vec<usize> = (0..count).collect();
            assert_eq!(leaves, expected);
        }
        if let SplitNode::Split { horizontal, ratio, .. } = SplitNode::balanced_grid(4) {
            assert!(!horizontal);
            assert!((ratio - 0.5).abs() < 0.01);
        } else {
            panic!("expected 2x2 split for 4 panes");
        }
    }
// === END: [2026-12-18] Тест пропорциональной сетки SplitNode::balanced_grid ===
}
// === END: [2026-11-30] Unit-тесты SplitNode (split_leaf и remove_leaf с переиндексацией) ===
// === END: [2026-11-30] Модуль вкладок и Split-дерева (выделен из app.rs) ===
