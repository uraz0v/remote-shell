// === START: [2026-11-30] Модуль горячих клавиш (без клонирования InputState и с изоляцией модалок) ===
use super::{BroadcastMode, SshApp};
use crate::profile::{HotkeyBinding, PrimaryHotkeyModifier};
use eframe::egui::{self, Key};

enum ShortcutAction {
    SwitchTab(usize),
    NewLocalTab,
    QuickConnect,
    SplitRight,
    SplitDown,
    NextPane,
    PrevPane,
    ClosePaneOrTab,
    CopySelection,
    MoveTabLeft,
    MoveTabRight,
    FontIncrease,
    FontDecrease,
    ReconnectPane,
    ToggleRdpFullscreen,
    ToggleBroadcast,
// === START: [2026-12-18] Действие переключения боковой панели профилей ===
    ToggleProfilesPanel,
// === END: [2026-12-18] Действие переключения боковой панели профилей ===
}

impl SshApp {
    pub(super) fn handle_global_shortcuts(
        &mut self,
        ctx: &egui::Context,
        modal_open: bool,
        wants_kb_elsewhere: bool,
    ) {
        if self.capturing_hotkey.is_some() {
            return;
        }

        let hk = &self.profile_store.hotkeys;
        let primary = hk.primary_modifier;
        let num_tabs = self.tabs.len();
        let rdp_fs_active = self.rdp_fullscreen;
        let has_selection = self.selection_start.is_some() && self.selection_end.is_some();
// === START: [2026-11-30] Не перехватывать Cmd+C/Event::Copy в активной RDP-сессии ===
        let active_is_rdp = self
            .tabs
            .get(self.active_tab_index)
            .and_then(|t| t.active_session())
            .map(|s| s.is_rdp())
            .unwrap_or(false);
// === END: [2026-11-30] Не перехватывать Cmd+C/Event::Copy в активной RDP-сессии ===

        let actions: Vec<ShortcutAction> = ctx.input(|input| {
            let mut list = Vec::new();
            if modal_open || wants_kb_elsewhere {
                if rdp_fs_active && hotkey_matches(input, &hk.rdp_fullscreen, primary) {
                    list.push(ShortcutAction::ToggleRdpFullscreen);
                }
                return list;
            }

            let mods = effective_modifiers(input);
// === START: [2026-12-01] Использование выбранного основного модификатора (Command / Ctrl / Alt) ===
            let cmd_key = primary_mod_held(mods, primary);
            let other_clear = match primary {
                PrimaryHotkeyModifier::Command => !mods.ctrl && !mods.alt,
                PrimaryHotkeyModifier::Ctrl => !mods.mac_cmd && !mods.alt,
                PrimaryHotkeyModifier::Alt => !mods.mac_cmd && !mods.ctrl,
            };
            if cmd_key && !mods.shift && other_clear {
                const DIGIT_KEYS: [Key; 9] = [
                    Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5,
                    Key::Num6, Key::Num7, Key::Num8, Key::Num9,
                ];
                for (idx, &k) in DIGIT_KEYS.iter().enumerate() {
                    if idx < num_tabs && key_pressed_any(input, k) {
                        list.push(ShortcutAction::SwitchTab(idx));
                    }
                }
            }

            if hotkey_matches(input, &hk.new_local_tab, primary) {
                list.push(ShortcutAction::NewLocalTab);
            }
            if hotkey_matches(input, &hk.quick_connect, primary) {
                list.push(ShortcutAction::QuickConnect);
            }
            if hotkey_matches(input, &hk.split_right, primary) {
                list.push(ShortcutAction::SplitRight);
            }
            if hotkey_matches(input, &hk.split_down, primary) {
                list.push(ShortcutAction::SplitDown);
            }
            if hotkey_matches(input, &hk.next_pane, primary) {
                list.push(ShortcutAction::NextPane);
            }
            if hotkey_matches(input, &hk.prev_pane, primary) {
                list.push(ShortcutAction::PrevPane);
            }
            if hotkey_matches(input, &hk.close_pane_or_tab, primary) && num_tabs > 0 {
                list.push(ShortcutAction::ClosePaneOrTab);
            }

            // В режиме Ctrl клавиша Ctrl+C без выделения обязана уходить в терминал как SIGINT (^C);
            // копирование по Ctrl+C срабатывает только при выделении (или по Ctrl+Shift+C).
            let copy_is_plain_ctrl_c = primary == PrimaryHotkeyModifier::Ctrl
                && hk.copy_selection.cmd
                && !hk.copy_selection.shift
                && !hk.copy_selection.alt
                && hk.copy_selection.key.eq_ignore_ascii_case("C");
            let copy_hotkey_ok = if copy_is_plain_ctrl_c {
                (has_selection && hotkey_matches(input, &hk.copy_selection, primary))
                    || hotkey_matches(input, &HotkeyBinding::new(true, true, false, "C"), primary)
            } else {
                hotkey_matches(input, &hk.copy_selection, primary)
            };
            // === START: [2026-12-14] Не перехватывать Event::Copy от Ctrl+C без выделения (и в режиме Alt) ===
            let event_copy_allowed = input.events.iter().any(|e| matches!(e, egui::Event::Copy))
                && has_selection
                && (cfg!(target_os = "macos") || primary == PrimaryHotkeyModifier::Ctrl);
            if !active_is_rdp && (copy_hotkey_ok || event_copy_allowed) {
                list.push(ShortcutAction::CopySelection);
            }
            // === END: [2026-12-14] Не перехватывать Event::Copy от Ctrl+C без выделения (и в режиме Alt) ===
            if hotkey_matches(input, &hk.move_tab_left, primary) {
                list.push(ShortcutAction::MoveTabLeft);
            }
            if hotkey_matches(input, &hk.move_tab_right, primary) {
                list.push(ShortcutAction::MoveTabRight);
            }
            if hotkey_matches(input, &hk.font_increase, primary)
                || (hk.font_increase.key == "="
                    && hotkey_matches(
                        input,
                        &HotkeyBinding::new(
                            hk.font_increase.cmd,
                            hk.font_increase.shift,
                            hk.font_increase.alt,
                            "+",
                        ),
                        primary,
                    ))
            {
                list.push(ShortcutAction::FontIncrease);
            }
            if hotkey_matches(input, &hk.font_decrease, primary) {
                list.push(ShortcutAction::FontDecrease);
            }
            if hotkey_matches(input, &hk.reconnect_pane, primary) {
                list.push(ShortcutAction::ReconnectPane);
            }
            if hotkey_matches(input, &hk.rdp_fullscreen, primary) {
                list.push(ShortcutAction::ToggleRdpFullscreen);
            }
            if hotkey_matches(input, &hk.toggle_broadcast, primary) {
                list.push(ShortcutAction::ToggleBroadcast);
            }
            if hotkey_matches(input, &hk.toggle_profiles_panel, primary) {
                list.push(ShortcutAction::ToggleProfilesPanel);
            }
// === END: [2026-12-01] Использование выбранного основного модификатора (Command / Ctrl / Alt) ===

            list
        });

        if !actions.is_empty() {
            self.suppress_terminal_input_frames = self.suppress_terminal_input_frames.max(1);
        }

        for action in actions {
            match action {
                ShortcutAction::SwitchTab(idx) => {
                    self.active_tab_index = idx;
                    self.clear_selection();
                }
                ShortcutAction::NewLocalTab => self.open_local_tab(),
                ShortcutAction::QuickConnect => {
                    self.pending_split = None;
                    self.open_quick_connect();
                }
                ShortcutAction::SplitRight => {
                    self.pending_split = if self.tabs.is_empty() { None } else { Some(true) };
                    self.open_quick_connect();
                }
                ShortcutAction::SplitDown => {
                    self.pending_split = if self.tabs.is_empty() { None } else { Some(false) };
                    self.open_quick_connect();
                }
                ShortcutAction::NextPane => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                        if tab.panes.len() > 1 {
                            tab.active_pane = (tab.active_pane + 1) % tab.panes.len();
                            self.clear_selection();
                        }
                    }
                }
                ShortcutAction::PrevPane => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                        if tab.panes.len() > 1 {
                            tab.active_pane = if tab.active_pane == 0 {
                                tab.panes.len() - 1
                            } else {
                                tab.active_pane - 1
                            };
                            self.clear_selection();
                        }
                    }
                }
                ShortcutAction::ClosePaneOrTab => self.close_active_pane_or_tab(),
                ShortcutAction::CopySelection => {
                    self.copy_selection_to_clipboard(ctx);
                    if primary == PrimaryHotkeyModifier::Ctrl {
                        self.clear_selection();
                    }
                }
                ShortcutAction::MoveTabLeft => {
                    if self.active_tab_index > 0 {
                        self.tabs.swap(self.active_tab_index, self.active_tab_index - 1);
                        self.active_tab_index -= 1;
                        self.save_tabs_state();
                    }
                }
                ShortcutAction::MoveTabRight => {
                    if self.active_tab_index + 1 < self.tabs.len() {
                        self.tabs.swap(self.active_tab_index, self.active_tab_index + 1);
                        self.active_tab_index += 1;
                        self.save_tabs_state();
                    }
                }
                ShortcutAction::FontIncrease => {
                    self.profile_store.font_size = (self.profile_store.font_size + 1.0).min(28.0);
                    self.save_config_now();
                }
                ShortcutAction::FontDecrease => {
                    self.profile_store.font_size = (self.profile_store.font_size - 1.0).max(10.0);
                    self.save_config_now();
                }
                ShortcutAction::ReconnectPane => {
                    let ctx_opt = Some(ctx.clone());
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                        let idx = tab.active_pane;
                        tab.reconnect_pane(idx, ctx_opt);
                    }
                }
                ShortcutAction::ToggleRdpFullscreen => {
                    let is_rdp = self
                        .tabs
                        .get(self.active_tab_index)
                        .and_then(|t| t.active_session())
                        .map(|s| s.is_rdp())
                        .unwrap_or(false);
                    if is_rdp {
                        self.rdp_fullscreen = !self.rdp_fullscreen;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.rdp_fullscreen));
                    }
                }
                ShortcutAction::ToggleBroadcast => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                        if tab.panes.len() > 1 {
                            if tab.broadcast_mode == BroadcastMode::Off {
                                tab.broadcast_mode = BroadcastMode::All;
                                tab.broadcast_targets = (0..tab.panes.len()).collect();
                            } else {
                                tab.broadcast_mode = BroadcastMode::Off;
                            }
                        }
                    }
                }
                ShortcutAction::ToggleProfilesPanel => {
                    self.profile_store.profiles_sidebar_open =
                        !self.profile_store.profiles_sidebar_open;
                    let _ = self.profile_store.save();
                }
            }
        }
    }
}

