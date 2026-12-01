// === START: [2026-11-30] Модуль RDP-панели с пропорциональной адаптацией 34"/HiDPI и переключением качества ===
use super::hotkeys::is_rdp_reserved_app_hotkey;
use super::terminal_pane::PaneRenderCtx;
use crate::profile::{
    save_vault_password, vault_key_for_credential, vault_key_for_profile, Profile, ProfileStore,
    ProtocolKind,
};
use crate::rdp::{
    compute_rdp_target_geometry, egui_key_to_scancode, launch_external_rdp, RdpStatus,
};
use crate::session::Session;
use eframe::egui::{self, Color32, FontId, Id, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};

pub(super) fn render_rdp_pane(
    ui: &mut egui::Ui,
    session: &mut Session,
    pane_idx: usize,
    is_active: bool,
    pane_rect: Rect,
    rcx: &mut PaneRenderCtx<'_>,
) {
    let toolbar_h = 26.0_f32;
    let is_fs = *rcx.rdp_fullscreen;
    let hover_top = rcx
        .ctx
        .input(|i| i.pointer.hover_pos())
        .map(|p| p.y <= pane_rect.min.y + 40.0)
        .unwrap_or(false);
    let show_toolbar = !is_fs || hover_top;

    let toolbar_rect = Rect::from_min_max(
        pane_rect.min,
        Pos2::new(pane_rect.max.x, (pane_rect.min.y + toolbar_h).min(pane_rect.max.y)),
    );
    let canvas_rect = if is_fs {
        pane_rect
    } else {
        Rect::from_min_max(
            Pos2::new(pane_rect.min.x, toolbar_rect.max.y),
            pane_rect.max,
        )
    };

    let mut trigger_cad = false;
    let mut trigger_cse = false;
    let mut trigger_external = false;
    let mut trigger_reconnect = false;
    let mut toggle_fullscreen = false;
    let mut toggle_stretch = false;
    let mut toggle_quality = false;
    let mut ext_err: Option<String> = None;

// === START: [2026-12-01] Чтение состояния авто-реконнекта RDP перед заимствованием rdp_mut ===
    let rdp_auto_attempts = session.auto_reconnect_attempts;
    let rdp_auto_info = session.next_reconnect_at.map(|at| {
        let rem = at
            .saturating_duration_since(std::time::Instant::now())
            .as_secs();
        (rem.max(1), session.auto_reconnect_attempts + 1)
    });
    let mut did_manual_reconnect = false;
// === END: [2026-12-01] Чтение состояния авто-реконнекта RDP перед заимствованием rdp_mut ===

    if let Some((profile, rdp, texture, user_buf, pass_buf)) = session.rdp_mut() {
        let status = rdp.get_status();
        let ppp = rcx.ctx.pixels_per_point();
        let geom = compute_rdp_target_geometry(
            canvas_rect.width(),
            canvas_rect.height(),
            ppp,
            profile.rdp_quality,
        );

        if status == RdpStatus::NeedReconnect {
            rdp.reconnect(geom.width, geom.height, geom.scale_pct);
        }

        let (fb_w, fb_h, full_frame, patches) = {
            let mut fb = rdp.frame.lock().unwrap();
            let ff = fb.full_frame.take();
            let ps = std::mem::take(&mut fb.patches);
            (fb.width, fb.height, ff, ps)
        };

        let quality_tip = format!(
            "Качество RDP: {}\nТекущий кадр: {}×{}\nЦелевой: {}×{} ({}% DPI)\nНажмите для переключения (2.5K → 4K → HiDPI)",
            profile.rdp_quality.label(),
            fb_w,
            fb_h,
            geom.width,
            geom.height,
            geom.scale_pct
        );

        if show_toolbar && !is_fs {
            ui.painter()
                .rect_filled(toolbar_rect, 0.0, Color32::from_rgb(16, 20, 28));
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(toolbar_rect.shrink2(Vec2::new(6.0, 2.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        let (dot, st_text, st_col) = match &status {
                            RdpStatus::NeedPassword => (
                                "🔑",
                                format!("Требуется пароль для {}@{}:{}", profile.username, profile.host, profile.port),
                                Color32::from_rgb(250, 204, 21),
                            ),
                            RdpStatus::NeedReconnect | RdpStatus::Connecting => (
                                "●",
                                format!("Подключение к {}:{}...", profile.host, profile.port),
                                Color32::from_rgb(250, 204, 21),
                            ),
                            RdpStatus::Connected => (
                                "●",
                                format!("RDP: {}:{}", profile.host, profile.port),
                                Color32::from_rgb(74, 222, 128),
                            ),
                            RdpStatus::Error(e) => (
                                "●",
                                format!("Ошибка: {e}"),
                                Color32::from_rgb(248, 113, 113),
                            ),
                            RdpStatus::Closed => (
                                "●",
                                "Соединение закрыто".to_string(),
                                Color32::from_rgb(150, 160, 175),
                            ),
                        };
                        ui.label(RichText::new(format!("{dot} {st_text}")).color(st_col).small());

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("⛶ Весь экран")
                                .on_hover_text(format!("Развернуть RDP-сессию на весь экран ({})", rcx.rdp_fs_hotkey_label))
                                .clicked()
                            {
                                toggle_fullscreen = true;
                            }
                            if ui
                                .small_button("🔄 Переподкл.")
                                .on_hover_text("Переподключить RDP-сессию")
                                .clicked()
                            {
                                trigger_reconnect = true;
                            }
                            if ui
                                .small_button(profile.rdp_quality.short_label())
                                .on_hover_text(&quality_tip)
                                .clicked()
                            {
                                toggle_quality = true;
                            }
                            let stretch_label = if profile.rdp_stretch_to_fit {
                                "↔ Заполнить"
                            } else {
                                "📐 Пропорции"
                            };
                            if ui
                                .small_button(stretch_label)
                                .on_hover_text("Переключить: сохранять пропорции или растянуть изображение на всё окно")
                                .clicked()
                            {
                                toggle_stretch = true;
                            }
                            if ui
                                .small_button("🖥 Внешний клиент")
                                .on_hover_text("Открыть во внешнем RDP-клиенте (Windows App / mstsc / xfreerdp)")
                                .clicked()
                            {
                                trigger_external = true;
                            }
                            if ui
                                .small_button("⌨ Ctrl+Shift+Esc")
                                .on_hover_text("Отправить Ctrl+Shift+Esc (Диспетчер задач Windows)")
                                .clicked()
                            {
                                trigger_cse = true;
                            }
                            if ui
                                .small_button("⌨ Ctrl+Alt+Del")
                                .on_hover_text("Отправить Ctrl+Alt+Del на удалённый стол")
                                .clicked()
                            {
                                trigger_cad = true;
                            }
                        });
                    });
                },
            );
        }

        if toggle_quality {
            profile.rdp_quality = profile.rdp_quality.next();
            rdp.profile.rdp_quality = profile.rdp_quality;
            let new_geom = compute_rdp_target_geometry(
                canvas_rect.width(),
                canvas_rect.height(),
                ppp,
                profile.rdp_quality,
            );
            rdp.force_resize_now(new_geom.width, new_geom.height, new_geom.scale_pct);
            *rcx.save_rdp_quality_req = Some((profile.id.clone(), profile.rdp_quality));
        }
        if toggle_stretch {
            profile.rdp_stretch_to_fit = !profile.rdp_stretch_to_fit;
            rdp.profile.rdp_stretch_to_fit = profile.rdp_stretch_to_fit;
            *rcx.save_rdp_stretch_req = Some((profile.id.clone(), profile.rdp_stretch_to_fit));
        }
        let stretch_to_fit = profile.rdp_stretch_to_fit;
        if toggle_fullscreen {
            *rcx.rdp_fullscreen = !*rcx.rdp_fullscreen;
            rcx.ctx
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(*rcx.rdp_fullscreen));
        }
        if trigger_cad {
            rdp.send_ctrl_alt_del();
        }
        if trigger_cse {
            rdp.send_ctrl_shift_esc();
        }
        if trigger_external {
            if let Err(e) = launch_external_rdp(profile) {
                ext_err = Some(e);
            }
        }
        if trigger_reconnect {
            *texture = None;
            rdp.reconnect(geom.width, geom.height, geom.scale_pct);
            did_manual_reconnect = true;
        }

        if status == RdpStatus::Connected && !toggle_quality {
            rdp.request_resize(geom.width, geom.height, geom.scale_pct);
        }
        rdp.tick(is_active && !rcx.modal_open);

        let draw_rect = if stretch_to_fit {
            canvas_rect
        } else if fb_w > 0 && fb_h > 0 {
            let cw = canvas_rect.width().max(1.0);
            let ch = canvas_rect.height().max(1.0);
            let fw = fb_w as f32;
            let fh = fb_h as f32;
            let scale = (cw / fw).min(ch / fh);
            let dw = (fw * scale).round();
            let dh = (fh * scale).round();
            Rect::from_center_size(canvas_rect.center(), Vec2::new(dw, dh))
        } else {
            canvas_rect
        };

        let draw_phys_w = (draw_rect.width() * ppp).round() as i32;
        let draw_phys_h = (draw_rect.height() * ppp).round() as i32;
        let tex_opts = if (draw_phys_w - i32::from(fb_w)).abs() <= 2
            && (draw_phys_h - i32::from(fb_h)).abs() <= 2
        {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };

        if let Some((_, _, full_img)) = full_frame {
            if let Some(tex) = texture.as_mut() {
                tex.set(full_img, tex_opts);
            } else {
                *texture = Some(ui.ctx().load_texture(
                    format!("rdp_tex_{pane_idx}"),
                    full_img,
                    tex_opts,
                ));
            }
        }
        if !patches.is_empty() {
            if let Some(tex) = texture.as_mut() {
                let ts = tex.size();
                if ts == [fb_w as usize, fb_h as usize] {
                    for (pos, patch) in patches {
                        if pos[0] + patch.width() <= ts[0] && pos[1] + patch.height() <= ts[1] {
                            tex.set_partial(pos, patch, tex_opts);
                        }
                    }
                }
            }
        }

        ui.painter().rect_filled(canvas_rect, 0.0, Color32::BLACK);

        if let Some(tex) = texture.as_ref() {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter().image(tex.id(), draw_rect, uv, Color32::WHITE);
        }

        let show_overlay = status != RdpStatus::Connected && status != RdpStatus::NeedReconnect;
        if show_overlay {
            ui.painter().rect_filled(
                canvas_rect,
                0.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, 175),
            );
            let needs_auth_form = match &status {
                RdpStatus::NeedPassword => true,
                RdpStatus::Error(e) => crate::session::is_rdp_auth_error(e),
                _ => false,
            };
            if needs_auth_form {
                let mut submit_auth = false;
                let form_rect = Rect::from_center_size(canvas_rect.center(), Vec2::new(340.0, 190.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(form_rect), |ui| {
                    egui::Frame::window(ui.style())
                        .fill(Color32::from_rgb(20, 25, 34))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)))
                        .show(ui, |ui| {
                            ui.set_min_width(310.0);
                            ui.label(
                                RichText::new(format!("🔑 Вход на RDP {}:{}", profile.host, profile.port))
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            if let RdpStatus::Error(err) = &status {
                                ui.label(
                                    RichText::new(err)
                                        .small()
                                        .color(Color32::from_rgb(248, 113, 113)),
                                );
                            }
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("Логин:  ");
                                ui.add(egui::TextEdit::singleline(user_buf).desired_width(210.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Пароль:");
                                let pw_edit = ui.add(
                                    egui::TextEdit::singleline(pass_buf)
                                        .password(true)
                                        .desired_width(210.0)
                                        .hint_text("введите пароль..."),
                                );
                                if pw_edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    submit_auth = true;
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if ui.button(RichText::new("🔌 Подключиться").strong()).clicked() {
                                    submit_auth = true;
                                }
                                if ui.button("🖥 Внешний клиент").clicked() {
                                    if let Err(e) = launch_external_rdp(profile) {
                                        ext_err = Some(e);
                                    }
                                }
                            });
                        });
                });
                if submit_auth {
                    let mut updated_prof = profile.clone();
                    updated_prof.username = user_buf.clone();
                    if !pass_buf.is_empty() {
                        save_vault_password(&vault_key_for_profile(&updated_prof), pass_buf);
                    }
                    rdp.connect_with_password(
                        user_buf.clone(),
                        pass_buf.clone(),
                        geom.width,
                        geom.height,
                        geom.scale_pct,
                    );
                }
