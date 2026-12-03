// === START: [2026-11-30] Модуль окна настроек и редактора профилей (выделен из app.rs) ===
use super::hotkeys::{escape_pressed, is_escape_key, key_to_str};
use super::{KeyPickerTarget, ProfileFilter, SettingsTab, SshApp};
use crate::profile::{
    delete_vault_password, import_ssh_key_content, load_vault_password, save_vault_password,
    uuid_simple, vault_key_for_credential, vault_key_for_profile, AuthType, DefaultSshKeyMode,
    HighlightSettings, HotkeyBinding, HotkeySettings, PrimaryHotkeyModifier, Profile,
    ProtocolKind, RdpQuality, SavedCredential,
// === START: [2026-11-30] Импорт TimestampMode для настройки меток времени ===
    TerminalTheme, TimestampMode,
// === END: [2026-11-30] Импорт TimestampMode для настройки меток времени ===
};
#[cfg(target_os = "android")]
use crate::profile::AndroidFKeyModifier;
#[cfg(not(target_os = "android"))]
use crate::profile::{discover_ssh_key_files, RdpSharedFolder};
use crate::terminal::set_global_scrollback;
use eframe::egui::{self, Color32, RichText, Vec2};

impl SshApp {
    pub(super) fn open_profile_editor(&mut self, profile: Profile) {
        self.editing_port_str = profile.port.to_string();
        self.editing_delay_str = profile.paste_line_delay_ms.to_string();
        self.editing_rdp_width_str = profile.rdp_width.to_string();
        self.editing_rdp_height_str = profile.rdp_height.to_string();
        self.editing_password_str =
            load_vault_password(&vault_key_for_profile(&profile)).unwrap_or_default();
        self.editing_key_path = match &profile.auth_type {
            AuthType::KeyFile(p) => p.clone(),
            _ => String::new(),
        };
        self.editing_profile = Some(profile);
    }

    pub(super) fn render_settings_modal(&mut self, ctx: &egui::Context) {
        let esc_pressed = ctx.input(escape_pressed);
        if esc_pressed
            && self.editing_profile.is_none()
            && self.capturing_hotkey.is_none()
            && (cfg!(target_os = "android") || self.key_picker_target.is_none())
            && self.key_paste_target.is_none()
        {
            #[cfg(target_os = "android")]
            crate::consume_android_escape_frame();
            self.show_settings_modal = false;
            self.suppress_terminal_input_frames = 2;
            return;
        }

        let mut open_flag = self.show_settings_modal;
        let mut connect_prof: Option<Profile> = None;
        let mut edit_prof: Option<Profile> = None;
        let mut delete_id: Option<String> = None;
        let mut save_now = false;
        let mut save_dirty = false;

// === START: [2026-12-04] Позиционирование окна настроек строго ниже верхней панели и адаптация ширины/скролла ===
        let screen = ctx.content_rect();
        let top_y = (self.top_bar_bottom_y + 4.0).max(screen.min.y + 40.0);
        let avail_h = (screen.max.y - top_y - 8.0).max(200.0);
        let avail_w = (screen.width() - 16.0).max(320.0);
        let win_w = avail_w.min(840.0);
        let min_w = avail_w.min(780.0);
        let win_h = avail_h.min(580.0);
        let safe_rect = egui::Rect::from_min_max(
            egui::Pos2::new(screen.min.x + 6.0, top_y),
            egui::Pos2::new(screen.max.x - 6.0, screen.max.y - 6.0),
        );
        let max_scroll_h = (avail_h - 210.0).max(140.0);
        let body_scroll_h = (avail_h - 105.0).max(150.0);

        egui::Window::new("⚙ Настройки и профили")
            .open(&mut open_flag)
            .resizable(true)
            .constrain_to(safe_rect)
            .default_pos([
                screen.min.x + ((screen.width() - win_w) * 0.5).max(6.0),
                top_y + 2.0,
            ])
            .default_size([win_w, win_h])
            .min_width(min_w)
            .max_width(avail_w.min(960.0))
            .max_height(avail_h)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
// === END: [2026-12-04] Позиционирование окна настроек строго ниже верхней панели и адаптация ширины/скролла ===
                    if ui
                        .selectable_label(
                            self.settings_tab == SettingsTab::Appearance,
                            "🎨 Внешний вид и уведомления",
                        )
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Appearance;
                    }
                    if ui
                        .selectable_label(
                            self.settings_tab == SettingsTab::Highlight,
                            "💡 Подсветка",
                        )
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Highlight;
                    }
                    if ui
                        .selectable_label(
                            self.settings_tab == SettingsTab::Hotkeys,
                            "⌨ Хоткеи",
                        )
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Hotkeys;
                    }
                    if ui
                        .selectable_label(
                            self.settings_tab == SettingsTab::Profiles,
                            "🌐 Профили подключений",
                        )
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Profiles;
                    }
                    if ui
                        .selectable_label(
                            self.settings_tab == SettingsTab::Credentials,
                            "🔑 Учётные записи",
                        )
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Credentials;
                    }
                });
                ui.separator();

                match self.settings_tab {
                    SettingsTab::Appearance => {
                        // === START: [2026-12-04] Вертикальный скролл для вкладки Внешний вид при нехватке высоты ===
                        egui::ScrollArea::vertical()
                            .id_salt("settings_appearance_scroll")
                            .max_height(body_scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                        egui::Grid::new("appearance_grid")
                            .num_columns(2)
                            .spacing([12.0, 10.0])
                            .show(ui, |ui| {
// === START: [2026-12-01] Переключатель системного статус-бара Android в настройках ===
                                #[cfg(target_os = "android")]
                                {
                                    ui.label("Статус-бар Android:");
                                    if ui
                                        .checkbox(
                                            &mut self.profile_store.android_hide_status_bar,
                                            "Скрывать системный статус-бар (полный экран)",
                                        )
                                        .on_hover_text("При отключении статус-бар виден постоянно, а верхняя панель сдвигается ниже него")
                                        .changed()
                                    {
                                        crate::apply_android_status_bar(
                                            self.profile_store.android_hide_status_bar,
                                        );
                                        save_now = true;
                                    }
                                    ui.end_row();
                                }
// === END: [2026-12-01] Переключатель системного статус-бара Android в настройках ===
                                ui.label("Масштаб интерфейса:");
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.profile_store.ui_scale,
                                                0.80..=2.0,
                                            )
                                            .step_by(0.05),
                                        )
                                        .changed()
                                    {
                                        save_dirty = true;
                                    }
                                    if ui.button("Сброс").clicked() {
                                        self.profile_store.ui_scale = 1.0;
                                        save_now = true;
                                    }
                                });
                                ui.end_row();

                                ui.label("Шрифт интерфейса (кнопки, SFTP):");
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.profile_store.ui_font_size,
                                            11.0..=24.0,
                                        )
                                        .step_by(0.5)
                                        .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();

                                ui.label("Размер шрифта терминала:");
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.profile_store.font_size,
                                            10.0..=28.0,
                                        )
                                        .step_by(0.5)
                                        .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();

                                ui.label("Шрифт терминала:");
                                ui.horizontal(|ui| {
                                    for fam in ["Menlo", "SF Mono", "Monaco"] {
                                        if ui
                                            .selectable_label(
                                                self.profile_store.font_family == fam,
                                                fam,
                                            )
                                            .clicked()
                                        {
                                            self.profile_store.font_family = fam.to_string();
                                            save_now = true;
                                        }
                                    }
                                });
                                ui.end_row();

                                ui.label("Цветовая тема:");
                                ui.vertical(|ui| {
                                    for &th in TerminalTheme::all() {
                                        if ui
                                            .selectable_label(
                                                self.profile_store.theme == th,
                                                th.label(),
                                            )
                                            .clicked()
                                        {
                                            self.profile_store.theme = th;
                                            save_now = true;
                                        }
                                    }
                                });
                                ui.end_row();

                                ui.label("Запуск:");
                                if ui
                                    .checkbox(
                                        &mut self.profile_store.restore_tabs_on_startup,
                                        "Восстанавливать открытые вкладки и историю прошлой сессии",
                                    )
                                    .changed()
                                {
                                    save_now = true;
                                }
                                ui.end_row();