pub(super) fn key_to_ctrl_byte(key: Key) -> Option<u8> {
    match key {
        Key::A => Some(0x01),
        Key::B => Some(0x02),
        Key::C => Some(0x03),
        Key::D => Some(0x04),
        Key::E => Some(0x05),
        Key::F => Some(0x06),
        Key::G => Some(0x07),
        Key::H => Some(0x08),
        Key::I => Some(0x09),
        Key::J => Some(0x0A),
        Key::K => Some(0x0B),
        Key::L => Some(0x0C),
        Key::M => Some(0x0D),
        Key::N => Some(0x0E),
        Key::O => Some(0x0F),
        Key::P => Some(0x10),
        Key::Q => Some(0x11),
        Key::R => Some(0x12),
        Key::S => Some(0x13),
        Key::T => Some(0x14),
        Key::U => Some(0x15),
        Key::V => Some(0x16),
        Key::W => Some(0x17),
        Key::X => Some(0x18),
        Key::Y => Some(0x19),
        Key::Z => Some(0x1A),
        _ => None,
    }
}

pub(super) fn key_to_str(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Equals => "=",
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Semicolon => ";",
        Key::Enter => "Enter",
        Key::Space => "Space",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => return None,
    })
}

fn str_to_key(s: &str) -> Option<Key> {
    Some(match s {
        "A" => Key::A,
        "B" => Key::B,
        "C" => Key::C,
        "D" => Key::D,
        "E" => Key::E,
        "F" => Key::F,
        "G" => Key::G,
        "H" => Key::H,
        "I" => Key::I,
        "J" => Key::J,
        "K" => Key::K,
        "L" => Key::L,
        "M" => Key::M,
        "N" => Key::N,
        "O" => Key::O,
        "P" => Key::P,
        "Q" => Key::Q,
        "R" => Key::R,
        "S" => Key::S,
        "T" => Key::T,
        "U" => Key::U,
        "V" => Key::V,
        "W" => Key::W,
        "X" => Key::X,
        "Y" => Key::Y,
        "Z" => Key::Z,
        "0" => Key::Num0,
        "1" => Key::Num1,
        "2" => Key::Num2,
        "3" => Key::Num3,
        "4" => Key::Num4,
        "5" => Key::Num5,
        "6" => Key::Num6,
        "7" => Key::Num7,
        "8" => Key::Num8,
        "9" => Key::Num9,
        "Left" => Key::ArrowLeft,
        "Right" => Key::ArrowRight,
        "Up" => Key::ArrowUp,
        "Down" => Key::ArrowDown,
        "[" => Key::OpenBracket,
        "]" => Key::CloseBracket,
        "=" => Key::Equals,
        "+" => Key::Plus,
        "-" => Key::Minus,
        "/" => Key::Slash,
        "\\" => Key::Backslash,
        "," => Key::Comma,
        "." => Key::Period,
        ";" => Key::Semicolon,
        "Enter" => Key::Enter,
        "Space" => Key::Space,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        _ => return None,
    })
}