// === START: [2026-12-01] Карточка обрыва/закрытия RDP с авто-реконнектом, кнопкой и Enter ===
            } else if matches!(status, RdpStatus::Error(_) | RdpStatus::Closed) {
                let mut overlay_reconnect = false;
                let (title_text, title_col, border_col) = match &status {
                    RdpStatus::Error(_) => (
                        "● Соединение RDP потеряно",
                        Color32::from_rgb(248, 113, 113),
                        Color32::from_rgb(220, 68, 68),
                    ),
                    _ => (
                        "● RDP-сессия завершена",
                        Color32::from_rgb(156, 163, 175),
                        Color32::from_rgb(75, 85, 99),
                    ),
                };
                let card_rect = Rect::from_center_size(canvas_rect.center(), Vec2::new(430.0, 175.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                    egui::Frame::window(ui.style())
                        .fill(Color32::from_rgb(20, 25, 34))
                        .stroke(Stroke::new(1.0_f32, border_col))
                        .show(ui, |ui| {
                            ui.set_min_width(390.0);
                            ui.label(RichText::new(title_text).strong().color(title_col));
                            if let RdpStatus::Error(err) = &status {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(err)
                                        .small()
                                        .color(Color32::from_rgb(226, 232, 240)),
                                );
                            }
                            if let Some((secs, attempt)) = rdp_auto_info {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Авто-переподключение через {secs}с (попытка {attempt}/{})...",
                                        crate::session::MAX_AUTO_RECONNECT_ATTEMPTS
                                    ))
                                    .small()
                                    .color(Color32::from_rgb(250, 204, 21)),
                                );
                            }
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .button(RichText::new("🔄 Переподключить (Enter)").strong())
                                    .clicked()
                                {
                                    overlay_reconnect = true;
                                }
                                if rdp_auto_info.is_some()
                                    && ui.button("✕ Отмена").clicked()
                                {
                                    *rcx.cancel_auto_reconnect_idx = Some(pane_idx);
                                }
                            });
                        });
                });
                if is_active
                    && !rcx.modal_open
                    && !rcx.wants_kb_elsewhere
                    && !rcx.suppress_input
                    && rcx.ctx.input(|i| {
                        let mods = super::hotkeys::effective_modifiers(i);
                        i.key_pressed(Key::Enter)
                            && !mods.ctrl
                            && !mods.alt
                            && !mods.mac_cmd
                            && !mods.command
                    })
                {
                    overlay_reconnect = true;
                }
                if overlay_reconnect {
                    *texture = None;
                    rdp.reconnect(geom.width, geom.height, geom.scale_pct);
                    did_manual_reconnect = true;
                }
            } else {
                let msg = match &status {
                    RdpStatus::NeedReconnect | RdpStatus::Connecting => {
                        if rdp_auto_attempts > 0 {
                            format!(
                                "Подключение к RDP {}:{} (попытка {rdp_auto_attempts}/{})...",
                                profile.host,
                                profile.port,
                                crate::session::MAX_AUTO_RECONNECT_ATTEMPTS
                            )
                        } else {
                            format!("Подключение к RDP {}:{}...", profile.host, profile.port)
                        }
                    }
                    _ => String::new(),
                };
                ui.painter().text(
                    canvas_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(15.0),
                    Color32::WHITE,
                );
            }