// === START: [2026-11-30] Настройки Keepalive и авто-реконнекта SSH/RDP при обрыве (сон / VPN) ===
                                ui.label("Авто-реконнект SSH/RDP:");
                                if ui
                                    .checkbox(
                                        &mut self.profile_store.ssh_auto_reconnect,
                                        "Автоматически переподключать SSH и RDP при обрыве (сон / VPN)",
                                    )
                                    .changed()
                                {
                                    save_now = true;
                                }
                                ui.end_row();

                                ui.label("Keepalive SSH/RDP (0 = выкл):");
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.profile_store.ssh_keepalive_secs,
                                        )
                                        .range(0..=120)
                                        .speed(1.0)
                                        .suffix(" сек"),
                                    )
                                    .on_hover_text("Интервал проверки живого соединения SSH/RDP (защищает от зависания через WireGuard/VPN после сна)")
                                    .changed()
                                {
                                    crate::session::set_global_ssh_keepalive_secs(
                                        self.profile_store.ssh_keepalive_secs,
                                    );
                                    save_dirty = true;
                                }
                                ui.end_row();
// === END: [2026-11-30] Настройки Keepalive и авто-реконнекта SSH/RDP при обрыве (сон / VPN) ===

                                ui.label("Строк истории (scrollback):");
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.profile_store.scrollback_lines,
                                        )
                                        .range(200..=10000)
                                        .speed(50.0),
                                    )
                                    .on_hover_text("Влияет на потребление ОЗУ (меньше строк = меньше памяти)")
                                    .changed()
                                {
                                    set_global_scrollback(self.profile_store.scrollback_lines);
                                    save_dirty = true;
                                }
                                ui.end_row();

// === START: [2026-11-30] Выбор режима отображения даты и времени строк в терминале ===
                                ui.label("Метки времени в терминале:");
                                egui::ComboBox::from_id_salt("timestamp_mode_combo")
                                    .selected_text(self.profile_store.timestamp_mode.label())
                                    .show_ui(ui, |ui| {
                                        for &mode in TimestampMode::all() {
                                            if ui
                                                .selectable_label(
                                                    self.profile_store.timestamp_mode == mode,
                                                    mode.label(),
                                                )
                                                .clicked()
                                            {
                                                self.profile_store.timestamp_mode = mode;
                                                save_now = true;
                                            }
                                        }
                                    });
                                ui.end_row();