// === START: [2026-12-01] Восстановление модификаторов клавиатуры на Android (winit 0.30.13 не шлёт ModifiersChanged) ===
pub(super) fn effective_modifiers(input: &egui::InputState) -> egui::Modifiers {
    let m = input.modifiers;
    #[cfg(target_os = "android")]
    {
        let mut out = m;
        out.ctrl |= input.key_down(Key::ControlLeft) || input.key_down(Key::ControlRight);
        out.shift |= input.key_down(Key::ShiftLeft) || input.key_down(Key::ShiftRight);
        out.alt |= input.key_down(Key::AltLeft) || input.key_down(Key::AltRight);
        let super_held = input.key_down(Key::SuperLeft) || input.key_down(Key::SuperRight);
        if super_held {
            out.mac_cmd = true;
            out.command = true;
        }
        out
    }
    #[cfg(not(target_os = "android"))]
    {
        m
    }
}

pub(super) fn merge_modifiers(ev: egui::Modifiers, eff: egui::Modifiers) -> egui::Modifiers {
    egui::Modifiers {
        alt: ev.alt || eff.alt,
        ctrl: ev.ctrl || eff.ctrl,
        shift: ev.shift || eff.shift,
        mac_cmd: ev.mac_cmd || eff.mac_cmd,
        command: ev.command || eff.command,
    }
}

