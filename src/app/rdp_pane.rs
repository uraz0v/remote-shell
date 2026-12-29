// === START: [2026-11-30] Модуль RDP-панели с пропорциональной адаптацией 34"/HiDPI и переключением качества ===
use super::hotkeys::is_rdp_reserved_app_hotkey;
use super::terminal_pane::PaneRenderCtx;
use crate::profile::{
    save_vault_password, vault_key_for_credential, vault_key_for_profile, Profile, ProfileStore,
    ProtocolKind,
};
use crate::rdp::{
    compute_rdp_target_geometry_with_mode, egui_key_to_scancode, launch_external_rdp,
    local_caps_lock_state, RdpStatus,
};
use crate::session::Session;
use eframe::egui::{self, Color32, FontId, Id, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};

// === START: [2026-12-15] Состояние компактной перетаскиваемой панели полноэкранного RDP ===
#[derive(Clone, Debug)]
struct RdpFsToolbarState {
    norm_x: f32,
    offset_y: f32,
    expanded: bool,
    pinned: bool,
    dragging: bool,
    last_rect: Option<Rect>,
}

impl Default for RdpFsToolbarState {
    fn default() -> Self {
        Self {
            norm_x: 0.5,
            offset_y: 0.0,
            expanded: false,
            pinned: false,
            dragging: false,
            last_rect: None,
        }
    }
}

pub(crate) fn compute_pixel_snapped_draw_rect(
    canvas_rect: Rect,
    fb_w: u16,
    fb_h: u16,
    ppp: f32,
    stretch_to_fit: bool,
) -> Rect {
    if stretch_to_fit || fb_w == 0 || fb_h == 0 {
        return canvas_rect;
    }
    let ppp = ppp.max(0.5);
    let c_min_x = (canvas_rect.min.x * ppp).round();
    let c_min_y = (canvas_rect.min.y * ppp).round();
    let c_w = (canvas_rect.width() * ppp).round().max(1.0);
    let c_h = (canvas_rect.height() * ppp).round().max(1.0);
    let fw = f32::from(fb_w);
    let fh = f32::from(fb_h);
    let scale = (c_w / fw).min(c_h / fh);
    let (dw_phys, dh_phys) = if (scale - 1.0).abs() < 0.015 && fw <= c_w + 2.0 && fh <= c_h + 2.0 {
        (fw, fh)
    } else {
        ((fw * scale).round().max(1.0), (fh * scale).round().max(1.0))
    };
    let x0_phys = c_min_x + ((c_w - dw_phys) * 0.5).round();
    let y0_phys = c_min_y + ((c_h - dh_phys) * 0.5).round();
    Rect::from_min_size(
        Pos2::new(x0_phys / ppp, y0_phys / ppp),
        Vec2::new(dw_phys / ppp, dh_phys / ppp),
    )
}
// === END: [2026-12-15] Состояние компактной перетаскиваемой панели полноэкранного RDP ===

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
// === START: [2026-12-15] Узкий триггер и состояние компактной перетаскиваемой панели в полноэкранном RDP ===
    let fs_state_id = Id::unique("rdp_fs_toolbar_state");
    let mut fs_state = if is_fs {
        rcx.ctx
            .data_mut(|d| d.get_temp::<RdpFsToolbarState>(fs_state_id))
            .unwrap_or_default()
    } else {
        RdpFsToolbarState::default()
    };
    let anchor_center_x = (pane_rect.min.x + pane_rect.width() * fs_state.norm_x)
        .clamp(pane_rect.min.x + 80.0, (pane_rect.max.x - 80.0).max(pane_rect.min.x + 80.0));
    let pointer_pos = rcx.ctx.input(|i| i.pointer.hover_pos());
    let in_top_center_trigger = is_fs
        && pointer_pos
            .map(|p| {
                p.y <= pane_rect.min.y + 6.0 && (p.x - anchor_center_x).abs() <= 110.0
            })
            .unwrap_or(false);
    if is_fs && in_top_center_trigger {
        fs_state.expanded = true;
    }
    if is_fs && fs_state.expanded && !fs_state.pinned && !fs_state.dragging {
        let still_over_bar = pointer_pos
            .and_then(|p| fs_state.last_rect.map(|r| r.expand(18.0).contains(p)))
            .unwrap_or(false);
        if !still_over_bar && !in_top_center_trigger {
            fs_state.expanded = false;
        }
    }
    let show_fs_expanded = is_fs && (fs_state.expanded || fs_state.pinned);
    let show_toolbar = !is_fs || show_fs_expanded;
