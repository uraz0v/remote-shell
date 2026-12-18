// === START: [2026-12-18] Панель доп. клавиш Android (скрытый скроллбар, 2-колоночная сетка и кастомайзер Termius-style) ===
use super::SshApp;
use crate::profile::{default_extra_key_groups, ExtraKeyAction, ExtraKeyButton, ExtraKeyGroup};
use eframe::egui::{self, Color32, Key, RichText, Vec2};

#[cfg(target_os = "android")]
fn push_vkey(app: &mut SshApp, ctx: &egui::Context, key: Key) {
    app.push_virtual_key(key, ctx);
}

#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
fn push_vkey(_app: &mut SshApp, _ctx: &egui::Context, _key: Key) {}

#[cfg(target_os = "android")]
fn push_vtext(app: &mut SshApp, ctx: &egui::Context, text: &str) {
    app.push_virtual_text(text, ctx);
}

#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
fn push_vtext(_app: &mut SshApp, _ctx: &egui::Context, _text: &str) {}

#[allow(dead_code)]
fn parse_virtual_key(name: &str) -> Option<Key> {
    match name {
        "Escape" => Some(Key::Escape),
        "Tab" => Some(Key::Tab),
        "ArrowUp" => Some(Key::ArrowUp),
        "ArrowDown" => Some(Key::ArrowDown),
        "ArrowLeft" => Some(Key::ArrowLeft),
        "ArrowRight" => Some(Key::ArrowRight),
        "Home" => Some(Key::Home),
        "End" => Some(Key::End),
        "PageUp" => Some(Key::PageUp),
        "PageDown" => Some(Key::PageDown),
        "Insert" => Some(Key::Insert),
        "Delete" => Some(Key::Delete),
        "F1" => Some(Key::F1),
        "F2" => Some(Key::F2),
        "F3" => Some(Key::F3),
        "F4" => Some(Key::F4),
        "F5" => Some(Key::F5),
        "F6" => Some(Key::F6),
        "F7" => Some(Key::F7),
        "F8" => Some(Key::F8),
        "F9" => Some(Key::F9),
        "F10" => Some(Key::F10),
        "F11" => Some(Key::F11),
        "F12" => Some(Key::F12),
        _ => None,
    }
}

#[allow(dead_code)]
fn trigger_extra_key(app: &mut SshApp, ctx: &egui::Context, action: &ExtraKeyAction) {
    match action {
        ExtraKeyAction::ModifierCtrl => {
            app.vmod_ctrl = !app.vmod_ctrl;
        }
        ExtraKeyAction::ModifierAlt => {
            app.vmod_alt = !app.vmod_alt;
        }
        ExtraKeyAction::ModifierShift => {
            app.vmod_shift = !app.vmod_shift;
        }
        ExtraKeyAction::ModifierSuper => {
            app.vmod_cmd = !app.vmod_cmd;
        }
        ExtraKeyAction::VirtualKey(name) => {
            if let Some(k) = parse_virtual_key(name) {
                push_vkey(app, ctx, k);
            }
        }
        ExtraKeyAction::SendSequence(seq) => {
            if let Some(tab) = app.tabs.get_mut(app.active_tab_index) {
                tab.send_input_targets(seq.as_bytes());
            } else {
                push_vtext(app, ctx, seq);
            }
        }
        ExtraKeyAction::SpecialAction(act) => match act.as_str() {
            "autocomplete" => {
                app.autocomplete_ui.force_open = true;
            }
            "paste" => {
                #[allow(unused_mut)]
                let mut pasted: Option<String> = None;
                #[cfg(target_os = "android")]
                if let Some(s) = crate::android_clipboard_get() {
                    if !s.is_empty() {
                        pasted = Some(s);
                    }
                }
                if let Some(text) = pasted {
                    if let Some(tab) = app.tabs.get_mut(app.active_tab_index) {
                        tab.send_paste_targets(&text);
                    }
                }
            }
            "sftp" => {
                if let Some(tab) = app.tabs.get_mut(app.active_tab_index) {
                    if let Some(sess) = tab.active_session_mut() {
                        if sess.is_ssh() {
                            sess.sftp_open = !sess.sftp_open;
                            if sess.sftp_open {
                                app.sftp_panel_gen = app.sftp_panel_gen.wrapping_add(1);
                                app.sftp_last_sig = (String::new(), 0);
                                sess.open_sftp_at_terminal_cwd();
                            }
                        }
                    }
                }
            }
            "quick_connect" => {
                app.pending_split = None;
                app.open_quick_connect();
            }
            "toggle_keyboard" => {
                #[cfg(target_os = "android")]
                crate::android_toggle_soft_keyboard();
            }
            _ => {}
        },
    }
}