// === END: [2026-12-01] Карточка обрыва/закрытия RDP с авто-реконнектом, кнопкой и Enter ===
        }

        if let Some(err) = ext_err {
            ui.painter().text(
                Pos2::new(canvas_rect.center().x, canvas_rect.min.y + 24.0),
                egui::Align2::CENTER_TOP,
                format!("⚠ {err}"),
                FontId::proportional(13.0),
                Color32::from_rgb(248, 113, 113),
            );
        }

        if !rcx.modal_open && status == RdpStatus::Connected && fb_w > 0 && fb_h > 0 {
            let interact_id = if is_active {
                rcx.term_id
            } else {
                Id::unique(("rdp_canvas", pane_idx))
            };
            let response = ui.interact(canvas_rect, interact_id, Sense::click_and_drag());

            if response.clicked() || response.drag_started() || response.secondary_clicked() {
                *rcx.focus_pane = Some(pane_idx);
                rcx.ctx.memory_mut(|m| m.request_focus(rcx.term_id));
            }
            let map_pos = |pos: Pos2| -> (u16, u16) {
                let nx = ((pos.x - draw_rect.min.x) / draw_rect.width().max(1.0)).clamp(0.0, 1.0);
                let ny = ((pos.y - draw_rect.min.y) / draw_rect.height().max(1.0)).clamp(0.0, 1.0);
                let rx = (nx * (fb_w as f32)).round().clamp(0.0, (fb_w - 1) as f32) as u16;
                let ry = (ny * (fb_h as f32)).round().clamp(0.0, (fb_h - 1) as f32) as u16;
                (rx, ry)
            };

            if response.hovered() {
                if let Some(pos) = rcx.ctx.input(|i| i.pointer.hover_pos()) {
                    let over_fs_toolbar = is_fs && show_toolbar && pos.y <= pane_rect.min.y + 28.0;
                    if canvas_rect.contains(pos) && !over_fs_toolbar {
                        let (rx, ry) = map_pos(pos);
                        if rcx.ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
                            rdp.send_mouse_move(rx, ry);
                        }
                        let (scroll_x, scroll_y) = rcx.ctx.input(|i| (i.smooth_scroll_delta.x, i.smooth_scroll_delta.y));
                        if scroll_y.abs() > 0.5 {
                            rdp.send_wheel(true, scroll_y, rx, ry);
                        }
                        if scroll_x.abs() > 0.5 {
                            rdp.send_wheel(false, scroll_x, rx, ry);
                        }
                    }
                }
            }

            if let Some(pos) = rcx.ctx.input(|i| i.pointer.interact_pos()) {
                let over_fs_toolbar = is_fs && show_toolbar && pos.y <= pane_rect.min.y + 28.0;
                if canvas_rect.contains(pos) && !over_fs_toolbar {
                    let (rx, ry) = map_pos(pos);
                    for (egui_btn, rdp_btn) in [
                        (egui::PointerButton::Primary, ironrdp_input::MouseButton::Left),
                        (egui::PointerButton::Secondary, ironrdp_input::MouseButton::Right),
                        (egui::PointerButton::Middle, ironrdp_input::MouseButton::Middle),
                    ] {
                        if rcx.ctx.input(|i| i.pointer.button_pressed(egui_btn)) {
                            rdp.send_mouse_button(rdp_btn, true, rx, ry);
                        }
                        if rcx.ctx.input(|i| i.pointer.button_released(egui_btn)) {
                            rdp.send_mouse_button(rdp_btn, false, rx, ry);
                        }
                    }
                }
            }