// === END: [2026-12-15] Узкий триггер и состояние компактной перетаскиваемой панели в полноэкранном RDP ===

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
// === START: [2026-12-15] Флаги переключения чёткого текста и логического масштаба 1x на тулбаре RDP ===
    let mut toggle_sharp = false;
    let mut toggle_logical_scale = false;
// === END: [2026-12-15] Флаги переключения чёткого текста и логического масштаба 1x на тулбаре RDP ===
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
        let geom = compute_rdp_target_geometry_with_mode(
            canvas_rect.width(),
            canvas_rect.height(),
            ppp,
            profile.rdp_quality,
            profile.rdp_logical_scale,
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
// === START: [2026-12-15] Кнопки масштаба 1x/HiDPI и чёткого текста на тулбаре RDP ===
                            let scale_btn_label = if profile.rdp_logical_scale {
                                "🔍 1x"
                            } else {
                                "🔍 HiDPI"
                            };
                            if ui
                                .small_button(scale_btn_label)
                                .on_hover_text("Масштаб удалённого рабочего стола: 1x (как в Windows App — крупнее на Linux) / HiDPI")
                                .clicked()
                            {
                                toggle_logical_scale = true;
                            }
                            let sharp_btn = if profile.rdp_sharp_text {
                                egui::Button::new(RichText::new("🔤 Чёткий").color(Color32::from_rgb(74, 222, 128)))
                            } else {
                                egui::Button::new("🔤 Чёткий")
                            };
                            if ui
                                .add(sharp_btn.small())
                                .on_hover_text("Чёткий текст (RemoteFX Progressive без сжатия цвета H.264 4:2:0 — рекомендуется для Linux RDP)")
                                .clicked()
                            {
                                toggle_sharp = true;
                            }
// === END: [2026-12-15] Кнопки масштаба 1x/HiDPI и чёткого текста на тулбаре RDP ===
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
            let new_geom = compute_rdp_target_geometry_with_mode(
                canvas_rect.width(),
                canvas_rect.height(),
                ppp,
                profile.rdp_quality,
                profile.rdp_logical_scale,
            );
            rdp.force_resize_now(new_geom.width, new_geom.height, new_geom.scale_pct);
            *rcx.save_rdp_quality_req = Some((profile.id.clone(), profile.rdp_quality));
        }
// === START: [2026-12-15] Обработка переключения масштаба 1x/HiDPI и чёткого текста на тулбаре RDP ===
        if toggle_logical_scale {
            profile.rdp_logical_scale = !profile.rdp_logical_scale;
            rdp.profile.rdp_logical_scale = profile.rdp_logical_scale;
            let new_geom = compute_rdp_target_geometry_with_mode(
                canvas_rect.width(),
                canvas_rect.height(),
                ppp,
                profile.rdp_quality,
                profile.rdp_logical_scale,
            );
            rdp.force_resize_now(new_geom.width, new_geom.height, new_geom.scale_pct);
            *rcx.save_rdp_logical_scale_req = Some((profile.id.clone(), profile.rdp_logical_scale));
        }
        if toggle_sharp {
            profile.rdp_sharp_text = !profile.rdp_sharp_text;
            rdp.profile.rdp_sharp_text = profile.rdp_sharp_text;
            *rcx.save_rdp_sharp_req = Some((profile.id.clone(), profile.rdp_sharp_text));
            *texture = None;
            rdp.reconnect(geom.width, geom.height, geom.scale_pct);
            did_manual_reconnect = true;
        }
// === END: [2026-12-15] Обработка переключения масштаба 1x/HiDPI и чёткого текста на тулбаре RDP ===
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

        if status == RdpStatus::Connected && !toggle_quality && !toggle_logical_scale && !did_manual_reconnect {
            rdp.request_resize(geom.width, geom.height, geom.scale_pct);
        }
        rdp.tick(is_active && !rcx.modal_open);

        let draw_rect = compute_pixel_snapped_draw_rect(canvas_rect, fb_w, fb_h, ppp, stretch_to_fit);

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
                    profile.username = user_buf.clone();
                    profile.session_password = (!pass_buf.is_empty()).then(|| pass_buf.clone());
                    let updated_prof = profile.clone();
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
                                    && ui.button("× Отмена").clicked()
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

