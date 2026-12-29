// === START: [2026-11-30] Модуль рендера SplitNode и терминальных панелей (выделен из app.rs) ===
use super::hotkeys::key_to_ctrl_byte;
use super::rdp_pane::render_rdp_pane;
use super::tabs::{BroadcastMode, SplitNode};
// === START: [2026-11-30] Импорт TimestampMode, HotkeySettings и format_line_timestamp ===
use crate::profile::{
    AutocompleteMode, HighlightSettings, HotkeySettings, Profile, RdpQuality, TimestampMode,
};
use crate::session::{Session, SessionConnState};
use crate::terminal::{format_line_timestamp, vt_color_to_egui, ThemePalette};
// === END: [2026-11-30] Импорт TimestampMode, HotkeySettings и format_line_timestamp ===

// === START: [2026-12-08] Состояние UI автодополнения команд ===
#[derive(Default)]
pub(super) struct AutocompleteUiState {
    pub last_input_pane: Option<(usize, usize)>,
    pub last_input_at: Option<std::time::Instant>,
    pub dismissed_query: Option<String>,
    pub force_open: bool,
    pub selected_idx: Option<usize>,
// === START: [2026-12-13] Режим листания истории shell без всплытия автодополнения ===
    pub history_browsing: bool,
// === END: [2026-12-13] Режим листания истории shell без всплытия автодополнения ===
}
// === END: [2026-12-08] Состояние UI автодополнения команд ===
use eframe::egui::{self, Color32, FontId, Id, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::HashSet;

pub(super) struct PaneRenderCtx<'a> {
    pub ctx: &'a egui::Context,
    pub font_size: f32,
    pub palette: &'a ThemePalette,
    pub modal_open: bool,
    pub wants_kb_elsewhere: bool,
    pub suppress_input: bool,
// === START: [2026-12-18] Запрос открытия экранной клавиатуры при тапе по терминалу ===
    pub request_soft_kb: &'a mut bool,
// === END: [2026-12-18] Запрос открытия экранной клавиатуры при тапе по терминалу ===
    pub highlight_settings: &'a HighlightSettings,
// === START: [2026-11-30] Поле timestamp_mode в PaneRenderCtx ===
    pub timestamp_mode: TimestampMode,
// === END: [2026-11-30] Поле timestamp_mode в PaneRenderCtx ===
// === START: [2026-12-08] Поля автодополнения команд в PaneRenderCtx ===
    pub autocomplete_mode: AutocompleteMode,
    pub notify_prompt_exclude: &'a str,
    pub autocomplete_ui: &'a mut AutocompleteUiState,
    pub tab_idx: usize,
// === END: [2026-12-08] Поля автодополнения команд в PaneRenderCtx ===
    pub term_id: Id,
    pub active_pane: usize,
    pub total_panes: usize,
    pub broadcast_mode: BroadcastMode,
    pub broadcast_targets: &'a HashSet<usize>,
    pub rdp_fs_hotkey_label: &'a str,
// === START: [2026-11-30] Передача настроенных хоткеев и числа вкладок в RDP-панель ===
    pub hotkeys: &'a HotkeySettings,
    pub total_tabs: usize,
// === END: [2026-11-30] Передача настроенных хоткеев и числа вкладок в RDP-панель ===
// === START: [2026-12-04] Абсолютные координаты выделения в PaneRenderCtx ===
    pub sel_start: &'a mut Option<(i64, usize)>,
    pub sel_end: &'a mut Option<(i64, usize)>,
// === END: [2026-12-04] Абсолютные координаты выделения в PaneRenderCtx ===
    pub is_selecting: &'a mut bool,
    pub focus_pane: &'a mut Option<usize>,
    pub close_pane_idx: &'a mut Option<usize>,
    pub reconnect_pane_idx: &'a mut Option<usize>,
// === START: [2026-11-30] Поля отмены авто-реконнекта и нажатых клавиш RDP в PaneRenderCtx ===
    pub cancel_auto_reconnect_idx: &'a mut Option<usize>,
    pub toggle_bcast_idx: &'a mut Option<usize>,
    pub toggle_notify_idx: &'a mut Option<usize>,
    pub split_local_req: &'a mut Option<bool>,
    pub split_ssh_req: &'a mut Option<bool>,
    pub dup_ssh_req: &'a mut Option<(Profile, bool)>,
    pub save_rdp_stretch_req: &'a mut Option<(String, bool)>,
    pub save_rdp_quality_req: &'a mut Option<(String, RdpQuality)>,
// === START: [2026-12-15] Поля rdp_sharp_text, rdp_logical_scale и rdp_last_caps_lock в PaneRenderCtx ===
    pub save_rdp_sharp_req: &'a mut Option<(String, bool)>,
    pub save_rdp_logical_scale_req: &'a mut Option<(String, bool)>,
    pub rdp_last_caps_lock: &'a mut Option<bool>,
// === END: [2026-12-15] Поля rdp_sharp_text, rdp_logical_scale и rdp_last_caps_lock в PaneRenderCtx ===
    pub pending_input: &'a mut Vec<u8>,
    pub pending_paste: &'a mut Option<String>,
    pub rdp_fullscreen: &'a mut bool,
    pub rdp_prev_mods: &'a mut egui::Modifiers,
    pub rdp_pressed_keys: &'a mut HashSet<Key>,
// === END: [2026-11-30] Поля отмены авто-реконнекта и нажатых клавиш RDP в PaneRenderCtx ===
// === START: [2026-12-04] Поля аккумулятора и скорости тач-скролла в PaneRenderCtx ===
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub touch_scroll_accum_y: &'a mut f32,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub touch_scroll_vel_y: &'a mut f32,
// === END: [2026-12-04] Поля аккумулятора и скорости тач-скролла в PaneRenderCtx ===
// === START: [2026-12-14] Флаг отметки синхронизации при удалении команды автодополнения ===
    pub sync_dirty_req: &'a mut bool,
// === END: [2026-12-14] Флаг отметки синхронизации при удалении команды автодополнения ===
}