#[allow(dead_code)]
fn is_modifier_armed(app: &SshApp, action: &ExtraKeyAction) -> bool {
    match action {
        ExtraKeyAction::ModifierCtrl => app.vmod_ctrl,
        ExtraKeyAction::ModifierAlt => app.vmod_alt,
        ExtraKeyAction::ModifierShift => app.vmod_shift,
        ExtraKeyAction::ModifierSuper => app.vmod_cmd,
        _ => false,
    }
}

#[allow(dead_code)]
fn render_extra_key_button(
    app: &mut SshApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    btn: &ExtraKeyButton,
    min_w: f32,
    min_h: f32,
) {
    let armed = is_modifier_armed(app, &btn.action);
    let fill = if armed {
        Color32::from_rgb(37, 99, 235)
    } else {
        Color32::from_rgb(34, 40, 52)
    };
    let text_color = if armed {
        Color32::WHITE
    } else {
        Color32::from_rgb(226, 232, 240)
    };
    let resp = ui.add_sized(
        Vec2::new(min_w, min_h),
        egui::Button::new(RichText::new(&btn.label).size(13.0).color(text_color)).fill(fill),
    );
    if resp.clicked() {
        trigger_extra_key(app, ctx, &btn.action);
    }
}

#[allow(dead_code)]
pub(super) fn render_android_extra_keys_bar(
    app: &mut SshApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
) {
    #[cfg(target_os = "android")]
    let should_show = crate::android_show_extra_keys()
        || app.profile_store.android_always_show_extra_keys
        || app.android_extra_keys_expanded;
    #[cfg(not(target_os = "android"))]
    let should_show = app.android_extra_keys_expanded;

    if !should_show {
        return;
    }

    let groups = app.profile_store.extra_key_groups.clone();

    if app.android_extra_keys_expanded {
        // Развёрнутая 2-колоночная сетка в стиле Termius
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("⌨ Панель клавиш")
                    .strong()
                    .color(Color32::from_rgb(203, 213, 225)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("⌨ Скрыть")
                    .on_hover_text("Вернуться к обычной клавиатуре")
                    .clicked()
                {
                    app.android_extra_keys_expanded = false;
                    #[cfg(target_os = "android")]
                    crate::android_show_soft_keyboard();
                }
                if ui.button("⚙ Настроить").clicked() {
                    app.show_extra_keys_customizer = true;
                }
            });
        });
        ui.separator();

        let col_w = ((ui.available_width() - 12.0) / 2.0).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("android_extra_keys_grid_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_height(260.0)
            .show(ui, |ui| {
                egui::Grid::new("android_extra_keys_grid")
                    .num_columns(2)
                    .spacing(Vec2::new(8.0, 8.0))
                    .show(ui, |ui| {
                        for (idx, group) in groups.iter().enumerate() {
                            egui::Frame::NONE
                                .fill(Color32::from_rgb(22, 26, 35))
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_min_width(col_w - 12.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for btn in &group.buttons {
                                            render_extra_key_button(app, ctx, ui, btn, 34.0, 32.0);
                                        }
                                    });
                                });
                            if idx % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
            });
        return;
    }

    // Компактная горизонтальная строка без визуального скроллбара
    ui.horizontal(|ui| {
        let strip_w = (ui.available_width() - 44.0).max(120.0);
        egui::ScrollArea::horizontal()
            .id_salt("android_extra_keys_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_width(strip_w)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for group in &groups {
                        for btn in &group.buttons {
                            render_extra_key_button(app, ctx, ui, btn, 32.0, 30.0);
                        }
                        ui.add_space(4.0);
                    }
                });
            });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_sized(Vec2::new(34.0, 30.0), egui::Button::new("⊞"))
                .on_hover_text("Развернуть сетку клавиш")
                .clicked()
            {
                app.android_extra_keys_expanded = true;
                #[cfg(target_os = "android")]
                crate::android_hide_soft_keyboard();
            }
        });
    });
}