// === END: [2026-11-30] Выбор режима отображения даты и времени строк в терминале ===

                                ui.label("Строк вывода в уведомлении:");
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.profile_store.notify_output_lines,
                                        )
                                        .range(0..=10)
                                        .speed(0.1),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();

                                ui.label("Мин. длительность команды (сек):");
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.profile_store.notify_min_duration_secs,
                                        )
                                        .range(1..=120)
                                        .speed(0.2),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();

                                ui.label("Пауза тишины перед проверкой (мс):");
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.profile_store.notify_idle_ms,
                                        )
                                        .range(300..=30000)
                                        .speed(50.0),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();

                                ui.label("Исключения промпта (через запятую):");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(
                                            &mut self.profile_store.notify_prompt_exclude,
                                        )
                                        .desired_width(220.0),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();

                                ui.label("Ключевые слова ошибок (для ❌):");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(
                                            &mut self.profile_store.notify_error_keywords,
                                        )
                                        .desired_width(220.0),
                                    )
                                    .changed()
                                {
                                    save_dirty = true;
                                }
                                ui.end_row();
                            });
                            });
                        // === END: [2026-12-04] Вертикальный скролл для вкладки Внешний вид при нехватке высоты ===
                    }
                    SettingsTab::Highlight => {
                        let hs = &mut self.profile_store.highlight_settings;
                        let mut changed_btn = false;
                        let mut changed_text_or_col = false;
                        egui::ScrollArea::vertical()
                            .id_salt("settings_highlight_scroll")
                            .max_height(body_scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .checkbox(&mut hs.enabled, "Включить семантическую подсветку (вне mc/vim)")
                                .changed()
                            {
                                changed_btn = true;
                            }
                            if ui.button("↺ Сбросить по умолчанию").clicked() {
                                *hs = HighlightSettings::default();
                                changed_btn = true;
                            }
                        });
                        ui.separator();

                        ui.add_enabled_ui(hs.enabled, |ui| {
                            egui::Grid::new("highlight_settings_grid")
                                .num_columns(3)
                                .spacing([10.0, 6.0])
                                .show(ui, |ui| {
                                    fn row_toggle(
                                        ui: &mut egui::Ui,
                                        changed_btn: &mut bool,
                                        changed_col: &mut bool,
                                        label: &str,
                                        en: &mut bool,
                                        col: &mut [u8; 3],
                                    ) {
                                        if ui.checkbox(en, label).changed() {
                                            *changed_btn = true;
                                        }
                                        if ui.color_edit_button_srgb(col).changed() {
                                            *changed_col = true;
                                        }
                                    }

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "IPv4 / CIDR:", &mut hs.ipv4_enabled, &mut hs.ipv4_color);
                                    ui.label("192.168.1.1, 10.0.0.0/24");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "IPv6:", &mut hs.ipv6_enabled, &mut hs.ipv6_color);
                                    ui.label("2a01:540::1, fe80::1/64");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "MAC-адреса:", &mut hs.mac_enabled, &mut hs.mac_color);
                                    ui.label("aa:bb:cc:dd:ee:ff, aabb.ccdd.eeff");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "URL:", &mut hs.url_enabled, &mut hs.url_color);
                                    ui.label("http://..., https://...");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "Время:", &mut hs.time_enabled, &mut hs.time_color);
                                    ui.label("05:28:03, 12:30:45.123");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "Пути и флаги:", &mut hs.paths_flags_enabled, &mut hs.paths_flags_color);
                                    ui.label("/etc/..., --flag, -rf");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "Числа / единицы:", &mut hs.numbers_units_enabled, &mut hs.numbers_units_color);
                                    ui.label("72ms, 19.9 MiB, 45%");
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "Ошибки:", &mut hs.errors_enabled, &mut hs.errors_color);
                                    if ui.add(egui::TextEdit::singleline(&mut hs.errors_keywords).desired_width(240.0)).changed() {
                                        changed_text_or_col = true;
                                    }
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "Предупреждения:", &mut hs.warnings_enabled, &mut hs.warnings_color);
                                    if ui.add(egui::TextEdit::singleline(&mut hs.warnings_keywords).desired_width(240.0)).changed() {
                                        changed_text_or_col = true;
                                    }
                                    ui.end_row();

                                    row_toggle(ui, &mut changed_btn, &mut changed_text_or_col, "Успех / статусы:", &mut hs.ok_enabled, &mut hs.ok_color);
                                    if ui.add(egui::TextEdit::singleline(&mut hs.ok_keywords).desired_width(240.0)).changed() {
                                        changed_text_or_col = true;
                                    }
                                    ui.end_row();
                                });
                        });
                        });

                        if changed_btn || changed_text_or_col {
                            self.profile_store.highlight_terminal_syntax = hs.enabled;
                            if changed_btn {
                                save_now = true;
                            } else {
                                save_dirty = true;
                            }
                        }
                    }
                    SettingsTab::Hotkeys => {
                        let primary_mod = self.profile_store.hotkeys.primary_modifier;
                        if let Some(target_id) = self.capturing_hotkey {
                            let captured = ctx.input(|i| {
                                if escape_pressed(i) {
                                    return Some(None);
                                }
                                let eff = super::hotkeys::effective_modifiers(i);
                                for ev in &i.events {
                                    if let egui::Event::Key {
                                        key,
                                        pressed: true,
                                        modifiers,
                                        ..
                                    } = ev
                                    {
                                        if is_escape_key(*key) {
                                            return Some(None);
                                        }
                                        if let Some(kname) = key_to_str(*key) {
                                            let mods = super::hotkeys::merge_modifiers(*modifiers, eff);
                                            let cmd = super::hotkeys::primary_mod_held(mods, primary_mod);
                                            let alt_flag = if primary_mod == PrimaryHotkeyModifier::Alt {
                                                mods.ctrl
                                            } else {
                                                mods.alt
                                            };
                                            return Some(Some(HotkeyBinding::new(
                                                cmd,
                                                mods.shift,
                                                alt_flag,
                                                kname,
                                            )));
                                        }
                                    }
                                }
                                None
                            });
                            if let Some(res) = captured {
                                if res.is_none() {
                                    #[cfg(target_os = "android")]
                                    crate::consume_android_escape_frame();
                                }
                                if let Some(new_hb) = res {
                                    let hk = &mut self.profile_store.hotkeys;
                                    match target_id {
                                        "new_local_tab" => hk.new_local_tab = new_hb,
                                        "quick_connect" => hk.quick_connect = new_hb,
                                        "split_right" => hk.split_right = new_hb,
                                        "split_down" => hk.split_down = new_hb,
                                        "next_pane" => hk.next_pane = new_hb,
                                        "prev_pane" => hk.prev_pane = new_hb,
                                        "close_pane_or_tab" => hk.close_pane_or_tab = new_hb,
                                        "copy_selection" => hk.copy_selection = new_hb,
                                        "move_tab_left" => hk.move_tab_left = new_hb,
                                        "move_tab_right" => hk.move_tab_right = new_hb,
                                        "font_increase" => hk.font_increase = new_hb,
                                        "font_decrease" => hk.font_decrease = new_hb,
                                        "reconnect_pane" => hk.reconnect_pane = new_hb,
                                        "toggle_broadcast" => hk.toggle_broadcast = new_hb,
                                        "rdp_fullscreen" => hk.rdp_fullscreen = new_hb,
                                        _ => {}
                                    }
                                    save_now = true;
                                }
                                self.capturing_hotkey = None;
                            }
                        }

                        egui::ScrollArea::vertical()
                            .id_salt("settings_hotkeys_scroll")
                            .max_height(body_scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
// === START: [2026-12-01] Выбор основного модификатора сочетаний (Command / Ctrl / Alt) в настройках ===
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Основной модификатор сочетаний:");
                            for &pm in PrimaryHotkeyModifier::all() {
                                if ui
                                    .selectable_label(
                                        self.profile_store.hotkeys.primary_modifier == pm,
                                        pm.label(),
                                    )
                                    .clicked()
                                {
                                    self.profile_store.hotkeys.primary_modifier = pm;
                                    save_now = true;
                                }
                            }
                        });
                        let mod_hint = match self.profile_store.hotkeys.primary_modifier {
                            PrimaryHotkeyModifier::Alt => {
                                "Alt работает как Cmd на Mac: не перехватывается Android и не мешает Ctrl+C / Ctrl+D в терминале. F1–F12 на планшете: Ctrl+Alt+1..0/-/+"
                            }
                            PrimaryHotkeyModifier::Ctrl => {
                                "Ctrl+C без выделения отправляет ^C в терминал (копирование при выделении или Ctrl+Shift+C). F1–F12 на планшете: Alt+1..0/-/+"
                            }
                            PrimaryHotkeyModifier::Command => {
                                "Стандарт для macOS. На Android система сама перехватывает многие сочетания ⌘+буква — для планшета лучше выбрать Alt или Ctrl."
                            }
                        };
                        ui.label(RichText::new(mod_hint).small().weak());
                        ui.add_space(4.0);