// === START: [2026-12-04] Адаптивное ускорение и пошаговый аккумулятор тач-скролла ===
fn touch_scroll_gain(speed_pt_per_sec: f32) -> f32 {
    let s = speed_pt_per_sec.abs();
    if s <= 350.0 {
        1.0
    } else {
        let extra = ((s - 350.0) / 700.0).clamp(0.0, 2.2);
        1.0 + extra
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn apply_scrollback_accum(accum: &mut f32, line_h: f32, session: &mut Session) -> bool {
    let lines = (*accum / line_h).trunc() as i32;
    if lines == 0 {
        return false;
    }
    *accum -= (lines as f32) * line_h;
    if let Ok(mut parser) = session.terminal.parser.lock() {
        if !parser.screen().alternate_screen() {
            let cur_sb = parser.screen().scrollback();
            let new_sb = if lines > 0 {
                cur_sb.saturating_add(lines as usize)
            } else {
                cur_sb.saturating_sub((-lines) as usize)
            };
            parser.screen_mut().set_scrollback(new_sb);
            return parser.screen().scrollback() == cur_sb;
        }
    }
    false
}
// === END: [2026-12-04] Адаптивное ускорение и пошаговый аккумулятор тач-скролла ===

pub(super) fn render_split_node(
    ui: &mut egui::Ui,
    node: &mut SplitNode,
    panes: &mut [Session],
    rect: Rect,
    id_prefix: &str,
    rcx: &mut PaneRenderCtx<'_>,
) {
    match node {
        SplitNode::Leaf(idx) => {
            let pane_idx = *idx;
            if pane_idx < panes.len() {
                render_single_pane(ui, &mut panes[pane_idx], pane_idx, rect, rcx);
            }
        }
        SplitNode::Split {
            horizontal,
            ratio,
            first,
            second,
        } => {
            let splitter_thickness = 4.0f32;
            let (first_rect, splitter_rect, second_rect) = if *horizontal {
                let avail_w = (rect.width() - splitter_thickness).max(0.0);
                let min_w = 80.0_f32.min(avail_w * 0.5);
                let w1 = (avail_w * *ratio).floor().clamp(min_w, (avail_w - min_w).max(min_w));
                let r1 = Rect::from_min_max(rect.min, Pos2::new(rect.min.x + w1, rect.max.y));
                let sr = Rect::from_min_max(
                    Pos2::new(rect.min.x + w1, rect.min.y),
                    Pos2::new(rect.min.x + w1 + splitter_thickness, rect.max.y),
                );
                let r2 = Rect::from_min_max(Pos2::new(sr.max.x, rect.min.y), rect.max);
                (r1, sr, r2)
            } else {
                let avail_h = (rect.height() - splitter_thickness).max(0.0);
                let min_h = 60.0_f32.min(avail_h * 0.5);
                let h1 = (avail_h * *ratio).floor().clamp(min_h, (avail_h - min_h).max(min_h));
                let r1 = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + h1));
                let sr = Rect::from_min_max(
                    Pos2::new(rect.min.x, rect.min.y + h1),
                    Pos2::new(rect.max.x, rect.min.y + h1 + splitter_thickness),
                );
                let r2 = Rect::from_min_max(Pos2::new(rect.min.x, sr.max.y), rect.max);
                (r1, sr, r2)
            };

            let split_id = Id::unique(format!("{}_split", id_prefix));
            let resp = ui.interact(splitter_rect, split_id, Sense::drag());
            if resp.hovered() || resp.dragged() {
                rcx.ctx.set_cursor_icon(if *horizontal {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
            }
            if resp.dragged() {
                let delta = resp.drag_delta();
                if *horizontal && rect.width() > 40.0 {
                    *ratio = (*ratio + delta.x / rect.width()).clamp(0.15, 0.85);
                } else if !*horizontal && rect.height() > 40.0 {
                    *ratio = (*ratio + delta.y / rect.height()).clamp(0.15, 0.85);
                }
            }

            let split_color = if resp.hovered() || resp.dragged() {
                Color32::from_rgb(56, 189, 248)
            } else {
                Color32::from_rgb(42, 48, 60)
            };
            ui.painter().rect_filled(splitter_rect, 0.0, split_color);

            let id1 = format!("{}_0", id_prefix);
            let id2 = format!("{}_1", id_prefix);
            render_split_node(ui, first, panes, first_rect, &id1, rcx);
            render_split_node(ui, second, panes, second_rect, &id2, rcx);
        }
    }
}

fn render_single_pane(
    ui: &mut egui::Ui,
    session: &mut Session,
    pane_idx: usize,
    pane_rect: Rect,
    rcx: &mut PaneRenderCtx<'_>,
) {
    let is_active = pane_idx == rcx.active_pane;
    let is_bcast_target = match rcx.broadcast_mode {
        BroadcastMode::Off => false,
        BroadcastMode::All => true,
        BroadcastMode::Selected => rcx.broadcast_targets.contains(&pane_idx),
    };
    let active_sends_broadcast = match rcx.broadcast_mode {
        BroadcastMode::Off => false,
        BroadcastMode::All => true,
        BroadcastMode::Selected => rcx.broadcast_targets.contains(&rcx.active_pane),
    };

    let mut term_rect;
    if rcx.total_panes > 1 {
        let header_h = 22.0f32;
        let header_rect = Rect::from_min_max(
            pane_rect.min,
            Pos2::new(pane_rect.max.x, (pane_rect.min.y + header_h).min(pane_rect.max.y)),
        );
        term_rect = Rect::from_min_max(
            Pos2::new(pane_rect.min.x + 2.0, header_rect.max.y + 1.0),
            Pos2::new(pane_rect.max.x - 2.0, pane_rect.max.y - 2.0),
        );

        let header_bg = if is_active {
            Color32::from_rgb(24, 34, 48)
        } else {
            Color32::from_rgb(16, 20, 28)
        };
        ui.painter().rect_filled(header_rect, 0.0, header_bg);

        let border_col = if is_bcast_target && active_sends_broadcast {
            if is_active {
                Color32::from_rgb(251, 146, 60)
            } else {
                Color32::from_rgb(217, 119, 6)
            }
        } else if is_active {
            Color32::from_rgb(56, 189, 248)
        } else if is_bcast_target {
            Color32::from_rgb(140, 90, 40)
        } else {
            Color32::from_rgb(38, 44, 56)
        };
        ui.painter().rect_stroke(
            pane_rect,
            0.0,
            Stroke::new(1.2_f32, border_col),
            egui::StrokeKind::Inside,
        );

        ui.scope_builder(
            egui::UiBuilder::new().max_rect(header_rect.shrink2(Vec2::new(6.0, 2.0))),
            |ui| {
                ui.horizontal(|ui| {
                    let title_col = if is_active {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(160, 170, 185)
                    };
// === START: [2026-11-30] Индикатор состояния SSH-соединения в шапке сплит-панели ===
                    if session.is_ssh() {
                        let dot_col = match session.conn_state() {
                            SessionConnState::Connected => Color32::from_rgb(74, 222, 128),
                            SessionConnState::Connecting => Color32::from_rgb(250, 204, 21),
                            SessionConnState::Disconnected { clean_exit: false, .. } => {
                                Color32::from_rgb(248, 113, 113)
                            }
                            SessionConnState::Disconnected { clean_exit: true, .. }
                            | SessionConnState::Local => Color32::from_rgb(156, 163, 175),
                        };
                        ui.label(RichText::new("●").size(10.0).color(dot_col));
                    }
// === END: [2026-11-30] Индикатор состояния SSH-соединения в шапке сплит-панели ===
                    let lbl = ui.add(
                        egui::Label::new(
                            RichText::new(format!("[{}] {}", pane_idx + 1, session.title))
                                .size(12.0)
                                .color(title_col)
                                .strong(),
                        )
                        .sense(Sense::click()),
                    );
                    if lbl.clicked() {
                        *rcx.focus_pane = Some(pane_idx);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Закрыть панель").clicked() {
                            *rcx.close_pane_idx = Some(pane_idx);
                        }
                        if ui
                            .small_button("🔄")
                            .on_hover_text("Переподключить панель")
                            .clicked()
                        {
                            *rcx.reconnect_pane_idx = Some(pane_idx);
                        }
                        let bcast_btn = if is_bcast_target {
                            RichText::new("📡").color(Color32::from_rgb(251, 146, 60))
                        } else {
                            RichText::new("📡").color(Color32::from_rgb(110, 120, 135))
                        };
                        if ui
                            .small_button(bcast_btn)
                            .on_hover_text("Включить/выключить участие окна в рассылке (если выключено — ввод остаётся только в этом окне)")
                            .clicked()
                        {
                            *rcx.toggle_bcast_idx = Some(pane_idx);
                        }
                        let notify_btn = if session.notify_on_finish {
                            RichText::new("🔔").color(Color32::from_rgb(250, 204, 21))
                        } else {
                            RichText::new("🔔").color(Color32::from_rgb(110, 120, 135))
                        };
                        if ui
                            .small_button(notify_btn)
                            .on_hover_text("Уведомить о завершении команды в этом окне")
                            .clicked()
                        {
                            *rcx.toggle_notify_idx = Some(pane_idx);
                        }
                    });
                });
            },
        );
    } else {
        term_rect = pane_rect.shrink(2.0);
    }

    if session.is_rdp() {
        render_rdp_pane(ui, session, pane_idx, is_active, term_rect, rcx);
        return;
    }
    session.terminal.set_repaint_ctx(rcx.ctx);

// === START: [2026-11-30] Баннер обрыва SSH-сессии с таймером авто-реконнекта и кнопками ===
    let ssh_conn_state = if session.is_ssh() {
        Some(session.conn_state())
    } else {
        None
    };
    let is_ssh_disconnected = matches!(
        ssh_conn_state,
        Some(SessionConnState::Disconnected { .. })
    );
    if let Some(SessionConnState::Disconnected { reason, clean_exit }) = &ssh_conn_state {
        let banner_h = 28.0_f32;
        if term_rect.height() > banner_h + 24.0 {
            let banner_rect = Rect::from_min_max(
                term_rect.min,
                Pos2::new(term_rect.max.x, term_rect.min.y + banner_h),
            );
            term_rect.min.y = banner_rect.max.y + 2.0;

            let (bg_col, border_col, dot_col) = if *clean_exit {
                (
                    Color32::from_rgb(30, 36, 46),
                    Color32::from_rgb(75, 85, 99),
                    Color32::from_rgb(156, 163, 175),
                )
            } else {
                (
                    Color32::from_rgb(56, 22, 26),
                    Color32::from_rgb(220, 68, 68),
                    Color32::from_rgb(248, 113, 113),
                )
            };
            ui.painter().rect_filled(banner_rect, 3.0, bg_col);
            ui.painter().rect_stroke(
                banner_rect,
                3.0,
                Stroke::new(1.0_f32, border_col),
                egui::StrokeKind::Inside,
            );

            let auto_info = session.next_reconnect_at.map(|at| {
                let rem = at.saturating_duration_since(std::time::Instant::now()).as_secs();
                (rem.max(1), session.auto_reconnect_attempts + 1)
            });

            ui.scope_builder(
                egui::UiBuilder::new().max_rect(banner_rect.shrink2(Vec2::new(8.0, 2.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        let status_msg = if *clean_exit {
                            "Соединение закрыто сервером".to_string()
                        } else {
                            let short: String = reason.chars().take(65).collect();
                            format!("Соединение потеряно: {short}")
                        };
                        ui.label(
                            RichText::new(format!("● {status_msg}"))
                                .color(dot_col)
                                .small()
                                .strong(),
                        );
                        if let Some((secs, attempt)) = auto_info {
                            ui.label(
                                RichText::new(format!("· Авто-реконнект через {secs}с (попытка {attempt})"))
                                    .color(Color32::from_rgb(250, 204, 21))
                                    .small(),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("🔄 Переподключить (Enter)")
                                .clicked()
                            {
                                *rcx.reconnect_pane_idx = Some(pane_idx);
                            }
                            if auto_info.is_some()
                                && ui.small_button("× Отмена").clicked()
                            {
                                *rcx.cancel_auto_reconnect_idx = Some(pane_idx);
                            }
                        });
                    });
                },
            );
        }
    }
// === END: [2026-11-30] Баннер обрыва SSH-сессии с таймером авто-реконнекта и кнопками ===

    let font_id = FontId::monospace(rcx.font_size);
    let (char_w, line_h) = ui.fonts_mut(|f| {
        let glyph_w = f.glyph_width(&font_id, 'W');
        let row_h = f.row_height(&font_id);
        (glyph_w.max(6.0), (row_h * 1.15).max(12.0))
    });

    let cols = ((term_rect.width() / char_w).floor() as u16).max(20);
    let rows = ((term_rect.height() / line_h).floor() as u16).max(5);
    session.resize(cols, rows);
    session.flush_pending_resize();

    let interact_id = if is_active {
        rcx.term_id
    } else {
        Id::unique(("pane_canvas", pane_idx))
    };
    let response = ui.interact(term_rect, interact_id, Sense::click_and_drag());

// === START: [2026-12-15] Сохранение focus_lock_filter при клике по терминалу ===
    if !rcx.modal_open && (response.clicked() || response.drag_started()) {
        *rcx.focus_pane = Some(pane_idx);
        rcx.ctx.memory_mut(|m| super::lock_terminal_focus(m, rcx.term_id));
        if response.clicked() {
            *rcx.request_soft_kb = true;
        }
    }
// === END: [2026-12-15] Сохранение focus_lock_filter при клике по терминалу ===

// === START: [2026-11-30] Выделение слова по двойному клику и логической строки по тройному клику ===
    if is_active {
        if let Some(pointer_pos) = response.interact_pointer_pos() {
            let rel_x = (pointer_pos.x - term_rect.min.x).max(0.0);
            let rel_y = (pointer_pos.y - term_rect.min.y).max(0.0);
            let c = ((rel_x / char_w).floor() as usize).min(cols as usize - 1);
            let r = ((rel_y / line_h).floor() as usize).min(rows as usize - 1);

            if response.triple_clicked() {
                if let Some((s, e)) = session.terminal.logical_line_range_at(r) {
                    *rcx.sel_start = Some(s);
                    *rcx.sel_end = Some(e);
                } else {
                    *rcx.sel_start = None;
                    *rcx.sel_end = None;
                }
                *rcx.is_selecting = false;
            } else if response.double_clicked() {
                if let Some((s, e)) = session.terminal.word_range_at(r, c) {
                    *rcx.sel_start = Some(s);
                    *rcx.sel_end = Some(e);
                } else {
                    *rcx.sel_start = None;
                    *rcx.sel_end = None;
                }
                *rcx.is_selecting = false;
            } else if cfg!(target_os = "android") && response.drag_started_by(egui::PointerButton::Primary) {
                *rcx.touch_scroll_vel_y = 0.0;
                *rcx.touch_scroll_accum_y = 0.0;
            } else if cfg!(target_os = "android") && response.dragged_by(egui::PointerButton::Primary) {
                let (delta_y, dt) = ui.input(|i| (i.pointer.delta().y, i.stable_dt.clamp(0.004, 0.05)));
                if delta_y.abs() > 0.0 {
                    let inst_vel = delta_y / dt;
                    *rcx.touch_scroll_vel_y = *rcx.touch_scroll_vel_y * 0.55 + inst_vel * 0.45;
                    let gain = touch_scroll_gain(*rcx.touch_scroll_vel_y);
                    *rcx.touch_scroll_accum_y += delta_y * gain;
                    apply_scrollback_accum(rcx.touch_scroll_accum_y, line_h, session);
                }
            } else if response.drag_started_by(egui::PointerButton::Primary) {
                let abs_r = session.terminal.viewport_row_to_abs(r);
                *rcx.sel_start = Some((abs_r, c));
                *rcx.sel_end = Some((abs_r, c));
                *rcx.is_selecting = true;
            } else if response.dragged_by(egui::PointerButton::Primary) && *rcx.is_selecting {
                let abs_r = session.terminal.viewport_row_to_abs(r);
                *rcx.sel_end = Some((abs_r, c));
            } else if response.clicked() {
                *rcx.sel_start = None;
                *rcx.sel_end = None;
                *rcx.is_selecting = false;
            }
        }
        if response.drag_stopped() {
            *rcx.is_selecting = false;
            if cfg!(target_os = "android") {
                if rcx.touch_scroll_vel_y.abs() < 260.0 {
                    *rcx.touch_scroll_vel_y = 0.0;
                } else {
                    *rcx.touch_scroll_vel_y = rcx.touch_scroll_vel_y.clamp(-6500.0, 6500.0);
                }
            }
        }
        // === START: [2026-12-04] Плавное инерционное докручивание (fling) после быстрого взмаха на Android ===
        if cfg!(target_os = "android") && !rcx.modal_open {
            if ui.input(|i| i.pointer.any_pressed()) && !response.dragged_by(egui::PointerButton::Primary) {
                *rcx.touch_scroll_vel_y = 0.0;
                *rcx.touch_scroll_accum_y = 0.0;
            } else if !response.dragged_by(egui::PointerButton::Primary) && rcx.touch_scroll_vel_y.abs() >= 20.0 {
                let dt = ui.input(|i| i.stable_dt.clamp(0.004, 0.05));
                let step = *rcx.touch_scroll_vel_y * dt * touch_scroll_gain(*rcx.touch_scroll_vel_y).min(2.2);
                *rcx.touch_scroll_accum_y += step;
                if apply_scrollback_accum(rcx.touch_scroll_accum_y, line_h, session) {
                    *rcx.touch_scroll_vel_y = 0.0;
                } else {
                    *rcx.touch_scroll_vel_y *= (-dt * 4.2).exp();
                }
                if rcx.touch_scroll_vel_y.abs() < 20.0 {
                    *rcx.touch_scroll_vel_y = 0.0;
                } else {
                    rcx.ctx.request_repaint();
                }
            }
        }
        // === END: [2026-12-04] Плавное инерционное докручивание (fling) после быстрого взмаха на Android ===
    }
// === END: [2026-11-30] Выделение слова по двойному клику и логической строки по тройному клику ===

    let mut ctx_copy = false;
    let mut ctx_paste = false;
    let mut ctx_reconnect = false;
    let mut ctx_split_ssh_h = false;
    let mut ctx_split_ssh_v = false;
    let mut ctx_split_loc_h = false;
    let mut ctx_split_loc_v = false;
    let mut ctx_dup_h = false;
    let mut ctx_close = false;
    let has_prof = session.is_ssh();

    response.context_menu(|ui| {
        if ui
            .add_enabled(
                is_active && rcx.sel_start.is_some(),
                egui::Button::new("📋 Копировать (Cmd+C)"),
            )
            .clicked()
        {
            ctx_copy = true;
            ui.close();
        }
        if ui.button("📥 Вставить (Cmd+V)").clicked() {
            ctx_paste = true;
            ui.close();
        }
        if ui.button("🔄 Переподключить это окно").clicked() {
            ctx_reconnect = true;
            ui.close();
        }
        let mut notify_pane_val = session.notify_on_finish;
        if ui
            .checkbox(&mut notify_pane_val, "🔔 Уведомить о завершении команды")
            .changed()
        {
            *rcx.toggle_notify_idx = Some(pane_idx);
        }
        ui.separator();
// === START: [2026-12-13] ASCII-иконки сплита в контекстном меню для Android и Windows ===
        let (lbl_ssh_h, lbl_ssh_v, lbl_loc_h, lbl_loc_v) =
            if cfg!(any(target_os = "android", target_os = "windows")) {
            (
                "[|] Разделить вправо (SSH / Quick Connect)",
                "[=] Разделить вниз (SSH / Quick Connect)",
                "[|] Локальный терминал вправо",
                "[=] Локальный терминал вниз",
            )
        } else {
            (
                "▸ Разделить вправо (SSH / Quick Connect)",
                "▾ Разделить вниз (SSH / Quick Connect)",
                "▸ Локальный терминал вправо",
                "▾ Локальный терминал вниз",
            )
        };
        if ui.button(lbl_ssh_h).clicked() {
            ctx_split_ssh_h = true;
            ui.close();
        }
        if ui.button(lbl_ssh_v).clicked() {
            ctx_split_ssh_v = true;
            ui.close();
        }
        if ui.button(lbl_loc_h).clicked() {
            ctx_split_loc_h = true;
            ui.close();
        }
        if ui.button(lbl_loc_v).clicked() {
            ctx_split_loc_v = true;
            ui.close();
        }
// === END: [2026-12-01] ASCII-иконки сплита в контекстном меню на Android ===
        if has_prof && ui.button("📄 Дублировать SSH вправо").clicked() {
            ctx_dup_h = true;
            ui.close();
        }
        if rcx.total_panes > 1 {
            ui.separator();
            if ui.button("❌ Закрыть панель").clicked() {
                ctx_close = true;
                ui.close();
            }
        }
    });

    if ctx_copy {
        if let (Some(s), Some(e)) = (*rcx.sel_start, *rcx.sel_end) {
            let text = session.terminal.get_selected_text(s, e);
            if !text.is_empty() {
                rcx.ctx.copy_text(text.clone());
// === START: [2026-12-01] Системный буфер обмена Android при копировании/вставке в терминале ===
                #[cfg(target_os = "android")]
                crate::android_clipboard_set(&text);
                #[cfg(not(target_os = "android"))]
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(text);
                }
            }
        }
    }
    if ctx_paste {
        *rcx.focus_pane = Some(pane_idx);
        #[cfg(target_os = "android")]
        if let Some(text) = crate::android_clipboard_get() {
            *rcx.pending_paste = Some(text);
        }
        #[cfg(not(target_os = "android"))]
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(text) = cb.get_text() {
                *rcx.pending_paste = Some(text);
            }
        }