pub(super) fn render_extra_keys_customizer_modal(app: &mut SshApp, ctx: &egui::Context) {
    if !app.show_extra_keys_customizer {
        return;
    }

    let mut open = app.show_extra_keys_customizer;
    let win_w = (ctx.content_rect().width() - 24.0).clamp(260.0, 520.0);
    egui::Window::new("⌨ Настройка панели клавиш")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(win_w)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Переупорядочивайте группы и редактируйте состав кнопок.")
                        .small()
                        .color(Color32::from_rgb(160, 170, 188)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("↺ Сбросить").clicked() {
                        app.profile_store.extra_key_groups = default_extra_key_groups();
                        let _ = app.profile_store.save();
                    }
                });
            });
            ui.separator();

            let mut changed = false;
            let mut move_up: Option<usize> = None;
            let mut move_down: Option<usize> = None;
            let mut delete_group: Option<usize> = None;
            let mut delete_btn: Option<(usize, usize)> = None;
            let mut add_btn_to_group: Option<usize> = None;

            let total_groups = app.profile_store.extra_key_groups.len();
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for (g_idx, group) in app.profile_store.extra_key_groups.iter().enumerate() {
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(24, 28, 38))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui.small_button("🗑").clicked() {
                                        delete_group = Some(g_idx);
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        for (b_idx, btn) in group.buttons.iter().enumerate() {
                                            if ui
                                                .small_button(format!("{} ×", btn.label))
                                                .on_hover_text("Удалить кнопку")
                                                .clicked()
                                            {
                                                delete_btn = Some((g_idx, b_idx));
                                            }
                                        }
                                        if ui.small_button("➕").on_hover_text("Добавить кнопку в группу").clicked() {
                                            add_btn_to_group = Some(g_idx);
                                        }
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if g_idx + 1 < total_groups && ui.small_button("▼").clicked() {
                                            move_down = Some(g_idx);
                                        }
                                        if g_idx > 0 && ui.small_button("▲").clicked() {
                                            move_up = Some(g_idx);
                                        }
                                    });
                                });
                            });
                        ui.add_space(4.0);
                    }
                });

            if let Some(idx) = move_up {
                app.profile_store.extra_key_groups.swap(idx, idx - 1);
                changed = true;
            }
            if let Some(idx) = move_down {
                app.profile_store.extra_key_groups.swap(idx, idx + 1);
                changed = true;
            }
            if let Some(idx) = delete_group {
                app.profile_store.extra_key_groups.remove(idx);
                changed = true;
            }
            if let Some((g_idx, b_idx)) = delete_btn {
                if let Some(g) = app.profile_store.extra_key_groups.get_mut(g_idx) {
                    if b_idx < g.buttons.len() {
                        g.buttons.remove(b_idx);
                        changed = true;
                    }
                }
            }
            if let Some(g_idx) = add_btn_to_group {
                let lbl = if app.extra_keys_new_btn_label.trim().is_empty() {
                    "|".to_string()
                } else {
                    app.extra_keys_new_btn_label.trim().to_string()
                };
                let seq = if app.extra_keys_new_btn_text.is_empty() {
                    lbl.clone()
                } else {
                    app.extra_keys_new_btn_text.clone()
                };
                if let Some(g) = app.profile_store.extra_key_groups.get_mut(g_idx) {
                    g.buttons.push(ExtraKeyButton {
                        label: lbl,
                        action: ExtraKeyAction::SendSequence(seq),
                    });
                    changed = true;
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Новая кнопка:");
                ui.add(
                    egui::TextEdit::singleline(&mut app.extra_keys_new_btn_label)
                        .desired_width(80.0)
                        .hint_text("Подпись"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.extra_keys_new_btn_text)
                        .desired_width(110.0)
                        .hint_text("Текст/посл."),
                );
                if ui.button("➕ Добавить группу").clicked() {
                    let id = format!("g_custom_{}", app.profile_store.extra_key_groups.len() + 1);
                    let lbl = if app.extra_keys_new_btn_label.trim().is_empty() {
                        "|".to_string()
                    } else {
                        app.extra_keys_new_btn_label.trim().to_string()
                    };
                    let seq = if app.extra_keys_new_btn_text.is_empty() {
                        lbl.clone()
                    } else {
                        app.extra_keys_new_btn_text.clone()
                    };
                    app.profile_store.extra_key_groups.push(ExtraKeyGroup {
                        id,
                        buttons: vec![ExtraKeyButton {
                            label: lbl,
                            action: ExtraKeyAction::SendSequence(seq),
                        }],
                    });
                    changed = true;
                }
            });

            if changed {
                let _ = app.profile_store.save();
            }
        });

    app.show_extra_keys_customizer = open;
}
// === END: [2026-12-18] Панель доп. клавиш Android (скрытый скроллбар, 2-колоночная сетка и кастомайзер Termius-style) ===