// === START: [2026-11-30] Устранение задваивания букв в RDP (разделение сканкодов и Event::Text) ===
            if !is_active && !rcx.rdp_pressed_keys.is_empty() {
                for key in rcx.rdp_pressed_keys.drain() {
                    if let Some(sc) = egui_key_to_scancode(key) {
                        rdp.send_key_scancode(sc, false);
                    }
                }
            }

            if is_active && !rcx.wants_kb_elsewhere && !rcx.suppress_input {
// === START: [2026-12-01] Учёт восстановленных модификаторов клавиатуры в RDP на Android ===
                let cur_mods = rcx.ctx.input(super::hotkeys::effective_modifiers);
// === END: [2026-12-01] Учёт восстановленных модификаторов клавиатуры в RDP на Android ===
                if cur_mods.ctrl != rcx.rdp_prev_mods.ctrl {
                    rdp.send_key_scancode(ironrdp_input::Scancode::from_u16(0x1D), cur_mods.ctrl);
                }
                if cur_mods.shift != rcx.rdp_prev_mods.shift {
                    rdp.send_key_scancode(ironrdp_input::Scancode::from_u16(0x2A), cur_mods.shift);
                }
                if cur_mods.alt != rcx.rdp_prev_mods.alt {
                    rdp.send_key_scancode(ironrdp_input::Scancode::from_u16(0x38), cur_mods.alt);
                }
                *rcx.rdp_prev_mods = cur_mods;

                let events = rcx.ctx.input(|i| i.events.clone());
                let frame_has_space_key = events.iter().any(|ev| {
                    matches!(
                        ev,
                        egui::Event::Key {
                            key: Key::Space,
                            pressed: true,
                            modifiers,
                            ..
                        } if !modifiers.mac_cmd && !cur_mods.mac_cmd
                    )
                });
// === START: [2026-12-01] Доставка клавиши Esc с Android в RDP-сессию ===
                #[cfg(target_os = "android")]
                if crate::android_escape_this_frame() {
                    crate::consume_android_escape_frame();
                    let esc_sc = ironrdp_input::Scancode::from_u16(0x01);
                    rdp.send_key_scancode(esc_sc, true);
                    rdp.send_key_scancode(esc_sc, false);
                }
// === END: [2026-12-01] Доставка клавиши Esc с Android в RDP-сессию ===
                for ev in events {
                    match ev {
// === START: [2026-11-30] Обработка Cmd+C/X/V (Copy/Cut/Paste) и трансляция Cmd+<клавиша> -> Ctrl+<клавиша> в RDP ===
                        egui::Event::Copy => {
                            rdp.send_ctrl_scancode_tap(
                                ironrdp_input::Scancode::from_u16(0x2E),
                                cur_mods.shift,
                            );
                        }
                        egui::Event::Cut => {
                            rdp.send_ctrl_scancode_tap(
                                ironrdp_input::Scancode::from_u16(0x2D),
                                false,
                            );
                        }
                        egui::Event::Paste(txt) => {
                            rdp.sync_clipboard_and_paste(Some(txt), cur_mods.shift);
                        }
                        egui::Event::PasteImage(_) => {
                            rdp.sync_clipboard_and_paste(None, cur_mods.shift);
                        }
                        egui::Event::Key {
                            key,
                            physical_key,
                            pressed,
                            modifiers,
                            ..
                        } => {
// === START: [2026-12-01] Нормализация BrowserBack -> Escape на Android для RDP ===
                            let key = if super::hotkeys::is_escape_key(key) {
                                Key::Escape
                            } else {
                                key
                            };
                            let physical_key = physical_key.map(|k| {
                                if super::hotkeys::is_escape_key(k) {
                                    Key::Escape
                                } else {
                                    k
                                }
                            });
// === END: [2026-12-01] Нормализация BrowserBack -> Escape на Android для RDP ===
                            if modifiers.mac_cmd || cur_mods.mac_cmd {
                                if !pressed {
                                    continue;
                                }
                                let mut eff_mods = modifiers;
                                eff_mods.mac_cmd = true;
                                eff_mods.command = true;
                                eff_mods.shift |= cur_mods.shift;
                                eff_mods.alt |= cur_mods.alt;
                                if is_rdp_reserved_app_hotkey(
                                    rcx.hotkeys,
                                    key,
                                    physical_key,
                                    eff_mods,
                                    rcx.total_tabs,
                                ) {
                                    continue;
                                }
                                let eff_key = physical_key.unwrap_or(key);
                                if eff_key == Key::V {
                                    rdp.sync_clipboard_and_paste(None, eff_mods.shift);
                                } else if let Some(sc) = egui_key_to_scancode(eff_key) {
                                    rdp.send_ctrl_scancode_tap(sc, eff_mods.shift);
                                }
                                continue;
                            }
                            if pressed {
                                #[cfg(target_os = "android")]
                                if (modifiers.alt || cur_mods.alt)
                                    && !modifiers.ctrl
                                    && !cur_mods.ctrl
                                    && !modifiers.shift
                                    && !cur_mods.shift
                                {
                                    if let Some(fk) = super::hotkeys::alt_key_to_fkey(
                                        physical_key.unwrap_or(key),
                                    ) {
                                        if let Some(sc) = egui_key_to_scancode(fk) {
                                            let alt_sc = ironrdp_input::Scancode::from_u16(0x38);
                                            rdp.send_ops(vec![
                                                ironrdp_input::Operation::KeyReleased(alt_sc),
                                                ironrdp_input::Operation::KeyPressed(sc),
                                                ironrdp_input::Operation::KeyReleased(sc),
                                                ironrdp_input::Operation::KeyPressed(alt_sc),
                                            ]);
                                            continue;
                                        }
                                    }
                                }
                                let ctrl_or_alt = modifiers.ctrl
                                    || modifiers.alt
                                    || cur_mods.ctrl
                                    || cur_mods.alt;
                                let eff_key = if ctrl_or_alt {
                                    physical_key.unwrap_or(key)
                                } else {
                                    key
                                };
                                if is_rdp_scancode_only_key(eff_key) || ctrl_or_alt {
                                    if let Some(sc) = egui_key_to_scancode(eff_key) {
                                        rcx.rdp_pressed_keys.insert(eff_key);
                                        rdp.send_key_scancode(sc, true);
                                    }
                                }
                            } else {
                                for cand in [physical_key.unwrap_or(key), key] {
                                    if rcx.rdp_pressed_keys.remove(&cand)
                                        || is_rdp_scancode_only_key(cand)
                                    {
                                        if let Some(sc) = egui_key_to_scancode(cand) {
                                            rdp.send_key_scancode(sc, false);
                                        }
                                        break;
                                    }
                                }
                            }
                        }
// === END: [2026-11-30] Обработка Cmd+C/X/V (Copy/Cut/Paste) и трансляция Cmd+<клавиша> -> Ctrl+<клавиша> в RDP ===
                        egui::Event::Text(txt) => {
                            if cur_mods.mac_cmd || cur_mods.ctrl || cur_mods.alt {
                                continue;
                            }
                            if frame_has_space_key && txt == " " {
                                continue;
                            }
                            for ch in txt.chars() {
                                if !ch.is_control() {
                                    rdp.send_unicode_char(ch);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
// === END: [2026-11-30] Устранение задваивания букв в RDP (разделение сканкодов и Event::Text) ===
        }

        // Плавающий тулбар в полноэкранном режиме (появляется поверх экрана при наведении на верхние 40px)
        if is_fs && show_toolbar {
            egui::Area::new(Id::unique("rdp_fs_toolbar"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::new(pane_rect.min.x, pane_rect.min.y))
                .show(rcx.ctx, |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(16, 20, 28, 235))
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_min_width(pane_rect.width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "● RDP: {}:{} ({} — выход)",
                                        profile.host, profile.port, rcx.rdp_fs_hotkey_label
                                    ))
                                    .color(Color32::from_rgb(74, 222, 128))
                                    .small(),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("⛶ Выйти").clicked() {
                                        *rcx.rdp_fullscreen = false;
                                        rcx.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                                    }
                                    if ui.small_button("🔄 Переподкл.").clicked() {
                                        *texture = None;
                                        rdp.reconnect(geom.width, geom.height, geom.scale_pct);
                                        did_manual_reconnect = true;
                                    }
                                    if ui
                                        .small_button(profile.rdp_quality.short_label())
                                        .on_hover_text(&quality_tip)
                                        .clicked()
                                    {
                                        profile.rdp_quality = profile.rdp_quality.next();
                                        rdp.profile.rdp_quality = profile.rdp_quality;
                                        let new_geom = compute_rdp_target_geometry(
                                            canvas_rect.width(),
                                            canvas_rect.height(),
                                            ppp,
                                            profile.rdp_quality,
                                        );
                                        rdp.force_resize_now(new_geom.width, new_geom.height, new_geom.scale_pct);
                                        *rcx.save_rdp_quality_req = Some((profile.id.clone(), profile.rdp_quality));
                                    }
                                    let stretch_label = if profile.rdp_stretch_to_fit {
                                        "↔ Заполнить"
                                    } else {
                                        "📐 Пропорции"
                                    };
                                    if ui.small_button(stretch_label).clicked() {
                                        profile.rdp_stretch_to_fit = !profile.rdp_stretch_to_fit;
                                        rdp.profile.rdp_stretch_to_fit = profile.rdp_stretch_to_fit;
                                        *rcx.save_rdp_stretch_req = Some((profile.id.clone(), profile.rdp_stretch_to_fit));
                                    }
                                    if ui.small_button("⌨ Ctrl+Shift+Esc").clicked() {
                                        rdp.send_ctrl_shift_esc();
                                    }
                                    if ui.small_button("⌨ Ctrl+Alt+Del").clicked() {
                                        rdp.send_ctrl_alt_del();
                                    }
                                });
                            });
                        });
                });
        }
    }