// === END: [2026-12-01] Выбор основного модификатора сочетаний (Command / Ctrl / Alt) в настройках ===

// === START: [2026-12-04] Выбор модификатора F1-F12 только на Android ===
                        #[cfg(target_os = "android")]
                        {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Клавиши F1–F12 (Android):");
                                for &fm in AndroidFKeyModifier::all() {
                                    if ui
                                        .selectable_label(
                                            self.profile_store.hotkeys.android_fkey_modifier == fm,
                                            fm.label(),
                                        )
                                        .clicked()
                                    {
                                        self.profile_store.hotkeys.android_fkey_modifier = fm;
                                        save_now = true;
                                    }
                                }
                            });
                            ui.label(
                                RichText::new("Используется с цифрами 1..0, -, = для отправки F1–F12 (например, Правый Ctrl + 1 = F1). Вариант с выбранным основным модификатором пропускает вкладки.")
                                    .small()
                                    .weak(),
                            );
                            ui.add_space(4.0);
                        }
// === END: [2026-12-04] Выбор модификатора F1-F12 только на Android ===

                        let primary_mod = self.profile_store.hotkeys.primary_modifier;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!(
                                "Нажмите на комбинацию, затем нажмите новое сочетание клавиш ({}+1..9 всегда переключают вкладки):",
                                primary_mod.short_label()
                            ));
                            if ui.button("↺ Сбросить по умолчанию").clicked() {
                                self.profile_store.hotkeys = HotkeySettings::default();
                                self.capturing_hotkey = None;
                                save_now = true;
                            }
                        });
                        ui.separator();

                            let hk = &self.profile_store.hotkeys;
                            let items: [(&'static str, &str, String); 15] = [
                                ("new_local_tab", "Новая локальная вкладка", hk.new_local_tab.display_label_for(primary_mod)),
                                ("quick_connect", "Быстрое подключение", hk.quick_connect.display_label_for(primary_mod)),
                                ("split_right", "Разделить панель вправо", hk.split_right.display_label_for(primary_mod)),
                                ("split_down", "Разделить панель вниз", hk.split_down.display_label_for(primary_mod)),
                                ("next_pane", "Следующая панель", hk.next_pane.display_label_for(primary_mod)),
                                ("prev_pane", "Предыдущая панель", hk.prev_pane.display_label_for(primary_mod)),
                                ("close_pane_or_tab", "Закрыть панель / вкладку", hk.close_pane_or_tab.display_label_for(primary_mod)),
                                ("copy_selection", "Копировать выделение", hk.copy_selection.display_label_for(primary_mod)),
                                ("move_tab_left", "Сдвинуть вкладку влево", hk.move_tab_left.display_label_for(primary_mod)),
                                ("move_tab_right", "Сдвинуть вкладку вправо", hk.move_tab_right.display_label_for(primary_mod)),
                                ("font_increase", "Увеличить шрифт", hk.font_increase.display_label_for(primary_mod)),
                                ("font_decrease", "Уменьшить шрифт", hk.font_decrease.display_label_for(primary_mod)),
                                ("reconnect_pane", "Переподключить активное окно", hk.reconnect_pane.display_label_for(primary_mod)),
                                ("toggle_broadcast", "Вкл/Выкл Broadcast (Во все)", hk.toggle_broadcast.display_label_for(primary_mod)),
                                ("rdp_fullscreen", "RDP: во весь экран / оконный", hk.rdp_fullscreen.display_label_for(primary_mod)),
                            ];
                            egui::Grid::new("hotkeys_grid")
                                .num_columns(2)
                                .spacing([16.0, 6.0])
                                .show(ui, |ui| {
                                    for (id, label, cur_lbl) in items {
                                        ui.label(label);
                                        let is_cap = self.capturing_hotkey == Some(id);
                                        let btn_txt = if is_cap {
                                            RichText::new("Нажмите клавиши (Esc — отмена)...")
                                                .color(Color32::from_rgb(251, 191, 36))
                                                .strong()
                                        } else {
                                            RichText::new(cur_lbl).strong()
                                        };
                                        if ui.button(btn_txt).clicked() {
                                            self.capturing_hotkey = if is_cap { None } else { Some(id) };
                                        }
                                        ui.end_row();
                                    }
                                });
                            });
                    }
                    SettingsTab::Profiles => {
                        ui.horizontal(|ui| {
                            if ui.button("➕ Новый профиль").clicked() {
                                let np = Profile {
                                    username: self.profile_store.default_username.clone(),
                                    ..Default::default()
                                };
                                edit_prof = Some(np);
                            }
                            ui.separator();
                            ui.label("Фильтр:");
                            ui.selectable_value(&mut self.profiles_filter, ProfileFilter::All, "Все");
                            ui.selectable_value(&mut self.profiles_filter, ProfileFilter::Ssh, "🔌 SSH");
                            ui.selectable_value(&mut self.profiles_filter, ProfileFilter::Rdp, "🖥 RDP");
                        });
                        ui.separator();

                        let mut sorted: Vec<Profile> = self
                            .profile_store
                            .profiles
                            .iter()
                            .filter(|p| match self.profiles_filter {
                                ProfileFilter::All => true,
                                ProfileFilter::Ssh => p.protocol == ProtocolKind::Ssh,
                                ProfileFilter::Rdp => p.protocol == ProtocolKind::Rdp,
                            })
                            .cloned()
                            .collect();
                        sorted.sort_by_key(|a| a.name.to_lowercase());

                        egui::ScrollArea::vertical().auto_shrink([true, true]).max_height(max_scroll_h).show(ui, |ui| {
                            egui::Grid::new("profiles_grid")
                                .striped(true)
                                .min_col_width(0.0)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for p in &sorted {
                                        if p.protocol == ProtocolKind::Rdp {
                                            ui.label(
                                                RichText::new("🖥 RDP")
                                                    .small()
                                                    .strong()
                                                    .color(Color32::from_rgb(56, 189, 248)),
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new("🔌 SSH")
                                                    .small()
                                                    .strong()
                                                    .color(Color32::from_rgb(74, 222, 128)),
                                            );
                                        }
                                        ui.label(RichText::new(&p.name).strong());
                                        let eff_user = if p.protocol == ProtocolKind::Rdp {
                                            let cid = p.rdp_credential_id.as_deref().or_else(|| {
                                                if p.username.trim().is_empty() {
                                                    self.profile_store.default_rdp_credential_id.as_deref()
                                                } else {
                                                    None
                                                }
                                            });
                                            cid.and_then(|id| {
                                                self.profile_store
                                                    .saved_credentials
                                                    .iter()
                                                    .find(|c| c.id == id)
                                            })
                                            .map(|c| {
                                                if c.domain.is_empty() {
                                                    c.username.clone()
                                                } else {
                                                    format!("{}\\{}", c.domain, c.username)
                                                }
                                            })
                                            .unwrap_or_else(|| p.username.clone())
                                        } else {
                                            p.username.clone()
                                        };
                                        let mode_badge = if p.cisco_mode { " [Cisco]" } else { "" };
                                        ui.label(format!(
                                            "{}@{}:{}{}",
                                            eff_user, p.host, p.port, mode_badge
                                        ));
                                        ui.horizontal(|ui| {
                                            if ui.small_button("🔌").on_hover_text("Подключиться").clicked() {
                                                connect_prof = Some(p.clone());
                                            }
                                            if ui.small_button("✏").on_hover_text("Редактировать").clicked() {
                                                edit_prof = Some(p.clone());
                                            }
                                            if ui.small_button("🗑").on_hover_text("Удалить").clicked() {
                                                delete_id = Some(p.id.clone());
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                    }
                    SettingsTab::Credentials => {
                        ui.horizontal(|ui| {
                            ui.label("Пользователь по умолчанию (SSH):");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(
                                        &mut self.profile_store.default_username,
                                    )
                                    .desired_width(160.0),
                                )
                                .changed()
                            {
                                save_dirty = true;
                            }
                        });
// === START: [2026-12-01] Настройка глобального приватного SSH-ключа по умолчанию ===
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("SSH-ключ по умолчанию:");
                            if ui
                                .selectable_label(
                                    self.profile_store.default_ssh_key_mode == DefaultSshKeyMode::System,
                                    DefaultSshKeyMode::System.label(),
                                )
                                .clicked()
                            {
                                self.profile_store.default_ssh_key_mode = DefaultSshKeyMode::System;
                                crate::session::set_global_default_ssh_key(
                                    self.profile_store.default_ssh_key_mode,
                                    self.profile_store.default_ssh_key_path.clone(),
                                );
                                save_now = true;
                            }
                            if ui
                                .selectable_label(
                                    self.profile_store.default_ssh_key_mode == DefaultSshKeyMode::KeyFile,
                                    DefaultSshKeyMode::KeyFile.label(),
                                )
                                .clicked()
                            {
                                self.profile_store.default_ssh_key_mode = DefaultSshKeyMode::KeyFile;
                                crate::session::set_global_default_ssh_key(
                                    self.profile_store.default_ssh_key_mode,
                                    self.profile_store.default_ssh_key_path.clone(),
                                );
                                save_now = true;
                            }
                        });
                        if self.profile_store.default_ssh_key_mode == DefaultSshKeyMode::KeyFile {
                            ui.horizontal(|ui| {
                                ui.label("Файл ключа:");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(
                                            &mut self.profile_store.default_ssh_key_path,
                                        )
                                        .desired_width(240.0)
                                        .hint_text("путь к приватному ключу (id_ed25519 / id_rsa)"),
                                    )
                                    .changed()
                                {
                                    crate::session::set_global_default_ssh_key(
                                        self.profile_store.default_ssh_key_mode,
                                        self.profile_store.default_ssh_key_path.clone(),
                                    );
                                    save_dirty = true;
                                }
                                if ui.button("📂 Выбрать...").clicked() {
                                    self.trigger_key_file_picker(KeyPickerTarget::DefaultKey);
                                }
                                if ui.button("📋 Вставить ключ").clicked() {
                                    self.open_key_paste_modal(KeyPickerTarget::DefaultKey);
                                }
                            });
                        }
// === END: [2026-12-01] Настройка глобального приватного SSH-ключа по умолчанию ===
                        ui.separator();
                        ui.label(
                            RichText::new("Сохранённые учётные записи (пароли хранятся в зашифрованном vault.dat):")
                                .small()
                                .weak(),
                        );
                        ui.add_space(4.0);
                        let mut del_cred_id: Option<String> = None;
                        let mut set_default_id: Option<Option<String>> = None;

                        egui::ScrollArea::vertical().auto_shrink([true, true]).max_height(max_scroll_h).show(ui, |ui| {
                            egui::Grid::new("creds_grid")
                                .striped(true)
                                .min_col_width(0.0)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for c in &self.profile_store.saved_credentials {
                                        let is_def = self.profile_store.default_rdp_credential_id.as_deref() == Some(&c.id);
                                        let star_label = if is_def {
                                            "★ По умолчанию (RDP)"
                                        } else {
                                            "☆ Сделать по умолчанию (RDP)"
                                        };
                                        if ui.small_button(star_label).clicked() {
                                            set_default_id = Some(if is_def { None } else { Some(c.id.clone()) });
                                        }
                                        let dom = if c.domain.is_empty() {
                                            c.username.clone()
                                        } else {
                                            format!("{}\\{}", c.domain, c.username)
                                        };
                                        ui.label(format!("{} ({})", c.label, dom));
                                        if ui.small_button("🗑").on_hover_text("Удалить УЗ").clicked() {
                                            del_cred_id = Some(c.id.clone());
                                        }
                                        ui.end_row();
                                    }
                                });
                        });

                        if let Some(def_opt) = set_default_id {
                            self.profile_store.default_rdp_credential_id = def_opt;
                            save_now = true;
                        }
                        if let Some(cid) = del_cred_id {
                            self.profile_store.saved_credentials.retain(|c| c.id != cid);
                            if self.profile_store.default_rdp_credential_id.as_deref() == Some(&cid) {
                                self.profile_store.default_rdp_credential_id = None;
                            }
                            delete_vault_password(&vault_key_for_credential(&cid));
                            save_now = true;
                        }

                        ui.separator();
                        ui.label(RichText::new("Добавить учётную запись:").strong());
                        egui::Grid::new("new_cred_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                            ui.label("Название:");
                            ui.add(egui::TextEdit::singleline(&mut self.new_cred_label).hint_text("например: Доменный админ"));
                            ui.end_row();
                            ui.label("Домен (опц.):");
                            ui.add(egui::TextEdit::singleline(&mut self.new_cred_domain).hint_text("например: CORP"));
                            ui.end_row();
                            ui.label("Логин:");
                            ui.text_edit_singleline(&mut self.new_cred_user);
                            ui.end_row();
                            ui.label("Пароль:");
                            ui.add(egui::TextEdit::singleline(&mut self.new_cred_pass).password(true));
                            ui.end_row();
                        });
                        if ui.button("➕ Добавить УЗ").clicked() && !self.new_cred_user.trim().is_empty() {
                            let id = uuid_simple();
                            let label = if self.new_cred_label.trim().is_empty() {
                                self.new_cred_user.trim().to_string()
                            } else {
                                self.new_cred_label.trim().to_string()
                            };
                            let cred = SavedCredential {
                                id: id.clone(),
                                label,
                                domain: self.new_cred_domain.trim().to_string(),
                                username: self.new_cred_user.trim().to_string(),
                            };
                            if !self.new_cred_pass.is_empty() {
                                save_vault_password(&vault_key_for_credential(&id), &self.new_cred_pass);
                            }
                            self.profile_store.saved_credentials.push(cred);
                            if self.profile_store.default_rdp_credential_id.is_none() {
                                self.profile_store.default_rdp_credential_id = Some(id);
                            }
                            save_now = true;
                            self.new_cred_label.clear();
                            self.new_cred_domain.clear();
                            self.new_cred_user.clear();
                            self.new_cred_pass.clear();
                        }
                    }
                }

                ui.separator();
                ui.label(RichText::new("Нажмите Esc чтобы закрыть").italics().weak());
            });

        if save_now {
            self.save_config_now();
        } else if save_dirty {
            self.mark_config_dirty();
        }

        self.show_settings_modal = open_flag;
        if let Some(id) = delete_id {
            self.profile_store.delete_profile(&id);
        }
        if let Some(p) = edit_prof {
            self.open_profile_editor(p);
        }
        if let Some(p) = connect_prof {
            self.show_settings_modal = false;
            self.connect_with_profile(p);
        }
    }

    pub(super) fn render_profile_editor_modal(&mut self, ctx: &egui::Context) {
        let Some(mut prof) = self.editing_profile.take() else {
            return;
        };

        let esc_pressed = ctx.input(escape_pressed)
            && (cfg!(target_os = "android") || self.key_picker_target.is_none())
            && self.key_paste_target.is_none();
        #[cfg(target_os = "android")]
        if esc_pressed {
            crate::consume_android_escape_frame();
        }
        let mut keep_open = !esc_pressed;
        let mut save_clicked = false;

        egui::Window::new("✏ Редактирование профиля")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(430.0);
                egui::Grid::new("prof_edit_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Протокол:");
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    prof.protocol == ProtocolKind::Ssh,
                                    "🔌 SSH",
                                )
                                .clicked()
                            {
                                prof.protocol = ProtocolKind::Ssh;
                                if self.editing_port_str.trim() == "3389" {
                                    self.editing_port_str = "22".to_string();
                                }
                            }
                            if ui
                                .selectable_label(
                                    prof.protocol == ProtocolKind::Rdp,
                                    "🖥 RDP",
                                )
                                .clicked()
                            {
                                prof.protocol = ProtocolKind::Rdp;
                                if self.editing_port_str.trim() == "22" {
                                    self.editing_port_str = "3389".to_string();
                                }
                            }
                        });
                        ui.end_row();

                        ui.label("Название:");
                        ui.text_edit_singleline(&mut prof.name);
                        ui.end_row();

                        ui.label("Хост / IP:");
                        ui.text_edit_singleline(&mut prof.host);
                        ui.end_row();

                        ui.label("");
                        ui.checkbox(
                            &mut prof.hide_host_in_tab_title,
                            "Не показывать Хост / IP в названии вкладки",
                        );
                        ui.end_row();

                        ui.label("Порт:");
                        ui.text_edit_singleline(&mut self.editing_port_str);
                        ui.end_row();

                        ui.label("Пользователь:");
                        ui.text_edit_singleline(&mut prof.username);
                        ui.end_row();

                        ui.label("Пароль (в сейф):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.editing_password_str)
                                .password(true)
                                .hint_text("оставьте пустым, чтобы не сохранять"),
                        );
                        ui.end_row();

                        if prof.protocol == ProtocolKind::Ssh {
// === START: [2026-12-01] Режим авторизации профиля (По умолчанию / Системный / Файл ключа / Пароль) и выбор файла ===
                            ui.label("Авторизация:");
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        matches!(prof.auth_type, AuthType::Default),
                                        "По умолчанию",
                                    )
                                    .on_hover_text("Использовать ключ по умолчанию из Настроек → Учётные записи")
                                    .clicked()
                                {
                                    prof.auth_type = AuthType::Default;
                                }
                                if ui
                                    .selectable_label(
                                        matches!(prof.auth_type, AuthType::Agent),
                                        "Системный",
                                    )
                                    .clicked()
                                {
                                    prof.auth_type = AuthType::Agent;
                                }
                                if ui
                                    .selectable_label(
                                        matches!(prof.auth_type, AuthType::KeyFile(_)),
                                        "Файл ключа",
                                    )
                                    .clicked()
                                {
                                    prof.auth_type = AuthType::KeyFile(self.editing_key_path.clone());
                                }
                                if ui
                                    .selectable_label(
                                        matches!(prof.auth_type, AuthType::Password),
                                        "Пароль",
                                    )
                                    .clicked()
                                {
                                    prof.auth_type = AuthType::Password;
                                }
                            });
                            ui.end_row();

                            if matches!(prof.auth_type, AuthType::KeyFile(_)) {
                                ui.label("Файл ключа:");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.editing_key_path)
                                            .desired_width(185.0)
                                            .hint_text("путь к приватному ключу"),
                                    );
                                    if ui.button("📂 Выбрать...").clicked() {
                                        #[cfg(not(target_os = "android"))]
                                        if let Some(path) = Self::pick_native_key_file() {
                                            self.editing_key_path = path.clone();
                                            prof.auth_type = AuthType::KeyFile(path);
                                        }
                                        #[cfg(target_os = "android")]
                                        {
                                            self.key_picker_target = Some(KeyPickerTarget::EditingProfile);
                                        }
                                    }
                                    if ui.button("📋 Вставить").clicked() {
                                        self.open_key_paste_modal(KeyPickerTarget::EditingProfile);
                                    }
                                });
                                ui.end_row();
                            }