fn key_pressed_any(input: &egui::InputState, k: Key) -> bool {
    if input.key_pressed(k) {
        return true;
    }
    input.events.iter().any(|ev| {
        matches!(
            ev,
            egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                ..
            } if *key == k || *physical_key == Some(k)
        )
    })
}

pub(super) fn is_escape_key(key: Key) -> bool {
    key == Key::Escape || (cfg!(target_os = "android") && key == Key::BrowserBack)
}

pub(super) fn escape_pressed(input: &egui::InputState) -> bool {
// === START: [2026-12-01] Поддержка Ctrl+[ как Esc (на случай переключения Esc->` прошивкой планшета) ===
    let mods = effective_modifiers(input);
    let ctrl_bracket = mods.ctrl && !mods.alt && !mods.mac_cmd && key_pressed_any(input, Key::OpenBracket);
// === END: [2026-12-01] Поддержка Ctrl+[ как Esc (на случай переключения Esc->` прошивкой планшета) ===
    #[cfg(target_os = "android")]
    {
        input.key_pressed(Key::Escape)
            || input.key_pressed(Key::BrowserBack)
            || ctrl_bracket
            || crate::android_escape_this_frame()
    }
    #[cfg(not(target_os = "android"))]
    {
        input.key_pressed(Key::Escape) || ctrl_bracket
    }
}
// === END: [2026-12-01] Восстановление модификаторов клавиатуры на Android (winit 0.30.13 не шлёт ModifiersChanged) ===

// === START: [2026-12-01] Матчинг хоткеев с настраиваемым PrimaryHotkeyModifier (Command / Ctrl / Alt) ===
pub(super) fn primary_mod_held(mods: egui::Modifiers, primary: PrimaryHotkeyModifier) -> bool {
    match primary {
        PrimaryHotkeyModifier::Command => mods.mac_cmd || mods.command,
        PrimaryHotkeyModifier::Ctrl => mods.ctrl,
        PrimaryHotkeyModifier::Alt => mods.alt,
    }
}