// === START: [2026-12-15] Сохранение focus_lock_filter при клике по RDP-холсту ===
            if response.clicked() || response.drag_started() || response.secondary_clicked() {
                *rcx.focus_pane = Some(pane_idx);
                rcx.ctx.memory_mut(|m| super::lock_terminal_focus(m, rcx.term_id));
            }
// === END: [2026-12-15] Сохранение focus_lock_filter при клике по RDP-холсту ===
            let map_pos = |pos: Pos2| -> (u16, u16) {
                let nx = ((pos.x - draw_rect.min.x) / draw_rect.width().max(1.0)).clamp(0.0, 1.0);
                let ny = ((pos.y - draw_rect.min.y) / draw_rect.height().max(1.0)).clamp(0.0, 1.0);
                let rx = (nx * (fb_w as f32)).round().clamp(0.0, (fb_w - 1) as f32) as u16;
                let ry = (ny * (fb_h as f32)).round().clamp(0.0, (fb_h - 1) as f32) as u16;
                (rx, ry)
            };

            if response.hovered() {
                if let Some(pos) = rcx.ctx.input(|i| i.pointer.hover_pos()) {
// === START: [2026-12-15] Точный hit-test компактной полноэкранной панели RDP ===
                    let over_fs_toolbar = is_fs
                        && (fs_state.dragging
                            || fs_state
                                .last_rect
                                .is_some_and(|r| r.expand(2.0).contains(pos)));
// === END: [2026-12-15] Точный hit-test компактной полноэкранной панели RDP ===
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
// === START: [2026-12-15] Точный hit-test кликов по компактной полноэкранной панели RDP ===
                let over_fs_toolbar = is_fs
                    && (fs_state.dragging
                        || fs_state
                            .last_rect
                            .is_some_and(|r| r.expand(2.0).contains(pos)));
// === END: [2026-12-15] Точный hit-test кликов по компактной полноэкранной панели RDP ===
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
// === START: [2026-12-15] Синхронизация CapsLock по системному индикатору macOS (долгое нажатие 0x3A) ===
                if let Some(cur_caps) = local_caps_lock_state() {
                    let win_focused = rcx.ctx.input(|i| i.focused);
                    if !win_focused {
                        *rcx.rdp_last_caps_lock = Some(cur_caps);
                    } else if let Some(prev_caps) = *rcx.rdp_last_caps_lock {
                        if prev_caps != cur_caps {
                            rdp.send_scancode_tap(ironrdp_input::Scancode::from_u16(0x3A));
                            *rcx.rdp_last_caps_lock = Some(cur_caps);
                        }
                    } else {
                        *rcx.rdp_last_caps_lock = Some(cur_caps);
                    }
                }
// === END: [2026-12-15] Синхронизация CapsLock по системному индикатору macOS (долгое нажатие 0x3A) ===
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
// === START: [2026-12-15] Единый ввод физическими сканкодами в RDP с попарным подавлением Event::Text ===
                let mut suppress_paired_text = false;
                #[cfg(target_os = "android")]
                if crate::android_escape_this_frame() {
                    crate::consume_android_escape_frame();
                    let esc_sc = ironrdp_input::Scancode::from_u16(0x01);
                    rdp.send_key_scancode(esc_sc, true);
                    rdp.send_key_scancode(esc_sc, false);
                }
                for ev in events {
                    match ev {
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
                            suppress_paired_text = false;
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
                                suppress_paired_text = true;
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
                                            suppress_paired_text = true;
                                            continue;
                                        }
                                    }
                                }
                                let phys_key = physical_key.unwrap_or(key);
                                if let Some(sc) = egui_key_to_scancode(phys_key) {
                                    rcx.rdp_pressed_keys.insert(phys_key);
                                    rdp.send_key_scancode(sc, true);
                                    suppress_paired_text = true;
                                }
                            } else {
                                for cand in [physical_key.unwrap_or(key), key] {
                                    if rcx.rdp_pressed_keys.remove(&cand)
                                        || egui_key_to_scancode(cand).is_some()
                                    {
                                        if let Some(sc) = egui_key_to_scancode(cand) {
                                            rdp.send_key_scancode(sc, false);
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        egui::Event::Text(txt) => {
                            if suppress_paired_text {
                                suppress_paired_text = false;
                                continue;
                            }
                            if cur_mods.mac_cmd || cur_mods.ctrl || cur_mods.alt {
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
// === END: [2026-12-15] Единый ввод физическими сканкодами в RDP с попарным подавлением Event::Text ===
            }
// === END: [2026-11-30] Устранение задваивания букв в RDP (разделение сканкодов и Event::Text) ===
        }

// === START: [2026-12-15] Компактная перетаскиваемая панель и язычок в полноэкранном режиме RDP ===
        if is_fs {
            if show_fs_expanded {
                let est_w = fs_state
                    .last_rect
                    .map(|r| r.width())
                    .unwrap_or(620.0)
                    .min(pane_rect.width() - 16.0);
                let pos_x = (anchor_center_x - est_w * 0.5)
                    .clamp(pane_rect.min.x + 8.0, (pane_rect.max.x - est_w - 8.0).max(pane_rect.min.x + 8.0));
                let pos_y = (pane_rect.min.y + fs_state.offset_y)
                    .clamp(pane_rect.min.y, (pane_rect.max.y - 36.0).max(pane_rect.min.y));
                let area_resp = egui::Area::new(Id::unique("rdp_fs_toolbar"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(Pos2::new(pos_x, pos_y))
                    .show(rcx.ctx, |ui| {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(16, 20, 28, 238))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 70, 94)))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let drag_resp = ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("::")
                                                    .color(Color32::from_rgb(148, 163, 184))
                                                    .strong(),
                                            )
                                            .sense(Sense::drag()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::Grab)
                                        .on_hover_text("Перетащить панель");
                                    if drag_resp.dragged() {
                                        fs_state.dragging = true;
                                        let delta = drag_resp.drag_delta();
                                        let new_cx = anchor_center_x + delta.x;
                                        fs_state.norm_x = ((new_cx - pane_rect.min.x) / pane_rect.width().max(1.0))
                                            .clamp(0.05, 0.95);
                                        fs_state.offset_y = (fs_state.offset_y + delta.y)
                                            .clamp(0.0, (pane_rect.height() - 36.0).max(0.0));
                                    } else if drag_resp.drag_stopped() {
                                        fs_state.dragging = false;
                                    }
                                    ui.label(
                                        RichText::new(format!("● {}", profile.host))
                                            .color(Color32::from_rgb(74, 222, 128))
                                            .small(),
                                    )
                                    .on_hover_text(format!(
                                        "RDP: {}:{} ({} — выход из полного экрана)",
                                        profile.host, profile.port, rcx.rdp_fs_hotkey_label
                                    ));
                                    if ui.small_button("CAD").on_hover_text("Ctrl+Alt+Del").clicked() {
                                        rdp.send_ctrl_alt_del();
                                    }
                                    if ui.small_button("CSE").on_hover_text("Ctrl+Shift+Esc").clicked() {
                                        rdp.send_ctrl_shift_esc();
                                    }
                                    let stretch_label = if profile.rdp_stretch_to_fit { "↔" } else { "📐" };
                                    if ui
                                        .small_button(stretch_label)
                                        .on_hover_text("Пропорции / Заполнить")
                                        .clicked()
                                    {
                                        profile.rdp_stretch_to_fit = !profile.rdp_stretch_to_fit;
                                        rdp.profile.rdp_stretch_to_fit = profile.rdp_stretch_to_fit;
                                        *rcx.save_rdp_stretch_req = Some((profile.id.clone(), profile.rdp_stretch_to_fit));
                                    }
                                    let scale_btn_label = if profile.rdp_logical_scale { "🔍 1x" } else { "🔍 HiDPI" };
                                    if ui
                                        .small_button(scale_btn_label)
                                        .on_hover_text("Масштаб удалённого рабочего стола: 1x / HiDPI")
                                        .clicked()
                                    {
                                        profile.rdp_logical_scale = !profile.rdp_logical_scale;
                                        rdp.profile.rdp_logical_scale = profile.rdp_logical_scale;
                                        let new_geom = compute_rdp_target_geometry_with_mode(
                                            canvas_rect.width(),
                                            canvas_rect.height(),
                                            ppp,
                                            profile.rdp_quality,
                                            profile.rdp_logical_scale,
                                        );
                                        rdp.force_resize_now(new_geom.width, new_geom.height, new_geom.scale_pct);
                                        *rcx.save_rdp_logical_scale_req = Some((profile.id.clone(), profile.rdp_logical_scale));
                                    }
                                    let sharp_btn = if profile.rdp_sharp_text {
                                        egui::Button::new(RichText::new("🔤").color(Color32::from_rgb(74, 222, 128)))
                                    } else {
                                        egui::Button::new("🔤")
                                    };
                                    if ui
                                        .add(sharp_btn.small())
                                        .on_hover_text("Чёткий текст (RemoteFX Progressive без H.264 4:2:0)")
                                        .clicked()
                                    {
                                        profile.rdp_sharp_text = !profile.rdp_sharp_text;
                                        rdp.profile.rdp_sharp_text = profile.rdp_sharp_text;
                                        *rcx.save_rdp_sharp_req = Some((profile.id.clone(), profile.rdp_sharp_text));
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
                                        let new_geom = compute_rdp_target_geometry_with_mode(
                                            canvas_rect.width(),
                                            canvas_rect.height(),
                                            ppp,
                                            profile.rdp_quality,
                                            profile.rdp_logical_scale,
                                        );
                                        rdp.force_resize_now(new_geom.width, new_geom.height, new_geom.scale_pct);
                                        *rcx.save_rdp_quality_req = Some((profile.id.clone(), profile.rdp_quality));
                                    }
                                    if ui.small_button("🔄").on_hover_text("Переподключить RDP").clicked() {
                                        *texture = None;
                                        rdp.reconnect(geom.width, geom.height, geom.scale_pct);
                                        did_manual_reconnect = true;
                                    }
                                    let pin_btn = if fs_state.pinned {
                                        egui::Button::new(RichText::new("📌").color(Color32::from_rgb(56, 189, 248)))
                                    } else {
                                        egui::Button::new("📌")
                                    };
                                    if ui
                                        .add(pin_btn.small())
                                        .on_hover_text("Закрепить / открепить панель")
                                        .clicked()
                                    {
                                        fs_state.pinned = !fs_state.pinned;
                                        fs_state.expanded = fs_state.pinned;
                                    }
                                    if ui.small_button("⛶ Выйти").clicked() {
                                        *rcx.rdp_fullscreen = false;
                                        rcx.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                                    }
                                });
                            });
                    });
                fs_state.last_rect = Some(area_resp.response.rect);
            } else {
                let tab_w = 76.0_f32;
                let tab_x = (anchor_center_x - tab_w * 0.5)
                    .clamp(pane_rect.min.x + 8.0, (pane_rect.max.x - tab_w - 8.0).max(pane_rect.min.x + 8.0));
                let tab_y = pane_rect.min.y + fs_state.offset_y.min(4.0);
                let tab_resp = egui::Area::new(Id::unique("rdp_fs_tab"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(Pos2::new(tab_x, tab_y))
                    .show(rcx.ctx, |ui| {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(16, 20, 28, 155))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 70, 94)))
                            .corner_radius(egui::CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: 6,
                                se: 6,
                            })
                            .inner_margin(egui::Margin::symmetric(8, 1))
                            .show(ui, |ui| {
                                let resp = ui.add(
                                    egui::Label::new(
                                        RichText::new(":: ▾ RDP")
                                            .small()
                                            .color(Color32::from_rgb(203, 213, 225)),
                                    )
                                    .sense(Sense::click_and_drag()),
                                );
                                if resp.dragged() {
                                    fs_state.dragging = true;
                                    let delta = resp.drag_delta();
                                    let new_cx = anchor_center_x + delta.x;
                                    fs_state.norm_x = ((new_cx - pane_rect.min.x) / pane_rect.width().max(1.0))
                                        .clamp(0.05, 0.95);
                                } else if resp.drag_stopped() {
                                    fs_state.dragging = false;
                                }
                                if resp.clicked() {
                                    fs_state.expanded = true;
                                }
                            });
                    });
                fs_state.last_rect = Some(tab_resp.response.rect);
            }
            rcx.ctx.data_mut(|d| d.insert_temp(fs_state_id, fs_state));
        }