// === END: [2026-12-01] Режим авторизации профиля (По умолчанию / Системный / Файл ключа / Пароль) и выбор файла ===

                            ui.label("Тип терминала:");
                            ui.text_edit_singleline(&mut prof.term_type);
                            ui.end_row();

                            ui.label("Задержка вставки (мс):");
                            ui.text_edit_singleline(&mut self.editing_delay_str);
                            ui.end_row();
                        } else {
                            if !self.profile_store.saved_credentials.is_empty() {
                                ui.label("Учётная запись:");
                                let sel_label = prof
                                    .rdp_credential_id
                                    .as_deref()
                                    .and_then(|id| self.profile_store.saved_credentials.iter().find(|c| c.id == id))
                                    .map(|c| c.label.as_str())
                                    .unwrap_or("Своя (из полей выше)");
                                egui::ComboBox::from_id_salt("prof_rdp_cred")
                                    .selected_text(sel_label)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut prof.rdp_credential_id,
                                            None,
                                            "Своя (из полей выше)",
                                        );
                                        for c in &self.profile_store.saved_credentials {
                                            ui.selectable_value(
                                                &mut prof.rdp_credential_id,
                                                Some(c.id.clone()),
                                                &c.label,
                                            );
                                        }
                                    });
                                ui.end_row();
                            }

                            ui.label("Домен (опц.):");
                            ui.text_edit_singleline(&mut prof.rdp_domain);
                            ui.end_row();