fn binding_matches_mods(
    mods: egui::Modifiers,
    hb: &HotkeyBinding,
    primary: PrimaryHotkeyModifier,
) -> bool {
    let primary_held = primary_mod_held(mods, primary);
    let other_ok = match primary {
        PrimaryHotkeyModifier::Command => !mods.ctrl && (mods.alt == hb.alt),
        PrimaryHotkeyModifier::Ctrl => !mods.mac_cmd && (mods.alt == hb.alt),
        PrimaryHotkeyModifier::Alt => !mods.mac_cmd && (mods.ctrl == hb.alt),
    };
    primary_held == hb.cmd && mods.shift == hb.shift && other_ok
}

fn hotkey_matches(
    input: &egui::InputState,
    hb: &HotkeyBinding,
    primary: PrimaryHotkeyModifier,
) -> bool {
    let Some(k) = str_to_key(&hb.key) else {
        return false;
    };
    if !key_pressed_any(input, k) {
        return false;
    }
    let mods = effective_modifiers(input);
    binding_matches_mods(mods, hb, primary)
}

// === START: [2026-11-30] Динамическая проверка настроенных хоткеев Urazov SSH (исключая copy_selection) для RDP ===
pub(super) fn is_rdp_reserved_app_hotkey(
    hk: &crate::profile::HotkeySettings,
    key: Key,
    physical_key: Option<Key>,
    modifiers: egui::Modifiers,
    num_tabs: usize,
) -> bool {
    let primary = hk.primary_modifier;
    let cmd_held = primary_mod_held(modifiers, primary);
    let other_clear = match primary {
        PrimaryHotkeyModifier::Command => !modifiers.ctrl && !modifiers.alt,
        PrimaryHotkeyModifier::Ctrl => !modifiers.mac_cmd && !modifiers.alt,
        PrimaryHotkeyModifier::Alt => !modifiers.mac_cmd && !modifiers.ctrl,
    };

    if cmd_held && !modifiers.shift && other_clear {
        const DIGIT_KEYS: [Key; 9] = [
            Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5,
            Key::Num6, Key::Num7, Key::Num8, Key::Num9,
        ];
        for (idx, &dk) in DIGIT_KEYS.iter().enumerate() {
            if idx < num_tabs && (key == dk || physical_key == Some(dk)) {
                return true;
            }
        }
    }

    let matches_binding = |hb: &HotkeyBinding| -> bool {
        let Some(k) = str_to_key(&hb.key) else {
            return false;
        };
        if key != k && physical_key != Some(k) {
            return false;
        }
        binding_matches_mods(modifiers, hb, primary)
    };
// === END: [2026-12-01] Матчинг хоткеев с настраиваемым PrimaryHotkeyModifier (Command / Ctrl / Alt) ===

    let font_inc_plus = hk.font_increase.key == "="
        && matches_binding(&HotkeyBinding::new(
            hk.font_increase.cmd,
            hk.font_increase.shift,
            hk.font_increase.alt,
            "+",
        ));

    matches_binding(&hk.new_local_tab)
        || matches_binding(&hk.quick_connect)
        || matches_binding(&hk.split_right)
        || matches_binding(&hk.split_down)
        || matches_binding(&hk.next_pane)
        || matches_binding(&hk.prev_pane)
        || matches_binding(&hk.close_pane_or_tab)
        || matches_binding(&hk.move_tab_left)
        || matches_binding(&hk.move_tab_right)
        || matches_binding(&hk.font_increase)
        || font_inc_plus
        || matches_binding(&hk.font_decrease)
        || matches_binding(&hk.reconnect_pane)
        || matches_binding(&hk.rdp_fullscreen)
        || matches_binding(&hk.toggle_broadcast)
}

// === START: [2026-12-01] Маппинг Alt+цифры/-/+ -> F1..F12 для планшетных клавиатур (Xiaomi Pad 5) ===
#[allow(dead_code)]
pub(crate) fn alt_key_to_fkey(key: Key) -> Option<Key> {
    Some(match key {
        Key::Num1 => Key::F1,
        Key::Num2 => Key::F2,
        Key::Num3 => Key::F3,
        Key::Num4 => Key::F4,
        Key::Num5 => Key::F5,
        Key::Num6 => Key::F6,
        Key::Num7 => Key::F7,
        Key::Num8 => Key::F8,
        Key::Num9 => Key::F9,
        Key::Num0 => Key::F10,
        Key::Minus => Key::F11,
        Key::Equals => Key::F12,
        _ => return None,
    })
}
// === END: [2026-12-01] Маппинг Alt+цифры/-/+ -> F1..F12 для планшетных клавиатур (Xiaomi Pad 5) ===