// === START: [2026-12-01] Сброс счётчика авто-реконнекта после ручного переподключения RDP ===
    if did_manual_reconnect {
        session.reset_auto_reconnect_state();
    }
// === END: [2026-12-01] Сброс счётчика авто-реконнекта после ручного переподключения RDP ===
}

pub(super) fn apply_rdp_credential(profile: &mut Profile, store: &ProfileStore) {
    if profile.protocol != ProtocolKind::Rdp {
        return;
    }
    let cred_id = profile.rdp_credential_id.as_deref().or_else(|| {
        if profile.username.trim().is_empty() {
            store.default_rdp_credential_id.as_deref()
        } else {
            None
        }
    });
    if let Some(cid) = cred_id {
        if let Some(cred) = store.saved_credentials.iter().find(|c| c.id == cid) {
            profile.username = cred.username.clone();
            profile.rdp_domain = cred.domain.clone();
            if let Some(pw) = crate::profile::load_vault_password(&vault_key_for_credential(cid)) {
                profile.session_password = Some(pw);
            }
        }
    }
}
// === START: [2026-11-30] Классификация служебных клавиш RDP (отправка сканкодом без дублирования Event::Text) ===
pub(crate) fn is_rdp_scancode_only_key(key: Key) -> bool {
    matches!(
        key,
        Key::Escape
            | Key::Backspace
            | Key::Tab
            | Key::Enter
            | Key::Space
            | Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
            | Key::Home
            | Key::ArrowUp
            | Key::PageUp
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::End
            | Key::ArrowDown
            | Key::PageDown
            | Key::Insert
            | Key::Delete
    )
}

#[cfg(test)]
mod tests {
    use super::is_rdp_scancode_only_key;
    use eframe::egui::Key;

    #[test]
    fn rdp_scancode_only_key_classification() {
        assert!(is_rdp_scancode_only_key(Key::Enter));
        assert!(is_rdp_scancode_only_key(Key::Space));
        assert!(is_rdp_scancode_only_key(Key::Backspace));
        assert!(is_rdp_scancode_only_key(Key::ArrowUp));
        assert!(is_rdp_scancode_only_key(Key::F5));

        assert!(!is_rdp_scancode_only_key(Key::A));
        assert!(!is_rdp_scancode_only_key(Key::Num1));
        assert!(!is_rdp_scancode_only_key(Key::Period));
        assert!(!is_rdp_scancode_only_key(Key::Minus));
    }
}
// === END: [2026-11-30] Классификация служебных клавиш RDP (отправка сканкодом без дублирования Event::Text) ===
// === END: [2026-11-30] Модуль RDP-панели с пропорциональной адаптацией 34"/HiDPI и переключением качества ===