// === START: [2026-11-30] Выбор качества RDP в редакторе профиля ===
                            ui.label("Качество RDP:");
                            egui::ComboBox::from_id_salt("prof_rdp_quality")
                                .selected_text(prof.rdp_quality.label())
                                .show_ui(ui, |ui| {
                                    for &q in RdpQuality::all() {
                                        ui.selectable_value(&mut prof.rdp_quality, q, q.label());
                                    }
                                });
                            ui.end_row();
// === END: [2026-11-30] Выбор качества RDP в редакторе профиля ===

                            if !prof.rdp_auto_resize {
                                ui.label("Разрешение:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::TextEdit::singleline(&mut self.editing_rdp_width_str).desired_width(55.0));
                                    ui.label("×");
                                    ui.add(egui::TextEdit::singleline(&mut self.editing_rdp_height_str).desired_width(55.0));
                                });
                                ui.end_row();
                            }
                        }
                    });

                if prof.protocol == ProtocolKind::Ssh {
                    if ui
                        .checkbox(&mut prof.cisco_mode, "🛡 Режим Cisco ASA / Hardware (VT100)")
                        .changed()
                    {
                        if prof.cisco_mode {
                            prof.term_type = "vt100".to_string();
                            self.editing_delay_str = "15".to_string();
                        } else {
                            prof.term_type = "xterm-256color".to_string();
                            self.editing_delay_str = "0".to_string();
                        }
                    }
                } else {
                    ui.checkbox(&mut prof.rdp_open_external, "🖥 Открывать во внешнем клиенте (Windows App / mstsc / xfreerdp)");
                    ui.checkbox(&mut prof.rdp_auto_resize, "📐 Авторазмер экрана под размер вкладки");
                    ui.checkbox(&mut prof.rdp_stretch_to_fit, "↔ Растягивать изображение на всё окно (без чёрных полей)");
                    ui.checkbox(&mut prof.rdp_clipboard, "📋 Синхронизировать буфер обмена");
                    #[cfg(not(target_os = "android"))]
                    ui.checkbox(&mut prof.rdp_redirect_devices, "🔌 Проброс дисков и устройств");
                    ui.checkbox(&mut prof.rdp_ignore_cert, "🔓 Принимать самоподписанные сертификаты");

                    #[cfg(not(target_os = "android"))]
                    {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("📁 Пробрасываемые папки:").strong());
                        if ui.small_button("➕ Добавить папку").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                let name = dir
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| "Shared".to_string());
                                prof.rdp_shared_folders.push(RdpSharedFolder {
                                    name,
                                    path: dir.to_string_lossy().to_string(),
                                });
                            }
                        }
                    });
                    }
                    if cfg!(any(target_os = "macos", target_os = "linux")) && prof.rdp_shared_folders.len() > 1 {
                        ui.label(
                            RichText::new("(на macOS/Linux сейчас пробрасывается первая папка)")
                                .small()
                                .weak(),
                        );
                    }
                    let mut remove_idx = None;
                    for (idx, f) in prof.rdp_shared_folders.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("  • {} ({})", f.name, f.path));
                            if ui.small_button("✕").clicked() {
                                remove_idx = Some(idx);
                            }
                        });
                    }
                    if let Some(idx) = remove_idx {
                        prof.rdp_shared_folders.remove(idx);
                    }
                }
                ui.separator();

                ui.horizontal(|ui| {
                    if ui.button(RichText::new("💾 Сохранить").strong()).clicked() {
                        save_clicked = true;
                        keep_open = false;
                    }
                    if ui.button("Отмена (Esc)").clicked() {
                        keep_open = false;
                    }
                });
            });

        if save_clicked {
            let default_port = if prof.protocol == ProtocolKind::Rdp { 3389 } else { 22 };
            prof.port = self.editing_port_str.trim().parse().unwrap_or(default_port);
            prof.paste_line_delay_ms = self.editing_delay_str.trim().parse().unwrap_or(0);
            prof.rdp_width = self.editing_rdp_width_str.trim().parse().unwrap_or(1280).clamp(320, 8192);
            prof.rdp_height = self.editing_rdp_height_str.trim().parse().unwrap_or(800).clamp(240, 8192);
            let vkey = vault_key_for_profile(&prof);
            if self.editing_password_str.is_empty() {
                delete_vault_password(&vkey);
            } else {
                save_vault_password(&vkey, &self.editing_password_str);
            }
            if matches!(prof.auth_type, AuthType::KeyFile(_)) {
                prof.auth_type = AuthType::KeyFile(self.editing_key_path.trim().to_string());
            }
            if prof.cisco_mode && prof.paste_line_delay_ms == 0 {
                prof.paste_line_delay_ms = 15;
                prof.term_type = "vt100".to_string();
            }
            self.profile_store.upsert_profile(prof);
            self.config_dirty_since = None;
            self.suppress_terminal_input_frames = 2;
        } else if keep_open {
            self.editing_profile = Some(prof);
        } else {
            self.suppress_terminal_input_frames = 2;
        }
    }