// === START: [2026-12-01] Перекодировка аппаратной клавиатуры EN/RU по physical_key (обход кэша KeyCharacterMap Android) ===
#[allow(dead_code)]
pub(crate) fn map_physical_key_char(key: Key, shift: bool, ru: bool) -> Option<char> {
    if !ru {
        return Some(match key {
            Key::A => if shift { 'A' } else { 'a' },
            Key::B => if shift { 'B' } else { 'b' },
            Key::C => if shift { 'C' } else { 'c' },
            Key::D => if shift { 'D' } else { 'd' },
            Key::E => if shift { 'E' } else { 'e' },
            Key::F => if shift { 'F' } else { 'f' },
            Key::G => if shift { 'G' } else { 'g' },
            Key::H => if shift { 'H' } else { 'h' },
            Key::I => if shift { 'I' } else { 'i' },
            Key::J => if shift { 'J' } else { 'j' },
            Key::K => if shift { 'K' } else { 'k' },
            Key::L => if shift { 'L' } else { 'l' },
            Key::M => if shift { 'M' } else { 'm' },
            Key::N => if shift { 'N' } else { 'n' },
            Key::O => if shift { 'O' } else { 'o' },
            Key::P => if shift { 'P' } else { 'p' },
            Key::Q => if shift { 'Q' } else { 'q' },
            Key::R => if shift { 'R' } else { 'r' },
            Key::S => if shift { 'S' } else { 's' },
            Key::T => if shift { 'T' } else { 't' },
            Key::U => if shift { 'U' } else { 'u' },
            Key::V => if shift { 'V' } else { 'v' },
            Key::W => if shift { 'W' } else { 'w' },
            Key::X => if shift { 'X' } else { 'x' },
            Key::Y => if shift { 'Y' } else { 'y' },
            Key::Z => if shift { 'Z' } else { 'z' },
            Key::Num1 => if shift { '!' } else { '1' },
            Key::Num2 => if shift { '@' } else { '2' },
            Key::Num3 => if shift { '#' } else { '3' },
            Key::Num4 => if shift { '$' } else { '4' },
            Key::Num5 => if shift { '%' } else { '5' },
            Key::Num6 => if shift { '^' } else { '6' },
            Key::Num7 => if shift { '&' } else { '7' },
            Key::Num8 => if shift { '*' } else { '8' },
            Key::Num9 => if shift { '(' } else { '9' },
            Key::Num0 => if shift { ')' } else { '0' },
            Key::Minus => if shift { '_' } else { '-' },
            Key::Equals => if shift { '+' } else { '=' },
            Key::OpenBracket => if shift { '{' } else { '[' },
            Key::CloseBracket => if shift { '}' } else { ']' },
            Key::Backslash => if shift { '|' } else { '\\' },
            Key::Semicolon => if shift { ':' } else { ';' },
            Key::Quote => if shift { '"' } else { '\'' },
            Key::Comma => if shift { '<' } else { ',' },
            Key::Period => if shift { '>' } else { '.' },
            Key::Slash => if shift { '?' } else { '/' },
            Key::Backtick => if shift { '~' } else { '`' },
            _ => return None,
        });
    }

    Some(match key {
        Key::Q => if shift { 'Й' } else { 'й' },
        Key::W => if shift { 'Ц' } else { 'ц' },
        Key::E => if shift { 'У' } else { 'у' },
        Key::R => if shift { 'К' } else { 'к' },
        Key::T => if shift { 'Е' } else { 'е' },
        Key::Y => if shift { 'Н' } else { 'н' },
        Key::U => if shift { 'Г' } else { 'г' },
        Key::I => if shift { 'Ш' } else { 'ш' },
        Key::O => if shift { 'Щ' } else { 'щ' },
        Key::P => if shift { 'З' } else { 'з' },
        Key::OpenBracket => if shift { 'Х' } else { 'х' },
        Key::CloseBracket => if shift { 'Ъ' } else { 'ъ' },
        Key::A => if shift { 'Ф' } else { 'ф' },
        Key::S => if shift { 'Ы' } else { 'ы' },
        Key::D => if shift { 'В' } else { 'в' },
        Key::F => if shift { 'А' } else { 'а' },
        Key::G => if shift { 'П' } else { 'п' },
        Key::H => if shift { 'Р' } else { 'р' },
        Key::J => if shift { 'О' } else { 'о' },
        Key::K => if shift { 'Л' } else { 'л' },
        Key::L => if shift { 'Д' } else { 'д' },
        Key::Semicolon => if shift { 'Ж' } else { 'ж' },
        Key::Quote => if shift { 'Э' } else { 'э' },
        Key::Z => if shift { 'Я' } else { 'я' },
        Key::X => if shift { 'Ч' } else { 'ч' },
        Key::C => if shift { 'С' } else { 'с' },
        Key::V => if shift { 'М' } else { 'м' },
        Key::B => if shift { 'И' } else { 'и' },
        Key::N => if shift { 'Т' } else { 'т' },
        Key::M => if shift { 'Ь' } else { 'ь' },
        Key::Comma => if shift { 'Б' } else { 'б' },
        Key::Period => if shift { 'Ю' } else { 'ю' },
        Key::Slash => if shift { ',' } else { '.' },
        Key::Backtick => if shift { 'Ё' } else { 'ё' },
        Key::Num1 => if shift { '!' } else { '1' },
        Key::Num2 => if shift { '"' } else { '2' },
        Key::Num3 => if shift { '№' } else { '3' },
        Key::Num4 => if shift { ';' } else { '4' },
        Key::Num5 => if shift { '%' } else { '5' },
        Key::Num6 => if shift { ':' } else { '6' },
        Key::Num7 => if shift { '?' } else { '7' },
        Key::Num8 => if shift { '*' } else { '8' },
        Key::Num9 => if shift { '(' } else { '9' },
        Key::Num0 => if shift { ')' } else { '0' },
        Key::Minus => if shift { '_' } else { '-' },
        Key::Equals => if shift { '+' } else { '=' },
        Key::Backslash => if shift { '/' } else { '\\' },
        _ => return None,
    })
}
// === END: [2026-12-01] Перекодировка аппаратной клавиатуры EN/RU по physical_key (обход кэша KeyCharacterMap Android) ===