// === END: [2026-12-15] Компактная перетаскиваемая панель и язычок в полноэкранном режиме RDP ===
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
#[cfg_attr(not(test), allow(dead_code))]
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
    use super::{compute_pixel_snapped_draw_rect, is_rdp_scancode_only_key};
    use crate::rdp::{
        circumscribe_aspect_locked_size, compute_rdp_target_geometry_with_mode,
        egui_key_to_scancode,
    };
    use crate::profile::{Profile, RdpQuality};
    use eframe::egui::{Key, Pos2, Rect, Vec2};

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

// === START: [2026-12-15] Unit-тесты сканкодов CapsLock, pixel-snap, aspect-locked PipeWire и совместимости Profile ===
    #[test]
    fn rdp_scancode_includes_capslock_and_locks() {
        assert_eq!(egui_key_to_scancode(Key::CapsLock).map(|s| s.as_u16()), Some(0x3A));
        assert_eq!(egui_key_to_scancode(Key::NumLock).map(|s| s.as_u16()), Some(0x45));
        assert_eq!(egui_key_to_scancode(Key::F).map(|s| s.as_u16()), Some(0x21));
    }

    #[test]
    fn circumscribe_aspect_locked_size_handles_windows_and_krdp() {
        // Windows RDP: сервер возвращает точно запрошенный размер -> None
        assert_eq!(
            circumscribe_aspect_locked_size((2880, 1620), (2880, 1620), RdpQuality::Balanced),
            None
        );
        // Linux KRdp (16:10 eDP-1): сжал ширину под высоту 1620 -> расширяем высоту до 1800
        assert_eq!(
            circumscribe_aspect_locked_size((2880, 1620), (2592, 1620), RdpQuality::Balanced),
            Some((2880, 1800))
        );
        // Linux KRdp (16:10 eDP-1): сжал высоту под ширину 2560 -> расширяем ширину до 2880
        assert_eq!(
            circumscribe_aspect_locked_size((2560, 1800), (2560, 1600), RdpQuality::Balanced),
            Some((2880, 1800))
        );
    }

    #[test]
    fn pixel_snapped_draw_rect_aligns_1_to_1_on_retina() {
        let canvas = Rect::from_min_size(Pos2::new(0.5, 26.5), Vec2::new(1440.0, 900.0));
        let r = compute_pixel_snapped_draw_rect(canvas, 2880, 1800, 2.0, false);
        assert_eq!((r.width() * 2.0).round() as u16, 2880);
        assert_eq!((r.height() * 2.0).round() as u16, 1800);
        assert!((r.min.x * 2.0).fract().abs() < 1e-4);
        assert!((r.min.y * 2.0).fract().abs() < 1e-4);
    }

    #[test]
    fn logical_scale_1x_geometry_and_profile_compat() {
        let g = compute_rdp_target_geometry_with_mode(1440.0, 900.0, 2.0, RdpQuality::Balanced, true);
        assert_eq!((g.width, g.height, g.scale_pct), (1440, 900, 100));

        let legacy_json = r#"{"id":"1","name":"win","host":"1.2.3.4","port":3389,"username":"u","auth_type":"Password","cisco_mode":false,"paste_line_delay_ms":0,"term_type":"xterm-256color"}"#;
        let prof: Profile = serde_json::from_str(legacy_json).unwrap();
        assert!(!prof.rdp_sharp_text);
        assert!(!prof.rdp_logical_scale);
    }
// === END: [2026-12-15] Unit-тесты сканкодов CapsLock, pixel-snap, aspect-locked PipeWire и совместимости Profile ===
}
// === END: [2026-11-30] Классификация служебных клавиш RDP (отправка сканкодом без дублирования Event::Text) ===
// === END: [2026-11-30] Модуль RDP-панели с пропорциональной адаптацией 34"/HiDPI и переключением качества ===