// === END: [2026-12-01] Системный буфер обмена Android при копировании/вставке в терминале ===
    }
    if ctx_reconnect {
        *rcx.reconnect_pane_idx = Some(pane_idx);
    }
    if ctx_split_ssh_h {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_ssh_req = Some(true);
    }
    if ctx_split_ssh_v {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_ssh_req = Some(false);
    }
    if ctx_split_loc_h {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_local_req = Some(true);
    }
    if ctx_split_loc_v {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_local_req = Some(false);
    }
    if ctx_dup_h {
        if let Some(p) = session.saved_profile() {
            *rcx.focus_pane = Some(pane_idx);
            *rcx.dup_ssh_req = Some((p, true));
        }
    }
    if ctx_close {
        *rcx.close_pane_idx = Some(pane_idx);
    }

    if is_active && !rcx.modal_open && !rcx.wants_kb_elsewhere && !rcx.suppress_input {
        let app_cursor = session
            .terminal
            .parser
            .lock()
            .map(|p| p.screen().application_cursor())
            .unwrap_or(false);

// === START: [2026-12-08] Вычисление активного ввода и подсказок автодополнения до обработки клавиш ===
        let active_prompt = if rcx.autocomplete_mode != AutocompleteMode::Off && !is_ssh_disconnected {
            session
                .terminal
                .extract_active_prompt_input(rcx.notify_prompt_exclude)
        } else {
            None
        };
        let typed_now = active_prompt
            .as_ref()
            .map(|a| a.typed_before_cursor.as_str())
            .unwrap_or("");
        if rcx.autocomplete_ui.dismissed_query.as_deref() != Some(typed_now) && !typed_now.is_empty() {
            rcx.autocomplete_ui.dismissed_query = None;
        }
        let recently_typed = rcx.autocomplete_ui.last_input_pane == Some((rcx.tab_idx, pane_idx))
            && !rcx.autocomplete_ui.history_browsing
            && rcx
                .autocomplete_ui
                .last_input_at
                .is_some_and(|t| t.elapsed().as_secs() < 15);
        let ac_suggestions = if let Some(ref ap) = active_prompt {
            let allow_empty = rcx.autocomplete_ui.force_open;
            let not_dismissed = rcx.autocomplete_ui.dismissed_query.as_deref()
                != Some(ap.typed_before_cursor.as_str());
            if not_dismissed
                && !rcx.autocomplete_ui.history_browsing
                && (rcx.autocomplete_ui.force_open
                    || (!ap.typed_before_cursor.trim().is_empty() && recently_typed))
            {
                crate::autocomplete::suggest_commands(
                    &ap.typed_before_cursor,
                    &session.host_tag(),
                    6,
                    allow_empty,
                )
            } else {
                Vec::new()
            }
        } else {
            rcx.autocomplete_ui.force_open = false;
            rcx.autocomplete_ui.selected_idx = None;
            Vec::new()
        };
        if let Some(sel) = rcx.autocomplete_ui.selected_idx {
            if ac_suggestions.is_empty() {
                rcx.autocomplete_ui.selected_idx = None;
            } else if sel >= ac_suggestions.len() {
                rcx.autocomplete_ui.selected_idx = Some(ac_suggestions.len() - 1);
            }
        }
        let popup_visible = rcx.autocomplete_mode == AutocompleteMode::PopupAndGhost
            && !ac_suggestions.is_empty()
            && active_prompt.is_some();
// === END: [2026-12-08] Вычисление активного ввода и подсказок автодополнения до обработки клавиш ===

// === START: [2026-12-01] Обработка Esc, Alt-модификатора и вставки из буфера в терминале ===
        #[cfg(target_os = "android")]
        if crate::android_escape_this_frame() {
            crate::consume_android_escape_frame();
            rcx.pending_input.push(0x1b);
        }

        let primary_mod = rcx.hotkeys.primary_modifier;
        let alt_is_primary = primary_mod == crate::profile::PrimaryHotkeyModifier::Alt;
// === START: [2026-12-13] Отслеживание текстового ввода для выхода из режима листания истории ===
        let mut text_edited_this_frame = false;
// === END: [2026-12-13] Отслеживание текстового ввода для выхода из режима листания истории ===

        rcx.ctx.input(|i| {
// === START: [2026-12-01] Учёт восстановленных модификаторов (Ctrl/Alt/Shift/⌘) при вводе в терминал на Android ===
            let eff_mods = super::hotkeys::effective_modifiers(i);

            for event in &i.events {
                match event {
                    egui::Event::Paste(text) => {
                        *rcx.pending_paste = Some(text.clone());
                        text_edited_this_frame = true;
                        rcx.autocomplete_ui.history_browsing = false;
                    }
                    // === START: [2026-12-14] Отправка ^C (0x03) и ^X (0x18) в терминал на Windows/Linux при перехвате Ctrl+C/X в Event::Copy/Cut ===
                    egui::Event::Copy => {
                        #[cfg(not(target_os = "macos"))]
                        if !is_ssh_disconnected
                            && eff_mods.ctrl
                            && !eff_mods.mac_cmd
                            && !(alt_is_primary && eff_mods.alt)
                        {
                            rcx.pending_input.push(0x03);
                        }
                    }
                    egui::Event::Cut => {
                        #[cfg(not(target_os = "macos"))]
                        if !is_ssh_disconnected
                            && eff_mods.ctrl
                            && !eff_mods.shift
                            && !eff_mods.mac_cmd
                            && !(alt_is_primary && eff_mods.alt)
                        {
                            rcx.pending_input.push(0x18);
                        }
                    }
                    // === END: [2026-12-14] Отправка ^C (0x03) и ^X (0x18) в терминал на Windows/Linux при перехвате Ctrl+C/X в Event::Copy/Cut ===
                    egui::Event::Text(text) => {
                        let skip_alt_text = alt_is_primary && eff_mods.alt;
                        if !is_ssh_disconnected
                            && !eff_mods.command
                            && !eff_mods.ctrl
                            && !eff_mods.mac_cmd
                            && !skip_alt_text
                        {
                            rcx.pending_input.extend_from_slice(text.as_bytes());
                            text_edited_this_frame = true;
                            rcx.autocomplete_ui.history_browsing = false;
                        }
                    }
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let ev_mods = super::hotkeys::merge_modifiers(*modifiers, eff_mods);
                        let logic_or_phys = physical_key.unwrap_or(*key);
                        if is_ssh_disconnected {
                            if *key == Key::Enter
                                && !ev_mods.ctrl
                                && !ev_mods.alt
                                && !ev_mods.mac_cmd
                                && !ev_mods.command
                            {
                                *rcx.reconnect_pane_idx = Some(pane_idx);
                            }
                            continue;
                        }

// === START: [2026-12-14] Удаление выбранной подсказки автодополнения по primary_mod + Backspace/Delete ===
                        let primary_pressed = match primary_mod {
                            crate::profile::PrimaryHotkeyModifier::Command => {
                                ev_mods.mac_cmd || ev_mods.command
                            }
                            crate::profile::PrimaryHotkeyModifier::Ctrl => {
                                ev_mods.ctrl && !ev_mods.alt && !ev_mods.mac_cmd
                            }
                            crate::profile::PrimaryHotkeyModifier::Alt => {
                                ev_mods.alt && !ev_mods.ctrl && !ev_mods.mac_cmd
                            }
                        };
                        if primary_pressed
                            && (*key == Key::Backspace || *key == Key::Delete)
                            && popup_visible
                            && !ac_suggestions.is_empty()
                            && !rcx.autocomplete_ui.history_browsing
                        {
                            let idx = rcx
                                .autocomplete_ui
                                .selected_idx
                                .unwrap_or(0)
                                .min(ac_suggestions.len() - 1);
                            if crate::autocomplete::remove_suggested_command(
                                &ac_suggestions[idx].command,
                            ) {
                                *rcx.sync_dirty_req = true;
                            }
                            rcx.autocomplete_ui.selected_idx = None;
                            continue;
                        }
// === END: [2026-12-14] Удаление выбранной подсказки автодополнения по primary_mod + Backspace/Delete ===

                        // Вставка из системного буфера обмена по Alt+V (в режиме Alt) или Ctrl+Shift+V (в режиме Ctrl)
                        let kb_paste = logic_or_phys == Key::V
                            && ((alt_is_primary && ev_mods.alt && !ev_mods.ctrl && !ev_mods.mac_cmd)
                                || (cfg!(target_os = "android")
                                    && primary_mod == crate::profile::PrimaryHotkeyModifier::Ctrl
                                    && ev_mods.ctrl
                                    && ev_mods.shift
                                    && !ev_mods.alt
                                    && !ev_mods.mac_cmd));
                        if kb_paste {
                            #[cfg(target_os = "android")]
                            if let Some(text) = crate::android_clipboard_get() {
                                *rcx.pending_paste = Some(text);
                            }
                            #[cfg(not(target_os = "android"))]
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                if let Ok(text) = cb.get_text() {
                                    *rcx.pending_paste = Some(text);
                                }
                            }
                            continue;
                        }

                        if ev_mods.ctrl
                            && !ev_mods.mac_cmd
                            && !(cfg!(target_os = "android") && ev_mods.shift)
                            && !(alt_is_primary && ev_mods.alt)
                        {
                            if *key == Key::Space && rcx.autocomplete_mode != AutocompleteMode::Off {
                                rcx.autocomplete_ui.force_open = true;
                                rcx.autocomplete_ui.history_browsing = false;
                                rcx.autocomplete_ui.dismissed_query = None;
                                rcx.autocomplete_ui.selected_idx = Some(0);
                                rcx.autocomplete_ui.last_input_pane = Some((rcx.tab_idx, pane_idx));
                                rcx.autocomplete_ui.last_input_at = Some(std::time::Instant::now());
                                text_edited_this_frame = true;
                                continue;
                            }
                            if let Some(ctrl_byte) = key_to_ctrl_byte(logic_or_phys) {
                                rcx.pending_input.push(ctrl_byte);
                                continue;
                            }
                        }
                        if (ev_mods.mac_cmd || ev_mods.command)
                            && !matches!(
                                *key,
                                Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12
                            )
                        {
                            continue;
                        }

// === START: [2026-12-04] Alt+стрелки (Home/End/PageUp/PageDown) и Alt+Backspace работают и при primary_modifier = Alt ===
                        #[cfg(target_os = "android")]
                        if ev_mods.alt && !ev_mods.ctrl && !ev_mods.shift {
                            if *key == Key::Backspace {
                                rcx.pending_input.extend_from_slice(b"\x1b[3~");
                                continue;
                            }
                            if *key == Key::ArrowUp {
                                rcx.pending_input.extend_from_slice(b"\x1b[5~");
                                continue;
                            }
                            if *key == Key::ArrowDown {
                                rcx.pending_input.extend_from_slice(b"\x1b[6~");
                                continue;
                            }
                            if *key == Key::ArrowLeft {
                                rcx.pending_input.extend_from_slice(if app_cursor {
                                    b"\x1bOH"
                                } else {
                                    b"\x1b[H"
                                });
                                continue;
                            }
                            if *key == Key::ArrowRight {
                                rcx.pending_input.extend_from_slice(if app_cursor {
                                    b"\x1bOF"
                                } else {
                                    b"\x1b[F"
                                });
                                continue;
                            }
                        }
// === END: [2026-12-04] Alt+стрелки (Home/End/PageUp/PageDown) и Alt+Backspace работают и при primary_modifier = Alt ===
// === END: [2026-12-01] Обработка Esc, Alt-модификатора и вставки из буфера в терминале ===

                        let is_alt = ev_mods.alt;
// === END: [2026-12-01] Учёт восстановленных модификаторов (Ctrl/Alt/Shift/⌘) при вводе в терминал на Android ===
// === START: [2026-12-13] Стрелки при пустом вводе / листании истории уходят в shell, а при введённом тексте работают с popup ===
                        if (*key == Key::ArrowUp || *key == Key::ArrowDown)
                            && !ev_mods.ctrl
                            && !ev_mods.mac_cmd
                            && !ev_mods.command
                            && (typed_now.trim().is_empty() || rcx.autocomplete_ui.history_browsing)
                            && !rcx.autocomplete_ui.force_open
                        {
                            rcx.autocomplete_ui.history_browsing = true;
                            rcx.autocomplete_ui.selected_idx = None;
                        } else if (*key == Key::Backspace || *key == Key::Delete)
                            && !ev_mods.ctrl
                            && !ev_mods.alt
                            && !ev_mods.mac_cmd
                            && !ev_mods.command
                        {
                            rcx.autocomplete_ui.history_browsing = false;
                            text_edited_this_frame = true;
                        }

                        if !ac_suggestions.is_empty()
                            && !rcx.autocomplete_ui.history_browsing
                            && !ev_mods.ctrl
                            && !ev_mods.mac_cmd
                            && !ev_mods.command
                        {
                            if !ev_mods.alt && *key == Key::Escape && (popup_visible || rcx.autocomplete_ui.force_open) {
                                rcx.autocomplete_ui.dismissed_query = Some(typed_now.to_string());
                                rcx.autocomplete_ui.force_open = false;
                                rcx.autocomplete_ui.selected_idx = None;
                                continue;
                            }
                            if !ev_mods.alt
                                && *key == Key::ArrowRight
                                && active_prompt
                                    .as_ref()
                                    .is_some_and(|a| a.tail_after_cursor.trim().is_empty())
                            {
                                let idx = rcx.autocomplete_ui.selected_idx.unwrap_or(0).min(ac_suggestions.len() - 1);
                                let bytes = crate::autocomplete::build_completion_input_bytes(
                                    typed_now,
                                    &ac_suggestions[idx].command,
                                );
                                rcx.pending_input.extend_from_slice(&bytes);
                                rcx.autocomplete_ui.force_open = false;
                                rcx.autocomplete_ui.selected_idx = None;
                                continue;
                            }
                            if popup_visible {
                                if *key == Key::ArrowDown {
                                    let next = match rcx.autocomplete_ui.selected_idx {
                                        Some(i) => (i + 1) % ac_suggestions.len(),
                                        None => 0,
                                    };
                                    rcx.autocomplete_ui.selected_idx = Some(next);
                                    continue;
                                }
                                if *key == Key::ArrowUp {
                                    let prev = match rcx.autocomplete_ui.selected_idx {
                                        Some(0) | None => ac_suggestions.len() - 1,
                                        Some(i) => i - 1,
                                    };
                                    rcx.autocomplete_ui.selected_idx = Some(prev);
                                    continue;
                                }
                                if !ev_mods.alt
                                    && (*key == Key::Enter || *key == Key::Tab)
                                    && rcx.autocomplete_ui.selected_idx.is_some()
                                {
                                    let idx = rcx.autocomplete_ui.selected_idx.unwrap().min(ac_suggestions.len() - 1);
                                    let bytes = crate::autocomplete::build_completion_input_bytes(
                                        typed_now,
                                        &ac_suggestions[idx].command,
                                    );
                                    rcx.pending_input.extend_from_slice(&bytes);
                                    rcx.autocomplete_ui.force_open = false;
                                    rcx.autocomplete_ui.selected_idx = None;
                                    continue;
                                }
                            }
                        }
                        if *key == Key::Enter {
                            rcx.autocomplete_ui.force_open = false;
                            rcx.autocomplete_ui.selected_idx = None;
                            rcx.autocomplete_ui.dismissed_query = None;
                            rcx.autocomplete_ui.history_browsing = false;
                        }
// === END: [2026-12-13] Стрелки при пустом вводе / листании истории уходят в shell, а при введённом тексте работают с popup ===
                        match key {
                            Key::Enter => rcx.pending_input.push(b'\r'),
                            Key::Backspace => rcx.pending_input.push(0x7f),
                            Key::Tab => rcx.pending_input.push(b'\t'),
                            Key::Escape => rcx.pending_input.push(0x1b),
                            #[cfg(target_os = "android")]
                            Key::BrowserBack => rcx.pending_input.push(0x1b),
                            Key::ArrowUp => rcx.pending_input.extend_from_slice(if app_cursor {
                                b"\x1bOA"
                            } else {
                                b"\x1b[A"
                            }),
                            Key::ArrowDown => rcx.pending_input.extend_from_slice(if app_cursor {
                                b"\x1bOB"
                            } else {
                                b"\x1b[B"
                            }),
                            Key::ArrowRight => {
                                if is_alt {
                                    rcx.pending_input.extend_from_slice(b"\x1bf");
                                } else {
                                    rcx.pending_input.extend_from_slice(if app_cursor {
                                        b"\x1bOC"
                                    } else {
                                        b"\x1b[C"
                                    });
                                }
                            }
                            Key::ArrowLeft => {
                                if is_alt {
                                    rcx.pending_input.extend_from_slice(b"\x1bb");
                                } else {
                                    rcx.pending_input.extend_from_slice(if app_cursor {
                                        b"\x1bOD"
                                    } else {
                                        b"\x1b[D"
                                    });
                                }
                            }
// === START: [2026-11-30] Поддержка application_cursor для Home/End и клавиша Insert ===
                            Key::Home => rcx.pending_input.extend_from_slice(if app_cursor {
                                b"\x1bOH"
                            } else {
                                b"\x1b[H"
                            }),
                            Key::End => rcx.pending_input.extend_from_slice(if app_cursor {
                                b"\x1bOF"
                            } else {
                                b"\x1b[F"
                            }),
                            Key::Insert => rcx.pending_input.extend_from_slice(b"\x1b[2~"),
// === END: [2026-11-30] Поддержка application_cursor для Home/End и клавиша Insert ===
                            Key::PageUp => rcx.pending_input.extend_from_slice(b"\x1b[5~"),
                            Key::PageDown => rcx.pending_input.extend_from_slice(b"\x1b[6~"),
                            Key::Delete => rcx.pending_input.extend_from_slice(b"\x1b[3~"),
                            Key::F1 => rcx.pending_input.extend_from_slice(b"\x1bOP"),
                            Key::F2 => rcx.pending_input.extend_from_slice(b"\x1bOQ"),
                            Key::F3 => rcx.pending_input.extend_from_slice(b"\x1bOR"),
                            Key::F4 => rcx.pending_input.extend_from_slice(b"\x1bOS"),
                            Key::F5 => rcx.pending_input.extend_from_slice(b"\x1b[15~"),
                            Key::F6 => rcx.pending_input.extend_from_slice(b"\x1b[17~"),
                            Key::F7 => rcx.pending_input.extend_from_slice(b"\x1b[18~"),
                            Key::F8 => rcx.pending_input.extend_from_slice(b"\x1b[19~"),
                            Key::F9 => rcx.pending_input.extend_from_slice(b"\x1b[20~"),
                            Key::F10 => rcx.pending_input.extend_from_slice(b"\x1b[21~"),
                            Key::F11 => rcx.pending_input.extend_from_slice(b"\x1b[23~"),
                            Key::F12 => rcx.pending_input.extend_from_slice(b"\x1b[24~"),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        });
// === START: [2026-12-08] Фиксация времени последнего пользовательского ввода в активной панели ===
        if !rcx.pending_input.is_empty() && text_edited_this_frame {
            rcx.autocomplete_ui.last_input_pane = Some((rcx.tab_idx, pane_idx));
            rcx.autocomplete_ui.last_input_at = Some(std::time::Instant::now());
        }
// === END: [2026-12-08] Фиксация времени последнего пользовательского ввода в активной панели ===
    }

    if response.hovered() && !rcx.modal_open {
        let scroll_y = rcx.ctx.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            if let Ok(mut parser) = session.terminal.parser.lock() {
                if !parser.screen().alternate_screen() {
                    let cur_sb = parser.screen().scrollback();
                    let lines_delta = ((scroll_y.abs() / line_h).round() as usize).max(1);
                    let new_sb = if scroll_y > 0.0 {
                        cur_sb.saturating_add(lines_delta)
                    } else {
                        cur_sb.saturating_sub(lines_delta)
                    };
                    parser.screen_mut().set_scrollback(new_sb);
                }
            }
        }
    }

    let palette = rcx.palette;
    let painter = ui.painter_at(term_rect);
    let mut sb_info: Option<(usize, usize)> = None;
// === START: [2026-12-04] Расчёт абсолютного номера строки при отрисовке выделения ===
    let total_scrolled = session.terminal.total_scrolled() as i64;
// === END: [2026-12-04] Расчёт абсолютного номера строки при отрисовке выделения ===
    if let Ok(mut parser) = session.terminal.parser.lock() {
        let is_alt_screen = parser.screen().alternate_screen();
        let scrollback_offset = parser.screen().scrollback();
        if !is_alt_screen {
            parser.screen_mut().set_scrollback(usize::MAX);
            let max_sb = parser.screen().scrollback();
            parser.screen_mut().set_scrollback(scrollback_offset);
            if max_sb > 0 {
                sb_info = Some((scrollback_offset, max_sb));
            }
        }
        let screen = parser.screen();
        let (cur_row, cur_col) = screen.cursor_position();
        let vis_cur_row = (cur_row as usize) + scrollback_offset;
        let hide_cursor = screen.hide_cursor() || vis_cur_row >= (rows as usize);

        let sel_range = if is_active {
            match (*rcx.sel_start, *rcx.sel_end) {
                (Some(s), Some(e)) => Some(if s <= e { (s, e) } else { (e, s) }),
                _ => None,
            }
        } else {
            None
        };

        let cached_hl = if rcx.highlight_settings.enabled && !is_alt_screen {
            Some(session.terminal.get_or_compute_highlights(
                screen,
                rows,
                cols,
                scrollback_offset,
                rcx.highlight_settings,
            ))
        } else {
            None
        };
        let mut run_text = String::with_capacity(cols as usize);

// === START: [2026-11-30] Подготовка меток времени и отслеживание наведённой строки ===
        let show_timestamps = !is_alt_screen && rcx.timestamp_mode != TimestampMode::Off;
        let line_stamps = if show_timestamps {
            Some(session.terminal.visible_line_stamps(rows, scrollback_offset))
        } else {
            None
        };
        let today = chrono::Local::now().date_naive();
        let hovered_row = if show_timestamps && !rcx.modal_open {
            rcx.ctx.input(|i| i.pointer.hover_pos()).and_then(|pos| {
                if term_rect.contains(pos) {
                    let rr = ((pos.y - term_rect.min.y).max(0.0) / line_h).floor() as usize;
                    (rr < rows as usize).then_some(rr)
                } else {
                    None
                }
            })
        } else {
            None
        };
        let ts_font = FontId::monospace((rcx.font_size * 0.80).clamp(10.0, 14.0));
        let ts_right_x = if sb_info.is_some() {
            term_rect.max.x - 14.0
        } else {
            term_rect.max.x - 6.0
        };
// === END: [2026-11-30] Подготовка меток времени и отслеживание наведённой строки ===

        for r in 0..rows as usize {
            let abs_r = total_scrolled + (r as i64) - (scrollback_offset as i64);
            let y = term_rect.min.y + (r as f32) * line_h;
            let y_min = y.floor();
            let y_max = (y + line_h).ceil();

            let mut run_color: Option<Color32> = None;
            let mut run_start_col: usize = 0;

            for c in 0..=cols as usize {
                let cell_bg = if c < cols as usize {
                    let is_cursor =
                        is_active && !hide_cursor && r == vis_cur_row && c == cur_col as usize;
                    let is_selected = if let Some((s, e)) = sel_range {
                        (abs_r, c) >= s && (abs_r, c) <= e
                    } else {
                        false
                    };
                    if is_cursor {
                        Some(palette.cursor)
                    } else if is_selected {
                        Some(palette.selection)
                    } else if let Some(cell) = screen.cell(r as u16, c as u16) {
                        let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), palette);
                        let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, palette);
                        if cell.inverse() {
                            std::mem::swap(&mut fg, &mut bg);
                        }
                        if bg != palette.bg {
                            Some(bg)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                if cell_bg != run_color {
                    if let Some(col_val) = run_color {
                        let x_min = (term_rect.min.x + (run_start_col as f32) * char_w).floor();
                        let x_max = (term_rect.min.x + (c as f32) * char_w).ceil();
                        painter.rect_filled(
                            Rect::from_min_max(Pos2::new(x_min, y_min), Pos2::new(x_max, y_max)),
                            0.0,
                            col_val,
                        );
                    }
                    run_color = cell_bg;
                    run_start_col = c;
                }
            }

            let row_hl = cached_hl
                .as_ref()
                .and_then(|v| v.get(r))
                .and_then(|o| o.as_ref());

            run_text.clear();
            let mut run_text_start_col: usize = 0;
            let mut run_text_fg = palette.fg;
            let mut last_non_space_col: Option<usize> = None;

            for c in 0..cols as usize {
                let x = term_rect.min.x + (c as f32) * char_w;
                if let Some(cell) = screen.cell(r as u16, c as u16) {
                    let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), palette);
                    let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, palette);

                    if cell.inverse() {
                        std::mem::swap(&mut fg, &mut bg);
                    } else if matches!(cell.fgcolor(), vt100::Color::Default) {
                        if let Some(hl_vec) = row_hl {
                            if let Some(hl_col) = hl_vec.get(c).and_then(|v| *v) {
                                fg = hl_col;
                            }
                        }
                    }

                    let is_cursor =
                        is_active && !hide_cursor && r == vis_cur_row && c == cur_col as usize;
                    if is_cursor {
                        fg = palette.bg;
                    }

                    // === START: [2026-11-30] Zero-alloc на пустых ячейках (has_contents + &str в vt100 0.18) ===
                    let text = if cell.has_contents() {
                        cell.contents()
                    } else {
                        ""
                    };
                    // === END: [2026-11-30] Zero-alloc на пустых ячейках (has_contents + &str в vt100 0.18) ===
                    if !text.is_empty() && text != " " {
                        last_non_space_col = Some(c);
                    }
                    let is_ascii_run = !is_cursor
                        && text.len() == 1
                        && text.as_bytes()[0].is_ascii_graphic();

                    if is_ascii_run {
                        if !run_text.is_empty() && run_text_fg == fg {
                            run_text.push(text.as_bytes()[0] as char);
                        } else {
                            if !run_text.is_empty() {
                                let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                                painter.text(
                                    Pos2::new(rx, y + line_h * 0.05),
                                    egui::Align2::LEFT_TOP,
                                    &run_text,
                                    font_id.clone(),
                                    run_text_fg,
                                );
                                run_text.clear();
                            }
                            run_text_start_col = c;
                            run_text_fg = fg;
                            run_text.push(text.as_bytes()[0] as char);
                        }
                    } else {
                        if !run_text.is_empty() {
                            let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                            painter.text(
                                Pos2::new(rx, y + line_h * 0.05),
                                egui::Align2::LEFT_TOP,
                                &run_text,
                                font_id.clone(),
                                run_text_fg,
                            );
                            run_text.clear();
                        }
                        if !text.is_empty()
                            && text != " "
                            && !draw_special_terminal_glyph(&painter, text, x, y, char_w, line_h, fg)
                        {
                            painter.text(
                                Pos2::new(x, y + line_h * 0.05),
                                egui::Align2::LEFT_TOP,
                                text,
                                font_id.clone(),
                                fg,
                            );
                        }
                    }

                    if cell.underline() {
                        painter.line_segment(
                            [
                                Pos2::new(x, y + line_h - 1.5),
                                Pos2::new(x + char_w, y + line_h - 1.5),
                            ],
                            Stroke::new(1.0_f32, fg),
                        );
                    }
                } else if !run_text.is_empty() {
                    let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                    painter.text(
                        Pos2::new(rx, y + line_h * 0.05),
                        egui::Align2::LEFT_TOP,
                        &run_text,
                        font_id.clone(),
                        run_text_fg,
                    );
                    run_text.clear();
                }
            }
            if !run_text.is_empty() {
                let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                painter.text(
                    Pos2::new(rx, y + line_h * 0.05),
                    egui::Align2::LEFT_TOP,
                    &run_text,
                    font_id.clone(),
                    run_text_fg,
                );
                run_text.clear();
            }