// === START: [2026-12-04] Маппинг ASCII-символа с экранной клавиатуры в Key для залипающих модификаторов ===
#[allow(dead_code)]
pub(crate) fn ascii_char_to_key(ch: char) -> Option<Key> {
    Some(match ch.to_ascii_lowercase() {
        'a' => Key::A,
        'b' => Key::B,
        'c' => Key::C,
        'd' => Key::D,
        'e' => Key::E,
        'f' => Key::F,
        'g' => Key::G,
        'h' => Key::H,
        'i' => Key::I,
        'j' => Key::J,
        'k' => Key::K,
        'l' => Key::L,
        'm' => Key::M,
        'n' => Key::N,
        'o' => Key::O,
        'p' => Key::P,
        'q' => Key::Q,
        'r' => Key::R,
        's' => Key::S,
        't' => Key::T,
        'u' => Key::U,
        'v' => Key::V,
        'w' => Key::W,
        'x' => Key::X,
        'y' => Key::Y,
        'z' => Key::Z,
        '0' => Key::Num0,
        '1' => Key::Num1,
        '2' => Key::Num2,
        '3' => Key::Num3,
        '4' => Key::Num4,
        '5' => Key::Num5,
        '6' => Key::Num6,
        '7' => Key::Num7,
        '8' => Key::Num8,
        '9' => Key::Num9,
        '-' => Key::Minus,
        '=' | '+' => Key::Equals,
        '[' => Key::OpenBracket,
        ']' => Key::CloseBracket,
        '/' => Key::Slash,
        '\\' => Key::Backslash,
        ',' => Key::Comma,
        '.' => Key::Period,
        ';' => Key::Semicolon,
        ' ' => Key::Space,
        _ => return None,
    })
}
// === END: [2026-12-04] Маппинг ASCII-символа с экранной клавиатуры в Key для залипающих модификаторов ===

#[cfg(test)]
mod tests {
    use super::{
        alt_key_to_fkey, ascii_char_to_key, is_rdp_reserved_app_hotkey, map_physical_key_char,
    };
    use crate::profile::{HotkeyBinding, HotkeySettings};
    use eframe::egui::{Key, Modifiers};