// === START: [2026-12-01] Выбор и импорт файлов приватных SSH-ключей (Desktop rfd + Android picker/paste) ===
    #[cfg(not(target_os = "android"))]
    pub(super) fn pick_native_key_file() -> Option<String> {
        let mut dlg = rfd::FileDialog::new().set_title("Выберите приватный SSH-ключ");
        if let Some(home) = dirs::home_dir() {
            let ssh_dir = home.join(".ssh");
            if ssh_dir.is_dir() {
                dlg = dlg.set_directory(ssh_dir);
            }
        }
        dlg.pick_file()
            .map(|p| p.to_string_lossy().to_string())
    }

    pub(super) fn trigger_key_file_picker(&mut self, target: KeyPickerTarget) {
        #[cfg(not(target_os = "android"))]
        if let Some(path) = Self::pick_native_key_file() {
            self.apply_picked_key_path(target, path);
        }
        #[cfg(target_os = "android")]
        {
            self.key_picker_target = Some(target);
            crate::android_open_key_file_picker();
        }
    }

    pub(super) fn open_key_paste_modal(&mut self, target: KeyPickerTarget) {
        self.key_paste_target = Some(target);
        self.key_paste_name = "id_ed25519".to_string();
        self.key_paste_content.clear();
        self.key_paste_error = None;
    }

    pub(super) fn apply_picked_key_path(&mut self, target: KeyPickerTarget, path: String) {
        match target {
            KeyPickerTarget::DefaultKey => {
                self.profile_store.default_ssh_key_mode = DefaultSshKeyMode::KeyFile;
                self.profile_store.default_ssh_key_path = path.clone();
                crate::session::set_global_default_ssh_key(DefaultSshKeyMode::KeyFile, path);
                self.save_config_now();
            }
            KeyPickerTarget::EditingProfile => {
                self.editing_key_path = path.clone();
                if let Some(prof) = self.editing_profile.as_mut() {
                    prof.auth_type = AuthType::KeyFile(path);
                }
            }
            KeyPickerTarget::QuickConnect => {
                self.quick_connect_key_path = path;
            }
        }
    }

    pub(super) fn render_key_modals(&mut self, ctx: &egui::Context) {
        let esc = ctx.input(escape_pressed);

        #[cfg(not(target_os = "android"))]
        if let Some(target) = self.key_picker_target {
            if esc {
                self.key_picker_target = None;
            } else {
                let mut open = true;
                let mut picked: Option<String> = None;
                let mut switch_to_paste = false;
                let candidates = discover_ssh_key_files();

                egui::Window::new("📂 Выбор файла SSH-ключа")
                    .collapsible(false)
                    .resizable(true)
                    .default_width(520.0)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new("Скопируйте ключ в /sdcard/Android/data/com.urazov.sshclient/files/ или /sdcard/Download/, либо вставьте текст ключа:")
                                .small()
                                .weak(),
                        );
                        ui.add_space(6.0);
                        if candidates.is_empty() {
                            ui.label(
                                RichText::new("Файлы ключей не найдены. Нажмите «Вставить текст ключа (PEM)».")
                                    .color(Color32::from_rgb(251, 191, 36)),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    for p in &candidates {
                                        let label = p.to_string_lossy().to_string();
                                        if ui.button(&label).clicked() {
                                            picked = Some(label);
                                        }
                                    }
                                });
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("📋 Вставить текст ключа (PEM)").clicked() {
                                switch_to_paste = true;
                            }
                            if ui.button("Отмена (Esc)").clicked() {
                                self.key_picker_target = None;
                            }
                        });
                    });

                if !open {
                    self.key_picker_target = None;
                }
                if let Some(p) = picked {
                    self.key_picker_target = None;
                    self.apply_picked_key_path(target, p);
                } else if switch_to_paste {
                    self.key_picker_target = None;
                    self.open_key_paste_modal(target);
                }
            }
        }

        if let Some(target) = self.key_paste_target {
            if esc {
                #[cfg(target_os = "android")]
                crate::consume_android_escape_frame();
                self.key_paste_target = None;
            } else {
                let mut open = true;
                let mut save_req = false;
                let mut close_req = false;
                let mut paste_from_cb = false;

                let primary_mod = self.profile_store.hotkeys.primary_modifier;
                let kb_paste = ctx.input(|i| {
                    let eff = super::hotkeys::effective_modifiers(i);
                    i.key_pressed(egui::Key::V)
                        && (eff.ctrl
                            || eff.mac_cmd
                            || eff.command
                            || (primary_mod == PrimaryHotkeyModifier::Alt && eff.alt))
                });
                if kb_paste {
                    paste_from_cb = true;
                }

                egui::Window::new("📋 Импорт приватного SSH-ключа")
                    .collapsible(false)
                    .resizable(true)
                    .default_width(540.0)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Имя файла:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.key_paste_name)
                                    .desired_width(180.0),
                            );
                            if ui.button("📋 Вставить из буфера").clicked() {
                                paste_from_cb = true;
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Вставьте содержимое приватного ключа (-----BEGIN OPENSSH PRIVATE KEY----- ...):")
                                .small()
                                .weak(),
                        );
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.key_paste_content)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(10)
                                        .font(egui::TextStyle::Monospace),
                                );
                            });
                        if let Some(err) = &self.key_paste_error {
                            ui.label(RichText::new(err).color(Color32::from_rgb(248, 113, 113)));
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("💾 Сохранить (chmod 600)").strong()).clicked() {
                                save_req = true;
                            }
                            if ui.button("Отмена (Esc)").clicked() {
                                close_req = true;
                            }
                        });
                    });

                if paste_from_cb {
                    #[cfg(target_os = "android")]
                    let clip = crate::android_clipboard_get();
                    #[cfg(not(target_os = "android"))]
                    let clip = arboard::Clipboard::new()
                        .ok()
                        .and_then(|mut cb| cb.get_text().ok())
                        .filter(|s| !s.is_empty());
                    if let Some(text) = clip {
                        self.key_paste_content = text;
                        self.key_paste_error = None;
                    } else {
                        self.key_paste_error = Some("Буфер обмена пуст или не содержит текста.".to_string());
                    }
                }

                if !open || close_req {
                    self.key_paste_target = None;
                } else if save_req {
                    match import_ssh_key_content(&self.key_paste_name, &self.key_paste_content) {
                        Ok(path) => {
                            let path_str = path.to_string_lossy().to_string();
                            self.key_paste_target = None;
                            self.key_paste_content.clear();
                            self.key_paste_error = None;
                            self.apply_picked_key_path(target, path_str);
                        }
                        Err(err) => {
                            self.key_paste_error = Some(err);
                        }
                    }
                }
            }
        }
    }
// === END: [2026-12-01] Выбор и импорт файлов приватных SSH-ключей (Desktop rfd + Android picker/paste) ===
}
// === END: [2026-11-30] Модуль окна настроек и редактора профилей (выделен из app.rs) ===