// === START: [2026-11-30] Отрисовка бейджа даты/времени справа от строки (не попадает в копирование) ===
            if let Some(stamps) = &line_stamps {
                if let Some(stamp) = stamps.get(r).and_then(|s| *s) {
                    let is_hovered = hovered_row == Some(r);
                    let visible_for_mode = match rcx.timestamp_mode {
                        TimestampMode::CommandsAndHover => {
                            last_non_space_col.is_some() && (stamp.is_command || is_hovered)
                        }
                        TimestampMode::AllLines => last_non_space_col.is_some(),
                        TimestampMode::Off => false,
                    };
                    if visible_for_mode {
                        let ts_text = format_line_timestamp(stamp.unix_secs, today);
                        if !ts_text.is_empty() {
                            let text_col = if stamp.is_command {
                                if is_hovered {
                                    Color32::from_rgb(196, 224, 255)
                                } else {
                                    Color32::from_rgb(148, 184, 224)
                                }
                            } else {
                                Color32::from_rgb(140, 152, 168)
                            };
                            let galley = painter.layout_no_wrap(ts_text, ts_font.clone(), text_col);
                            let pill_w = galley.size().x + 10.0;
                            let pill_h = (galley.size().y + 2.0).min(line_h);
                            let pill_left = (ts_right_x - pill_w).max(term_rect.min.x);
                            let text_end_x = last_non_space_col
                                .map(|c| term_rect.min.x + ((c + 1) as f32) * char_w)
                                .unwrap_or(term_rect.min.x);
                            let overlap_hidden = rcx.timestamp_mode == TimestampMode::AllLines
                                && !stamp.is_command
                                && !is_hovered
                                && text_end_x + 4.0 > pill_left;
                            if !overlap_hidden {
                                let pill_top = y + (line_h - pill_h) * 0.5;
                                let pill_rect = Rect::from_min_max(
                                    Pos2::new(pill_left, pill_top),
                                    Pos2::new(ts_right_x, pill_top + pill_h),
                                );
                                let bg_col = if stamp.is_command {
                                    Color32::from_rgba_unmultiplied(
                                        24,
                                        34,
                                        48,
                                        if is_hovered { 235 } else { 195 },
                                    )
                                } else {
                                    Color32::from_rgba_unmultiplied(
                                        palette.bg.r(),
                                        palette.bg.g(),
                                        palette.bg.b(),
                                        220,
                                    )
                                };
                                painter.rect_filled(pill_rect, 3.0, bg_col);
                                if !stamp.is_command {
                                    painter.rect_stroke(
                                        pill_rect,
                                        3.0,
                                        Stroke::new(
                                            0.8_f32,
                                            Color32::from_rgba_unmultiplied(100, 116, 139, 90),
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let text_y = pill_top + (pill_h - galley.size().y) * 0.5;
                                painter.galley(
                                    Pos2::new(pill_left + 5.0, text_y),
                                    galley,
                                    text_col,
                                );
                            }
                        }
                    }
                }
            }
// === END: [2026-11-30] Отрисовка бейджа даты/времени справа от строки (не попадает в копирование) ===
        }
        if scrollback_offset > 0 && vis_cur_row >= (rows as usize) {
            let badge_text = format!("↑ {}", scrollback_offset);
            let badge_pos = Pos2::new(term_rect.max.x - 16.0, term_rect.max.y - 8.0);
            let badge_rect = Rect::from_min_max(
                Pos2::new(badge_pos.x - 56.0, badge_pos.y - 18.0),
                badge_pos,
            );
            painter.rect_filled(badge_rect, 4.0, Color32::from_rgba_unmultiplied(30, 41, 59, 220));
            painter.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge_text,
                FontId::proportional(11.0),
                Color32::from_rgb(56, 189, 248),
            );
        }
    }

    if let Some((sb_offset, max_sb)) = sb_info {
        let track_w = 8.0f32;
        let track_rect = Rect::from_min_max(
            Pos2::new((term_rect.max.x - track_w).max(term_rect.min.x), term_rect.min.y + 2.0),
            Pos2::new(term_rect.max.x, term_rect.max.y - 2.0),
        );
        let track_h = track_rect.height().max(24.0);
        let total_lines = (rows as f32) + (max_sb as f32);
        let thumb_h = ((rows as f32 / total_lines) * track_h).clamp(22.0, track_h);
        let frac = 1.0 - (sb_offset as f32 / max_sb as f32).clamp(0.0, 1.0);
        let thumb_y = track_rect.min.y + frac * (track_h - thumb_h);
        let thumb_rect = Rect::from_min_max(
            Pos2::new(track_rect.min.x + 1.0, thumb_y),
            Pos2::new(track_rect.max.x - 1.0, thumb_y + thumb_h),
        );

        let sb_resp = ui.interact(
            track_rect,
            Id::unique(("pane_sb", pane_idx)),
            Sense::click_and_drag(),
        );
        if (sb_resp.clicked() || sb_resp.dragged()) && !rcx.modal_open {
            if let Some(pos) = sb_resp.interact_pointer_pos() {
                let travel = (track_h - thumb_h).max(1.0);
                let new_frac = ((pos.y - track_rect.min.y - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
                let new_sb = ((1.0 - new_frac) * (max_sb as f32)).round() as usize;
                if let Ok(mut parser) = session.terminal.parser.lock() {
                    parser.screen_mut().set_scrollback(new_sb);
                }
            }
        }

        painter.rect_filled(
            track_rect,
            3.0,
            Color32::from_rgba_unmultiplied(30, 36, 48, 85),
        );
        let thumb_col = if sb_resp.hovered() || sb_resp.dragged() {
            Color32::from_rgb(96, 165, 250)
        } else {
            Color32::from_rgba_unmultiplied(130, 145, 170, 160)
        };
        painter.rect_filled(thumb_rect, 3.0, thumb_col);
    }

// === START: [2026-12-08] Отрисовка inline Ghost-подсказки и интерактивного меню автодополнения ===
    if is_active && !rcx.modal_open && !rcx.wants_kb_elsewhere && !rcx.suppress_input && rcx.autocomplete_mode != AutocompleteMode::Off {
        if let Some(ap) = session
            .terminal
            .extract_active_prompt_input(rcx.notify_prompt_exclude)
        {
            let recently_typed = rcx.autocomplete_ui.last_input_pane == Some((rcx.tab_idx, pane_idx))
                && !rcx.autocomplete_ui.history_browsing
                && rcx
                    .autocomplete_ui
                    .last_input_at
                    .is_some_and(|t| t.elapsed().as_secs() < 15);
            let not_dismissed = rcx.autocomplete_ui.dismissed_query.as_deref()
                != Some(ap.typed_before_cursor.as_str());
            if not_dismissed
                && !rcx.autocomplete_ui.history_browsing
                && (rcx.autocomplete_ui.force_open
                    || (!ap.typed_before_cursor.trim().is_empty() && recently_typed))
            {
                let suggestions = crate::autocomplete::suggest_commands(
                    &ap.typed_before_cursor,
                    &session.host_tag(),
                    6,
                    rcx.autocomplete_ui.force_open,
                );
                if !suggestions.is_empty() {
                    let sel_idx = rcx
                        .autocomplete_ui
                        .selected_idx
                        .map(|i| i.min(suggestions.len() - 1));
                    let top_cmd = &suggestions[sel_idx.unwrap_or(0)].command;

                    if ap.tail_after_cursor.trim().is_empty() {
                        if let Some(ghost) = top_cmd.strip_prefix(&ap.typed_before_cursor) {
                            let avail_cols = (cols as usize).saturating_sub(ap.cursor_col as usize);
                            if avail_cols > 1 && !ghost.is_empty() {
                                let clipped: String = ghost.chars().take(avail_cols).collect();
                                let gx = term_rect.min.x + (ap.cursor_col as f32) * char_w;
                                let gy = term_rect.min.y + (ap.cursor_row as f32) * line_h + line_h * 0.05;
                                painter.text(
                                    Pos2::new(gx, gy),
                                    egui::Align2::LEFT_TOP,
                                    clipped,
                                    font_id.clone(),
                                    Color32::from_rgba_unmultiplied(148, 163, 184, 130),
                                );
                            }
                        }
                    }

// === START: [2026-12-14] Адаптивная ширина popup автодополнения, обрезка длинных строк и hover-подсветка × ===
                    if rcx.autocomplete_mode == AutocompleteMode::PopupAndGhost {
                        let row_h = (line_h * 1.18).max(20.0);
                        let chrome_h = 34.0f32;
                        let max_fit_w = (term_rect.width() - 8.0).max(140.0);
                        let popup_w = (term_rect.width() - 16.0).min(520.0).clamp(140.0, max_fit_w);
                        let cursor_x = term_rect.min.x + (ap.cursor_col as f32) * char_w;
                        let popup_x = cursor_x.clamp(
                            term_rect.min.x + 4.0,
                            (term_rect.max.x - popup_w - 4.0).max(term_rect.min.x + 4.0),
                        );
                        let cursor_top_y = term_rect.min.y + (ap.cursor_row as f32) * line_h;
                        let cursor_bot_y = cursor_top_y + line_h;
                        let avail_below = (term_rect.max.y - cursor_bot_y - 6.0).max(0.0);
                        let avail_above = (cursor_top_y - term_rect.min.y - 6.0).max(0.0);
                        let full_h = (suggestions.len() as f32) * row_h + chrome_h;

                        let open_above = if avail_below >= full_h {
                            false
                        } else if avail_above >= full_h {
                            true
                        } else {
                            avail_above > avail_below
                        };
                        let avail_h = if open_above { avail_above } else { avail_below };
                        let max_visible = (((avail_h - chrome_h) / row_h).floor() as isize)
                            .clamp(0, suggestions.len() as isize) as usize;

                        if max_visible > 0 {
                            let visible_suggestions = &suggestions[..max_visible];
                            let (pivot, anchor_pos) = if open_above {
                                (egui::Align2::LEFT_BOTTOM, Pos2::new(popup_x, cursor_top_y - 4.0))
                            } else {
                                (egui::Align2::LEFT_TOP, Pos2::new(popup_x, cursor_bot_y + 4.0))
                            };
                            let del_hotkey = match rcx.hotkeys.primary_modifier {
                                crate::profile::PrimaryHotkeyModifier::Command => {
                                    if cfg!(target_os = "macos") {
                                        "⌘Bksp"
                                    } else {
                                        "Ctrl+Bksp"
                                    }
                                }
                                crate::profile::PrimaryHotkeyModifier::Ctrl => "Ctrl+Bksp",
                                crate::profile::PrimaryHotkeyModifier::Alt => "Alt+Bksp",
                            };

                            egui::Area::new(Id::unique(("ac_popup", rcx.tab_idx, pane_idx)))
                                .order(egui::Order::Foreground)
                                .pivot(pivot)
                                .fixed_pos(anchor_pos)
                                .show(rcx.ctx, |ui| {
                                    egui::Frame::NONE
                                        .fill(Color32::from_rgba_unmultiplied(15, 23, 42, 245))
                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)))
                                        .corner_radius(5.0)
                                        .inner_margin(4.0)
// === START: [2026-12-14] Фиксированная геометрия строк popup автодополнения без растягивания по высоте ===
                                        .show(ui, |ui| {
                                            let inner_w = (popup_w - 8.0).max(120.0);
                                            ui.set_width(inner_w);
                                            ui.set_max_width(inner_w);
                                            let cmd_font = FontId::monospace((rcx.font_size * 0.90).clamp(11.0, 15.0));
                                            let badge_font = FontId::proportional(11.0);
                                            for (idx, item) in visible_suggestions.iter().enumerate() {
                                                let is_sel = sel_idx == Some(idx);
                                                let (row_rect, _) = ui.allocate_exact_size(
                                                    Vec2::new(inner_w, row_h),
                                                    Sense::hover(),
                                                );
                                                let del_rect = Rect::from_center_size(
                                                    Pos2::new(row_rect.max.x - 13.0, row_rect.center().y),
                                                    Vec2::splat(18.0),
                                                );
                                                let del_resp = ui.interact(
                                                    del_rect,
                                                    Id::unique(("ac_del", rcx.tab_idx, pane_idx, idx)),
                                                    Sense::click(),
                                                );
                                                let badge_galley = ui.painter().layout_no_wrap(
                                                    item.source.badge(),
                                                    badge_font.clone(),
                                                    Color32::from_rgb(100, 116, 139),
                                                );
                                                let badge_w = badge_galley.size().x;
                                                let badge_x = (del_rect.min.x - 6.0 - badge_w)
                                                    .max(row_rect.min.x + 40.0);
                                                let cmd_hit_rect = Rect::from_min_max(
                                                    row_rect.min,
                                                    Pos2::new(del_rect.min.x - 2.0, row_rect.max.y),
                                                );
                                                let cmd_resp = ui.interact(
                                                    cmd_hit_rect,
                                                    Id::unique(("ac_cmd", rcx.tab_idx, pane_idx, idx)),
                                                    Sense::click(),
                                                );
                                                let row_bg = if is_sel {
                                                    Color32::from_rgb(30, 58, 138)
                                                } else if cmd_resp.hovered() {
                                                    Color32::from_rgba_unmultiplied(51, 65, 85, 160)
                                                } else {
                                                    Color32::TRANSPARENT
                                                };
                                                ui.painter().rect_filled(row_rect, 3.0, row_bg);

                                                let cmd_color = if is_sel {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(226, 232, 240)
                                                };
                                                let cmd_galley = ui.painter().layout_no_wrap(
                                                    item.command.clone(),
                                                    cmd_font.clone(),
                                                    cmd_color,
                                                );
                                                let text_clip_rect = Rect::from_min_max(
                                                    Pos2::new(row_rect.min.x + 6.0, row_rect.min.y),
                                                    Pos2::new(
                                                        (badge_x - 6.0).max(row_rect.min.x + 24.0),
                                                        row_rect.max.y,
                                                    ),
                                                );
                                                ui.painter().with_clip_rect(text_clip_rect).galley(
                                                    Pos2::new(
                                                        row_rect.min.x + 6.0,
                                                        row_rect.center().y - cmd_galley.size().y * 0.5,
                                                    ),
                                                    cmd_galley,
                                                    cmd_color,
                                                );
                                                ui.painter().galley(
                                                    Pos2::new(
                                                        badge_x,
                                                        row_rect.center().y - badge_galley.size().y * 0.5,
                                                    ),
                                                    badge_galley,
                                                    Color32::from_rgb(100, 116, 139),
                                                );

                                                if del_resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        del_rect,
                                                        3.0,
                                                        Color32::from_rgba_unmultiplied(239, 68, 68, 70),
                                                    );
                                                }
                                                let x_col = if del_resp.hovered() {
                                                    Color32::from_rgb(248, 113, 113)
                                                } else {
                                                    Color32::from_rgb(148, 163, 184)
                                                };
                                                ui.painter().text(
                                                    del_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "×",
                                                    FontId::proportional(11.0),
                                                    x_col,
                                                );

                                                if del_resp
                                                    .on_hover_text(format!("Удалить команду ({del_hotkey})"))
                                                    .clicked()
                                                {
                                                    if crate::autocomplete::remove_suggested_command(&item.command) {
                                                        *rcx.sync_dirty_req = true;
                                                    }
                                                    rcx.autocomplete_ui.selected_idx = None;
                                                } else if cmd_resp.clicked() {
                                                    let bytes = crate::autocomplete::build_completion_input_bytes(
                                                        &ap.typed_before_cursor,
                                                        &item.command,
                                                    );
                                                    rcx.pending_input.extend_from_slice(&bytes);
                                                    rcx.autocomplete_ui.force_open = false;
                                                    rcx.autocomplete_ui.selected_idx = None;
                                                }
                                            }
                                            ui.separator();
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "→ подставить · ↑↓ выбор · {del_hotkey}/× удалить · Esc"
                                                    ))
                                                    .small()
                                                    .color(Color32::from_rgb(148, 163, 184)),
                                                )
                                                .truncate(),
                                            );
                                        });
// === END: [2026-12-14] Фиксированная геометрия строк popup автодополнения без растягивания по высоте ===
                                });
                        }
                    }