    #[test]
    fn map_physical_key_char_en_and_ru() {
        assert_eq!(map_physical_key_char(Key::A, false, false), Some('a'));
        assert_eq!(map_physical_key_char(Key::A, true, false), Some('A'));
        assert_eq!(map_physical_key_char(Key::Backtick, true, false), Some('~'));
        assert_eq!(map_physical_key_char(Key::A, false, true), Some('ф'));
        assert_eq!(map_physical_key_char(Key::A, true, true), Some('Ф'));
        assert_eq!(map_physical_key_char(Key::Slash, false, true), Some('.'));
        assert_eq!(map_physical_key_char(Key::Slash, true, true), Some(','));
        assert_eq!(map_physical_key_char(Key::Space, false, true), None);
    }

    #[test]
    fn alt_key_to_fkey_maps_all_twelve_fkeys() {
        assert_eq!(alt_key_to_fkey(Key::Num1), Some(Key::F1));
        assert_eq!(alt_key_to_fkey(Key::Num5), Some(Key::F5));
        assert_eq!(alt_key_to_fkey(Key::Num0), Some(Key::F10));
        assert_eq!(alt_key_to_fkey(Key::Minus), Some(Key::F11));
        assert_eq!(alt_key_to_fkey(Key::Equals), Some(Key::F12));
        assert_eq!(alt_key_to_fkey(Key::A), None);
    }

    #[test]
    fn rdp_reserved_hotkey_respects_custom_settings() {
        use crate::profile::PrimaryHotkeyModifier;
        let mut hk = HotkeySettings {
            primary_modifier: PrimaryHotkeyModifier::Command,
            ..HotkeySettings::default()
        };
        let cmd_mods = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };
        let cmd_shift_mods = Modifiers {
            mac_cmd: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        };

        // По умолчанию Cmd+T, Cmd+1 (при 2 вкладках) зарезервированы за Urazov SSH
        assert!(is_rdp_reserved_app_hotkey(&hk, Key::T, Some(Key::T), cmd_mods, 2));
        assert!(is_rdp_reserved_app_hotkey(&hk, Key::Num1, Some(Key::Num1), cmd_mods, 2));

        // Cmd+A, Cmd+V, Cmd+C, Cmd+Z и Cmd+9 (при 2 вкладках) уходят в RDP
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::A, Some(Key::A), cmd_mods, 2));
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::V, Some(Key::V), cmd_mods, 2));
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::C, Some(Key::C), cmd_mods, 2));
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::Z, Some(Key::Z), cmd_mods, 2));
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::Num9, Some(Key::Num9), cmd_mods, 2));

        // При переназначении new_local_tab на Cmd+Shift+T: Cmd+T освобождается для RDP, а Cmd+Shift+T становится зарезервированным
        hk.new_local_tab = HotkeyBinding::new(true, true, false, "T");
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::T, Some(Key::T), cmd_mods, 2));
        assert!(is_rdp_reserved_app_hotkey(&hk, Key::T, Some(Key::T), cmd_shift_mods, 2));

        // В режиме Alt: Alt+E и Alt+1 зарезервированы, а Cmd+E / Ctrl+E свободны
        hk.primary_modifier = PrimaryHotkeyModifier::Alt;
        let alt_mods = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let ctrl_mods = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        assert!(is_rdp_reserved_app_hotkey(&hk, Key::E, Some(Key::E), alt_mods, 2));
        assert!(is_rdp_reserved_app_hotkey(&hk, Key::Num1, Some(Key::Num1), alt_mods, 2));
        assert!(!is_rdp_reserved_app_hotkey(&hk, Key::E, Some(Key::E), ctrl_mods, 2));
    }
    #[test]
    fn ascii_char_to_key_maps_letters_digits_and_symbols() {
        assert_eq!(ascii_char_to_key('c'), Some(Key::C));
        assert_eq!(ascii_char_to_key('C'), Some(Key::C));
        assert_eq!(ascii_char_to_key('1'), Some(Key::Num1));
        assert_eq!(ascii_char_to_key('='), Some(Key::Equals));
        assert_eq!(ascii_char_to_key(' '), Some(Key::Space));
        assert_eq!(ascii_char_to_key('я'), None);
    }
}
// === END: [2026-11-30] Динамическая проверка настроенных хоткеев Urazov SSH (исключая copy_selection) для RDP ===
// === END: [2026-11-30] Модуль горячих клавиш (без клонирования InputState и с изоляцией модалок) ===