// === END: [2026-12-14] Адаптивная ширина popup автодополнения, обрезка длинных строк и hover-подсветка × ===
                }
            }
        }
    }
// === END: [2026-12-08] Отрисовка inline Ghost-подсказки и интерактивного меню автодополнения ===
}

// === START: [2026-12-13] Векторная отрисовка символов Braille (U+2800..U+28FF) и Block Elements (U+2580..U+259F) ===
fn draw_special_terminal_glyph(
    painter: &egui::Painter,
    text: &str,
    x: f32,
    y: f32,
    char_w: f32,
    line_h: f32,
    fg: Color32,
) -> bool {
    let mut chars = text.chars();
    let Some(ch) = chars.next() else {
        return false;
    };
    if chars.next().is_some() {
        return false;
    }

    let cp = ch as u32;
    if (0x2800..=0x28FF).contains(&cp) {
        let bits = cp - 0x2800;
        const DOT_BITS: [(u32, usize, usize); 8] = [
            (0x01, 0, 0),
            (0x02, 0, 1),
            (0x04, 0, 2),
            (0x40, 0, 3),
            (0x08, 1, 0),
            (0x10, 1, 1),
            (0x20, 1, 2),
            (0x80, 1, 3),
        ];
        let x0 = x + char_w * 0.30;
        let x1 = x + char_w * 0.70;
        let top = y + line_h * 0.16;
        let step_y = (line_h * 0.68) / 3.0;
        let radius = (char_w * 0.14).min(line_h * 0.075).max(1.0);
        for (mask, col_i, row_i) in DOT_BITS {
            if bits & mask != 0 {
                let cx = if col_i == 0 { x0 } else { x1 };
                let cy = top + (row_i as f32) * step_y;
                painter.circle_filled(Pos2::new(cx, cy), radius, fg);
            }
        }
        return true;
    }

    if (0x2580..=0x259F).contains(&cp) {
        let cell_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(char_w, line_h));
        let draw_rect = match cp {
            0x2580 => Some(Rect::from_min_max(
                Pos2::new(x, y),
                Pos2::new(x + char_w, y + line_h * 0.5),
            )),
            0x2581..=0x2588 => {
                let frac = ((cp - 0x2580) as f32) / 8.0;
                Some(Rect::from_min_max(
                    Pos2::new(x, y + line_h * (1.0 - frac)),
                    Pos2::new(x + char_w, y + line_h),
                ))
            }
            0x2589..=0x258F => {
                let frac = ((0x2590 - cp) as f32) / 8.0;
                Some(Rect::from_min_max(
                    Pos2::new(x, y),
                    Pos2::new(x + char_w * frac, y + line_h),
                ))
            }
            0x2590 => Some(Rect::from_min_max(
                Pos2::new(x + char_w * 0.5, y),
                Pos2::new(x + char_w, y + line_h),
            )),
            0x2591 => {
                let c = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), (fg.a() / 4).max(40));
                painter.rect_filled(cell_rect, 0.0, c);
                return true;
            }
            0x2592 => {
                let c = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), (fg.a() / 2).max(80));
                painter.rect_filled(cell_rect, 0.0, c);
                return true;
            }
            0x2593 => {
                let c = Color32::from_rgba_unmultiplied(
                    fg.r(),
                    fg.g(),
                    fg.b(),
                    ((fg.a() as u16 * 3) / 4) as u8,
                );
                painter.rect_filled(cell_rect, 0.0, c);
                return true;
            }
            0x2594 => Some(Rect::from_min_max(
                Pos2::new(x, y),
                Pos2::new(x + char_w, y + line_h / 8.0),
            )),
            0x2595 => Some(Rect::from_min_max(
                Pos2::new(x + char_w * (7.0 / 8.0), y),
                Pos2::new(x + char_w, y + line_h),
            )),
            _ => None,
        };
        if let Some(r) = draw_rect {
            painter.rect_filled(r, 0.0, fg);
            return true;
        }
    }

    false
}
// === END: [2026-12-13] Векторная отрисовка символов Braille (U+2800..U+28FF) и Block Elements (U+2580..U+259F) ===

// === START: [2026-12-04] Unit-тест адаптивного ускорения тач-скролла ===
#[cfg(test)]
mod tests {
    use super::touch_scroll_gain;

    #[test]
    fn touch_scroll_gain_is_exact_when_slow_and_accelerates_when_fast() {
        assert!((touch_scroll_gain(0.0) - 1.0).abs() < f32::EPSILON);
        assert!((touch_scroll_gain(300.0) - 1.0).abs() < f32::EPSILON);
        assert!((touch_scroll_gain(1050.0) - 2.0).abs() < 0.01);
        assert!(touch_scroll_gain(5000.0) <= 3.21);
    }
}
// === END: [2026-12-04] Unit-тест адаптивного ускорения тач-скролла ===
// === END: [2026-11-30] Модуль рендера SplitNode и терминальных панелей (выделен из app.rs) ===
