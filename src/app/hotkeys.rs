// === START: [2026-11-30] Модуль горячих клавиш (без клонирования InputState и с изоляцией модалок) ===
use super::{BroadcastMode, SshApp};
use crate::profile::HotkeyBinding;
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
        let num_tabs = self.tabs.len();
        let rdp_fs_active = self.rdp_fullscreen;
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
                if rdp_fs_active && hotkey_matches(input, &hk.rdp_fullscreen) {
                    list.push(ShortcutAction::ToggleRdpFullscreen);
                }
                return list;
            }

            let mods = effective_modifiers(input);
            let cmd_key = if cfg!(any(target_os = "macos", target_os = "android")) {
                mods.mac_cmd || mods.command
            } else {
                mods.ctrl
            };

// === START: [2026-12-01] Переключение вкладок по Ctrl+1..9 и Ctrl+Shift+1..9 на Android ===
            let tab_switch_mods = (cmd_key && !mods.shift && !mods.alt)
                || (cfg!(target_os = "android") && mods.ctrl && !mods.alt && !mods.mac_cmd);
            if tab_switch_mods {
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
// === END: [2026-12-01] Переключение вкладок по Ctrl+1..9 и Ctrl+Shift+1..9 на Android ===

            if hotkey_matches(input, &hk.new_local_tab) {
                list.push(ShortcutAction::NewLocalTab);
            }
            if hotkey_matches(input, &hk.quick_connect) {
                list.push(ShortcutAction::QuickConnect);
            }
            if hotkey_matches(input, &hk.split_right) {
                list.push(ShortcutAction::SplitRight);
            }
            if hotkey_matches(input, &hk.split_down) {
                list.push(ShortcutAction::SplitDown);
            }
            if hotkey_matches(input, &hk.next_pane) {
                list.push(ShortcutAction::NextPane);
            }
            if hotkey_matches(input, &hk.prev_pane) {
                list.push(ShortcutAction::PrevPane);
            }
            if hotkey_matches(input, &hk.close_pane_or_tab) && num_tabs > 0 {
                list.push(ShortcutAction::ClosePaneOrTab);
            }
            if !active_is_rdp
                && (hotkey_matches(input, &hk.copy_selection)
                    || input.events.iter().any(|e| matches!(e, egui::Event::Copy)))
            {
                list.push(ShortcutAction::CopySelection);
            }
            if hotkey_matches(input, &hk.move_tab_left) {
                list.push(ShortcutAction::MoveTabLeft);
            }
            if hotkey_matches(input, &hk.move_tab_right) {
                list.push(ShortcutAction::MoveTabRight);
            }
            if hotkey_matches(input, &hk.font_increase)
                || (hk.font_increase.key == "="
                    && hotkey_matches(
                        input,
                        &HotkeyBinding::new(
                            hk.font_increase.cmd,
                            hk.font_increase.shift,
                            hk.font_increase.alt,
                            "+",
                        ),
                    ))
            {
                list.push(ShortcutAction::FontIncrease);
            }
            if hotkey_matches(input, &hk.font_decrease) {
                list.push(ShortcutAction::FontDecrease);
            }
            if hotkey_matches(input, &hk.reconnect_pane) {
                list.push(ShortcutAction::ReconnectPane);
            }
            if hotkey_matches(input, &hk.rdp_fullscreen) {
                list.push(ShortcutAction::ToggleRdpFullscreen);
            }
            if hotkey_matches(input, &hk.toggle_broadcast) {
                list.push(ShortcutAction::ToggleBroadcast);
            }

            list
        });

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
                ShortcutAction::CopySelection => self.copy_selection_to_clipboard(ctx),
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
    input.key_pressed(Key::Escape)
        || (cfg!(target_os = "android") && input.key_pressed(Key::BrowserBack))
}
// === END: [2026-12-01] Восстановление модификаторов клавиатуры на Android (winit 0.30.13 не шлёт ModifiersChanged) ===

fn hotkey_matches(input: &egui::InputState, hb: &HotkeyBinding) -> bool {
    let Some(k) = str_to_key(&hb.key) else {
        return false;
    };
    if !key_pressed_any(input, k) {
        return false;
    }
    let mods = effective_modifiers(input);
    let cmd_held = if cfg!(any(target_os = "macos", target_os = "android")) {
        mods.mac_cmd || mods.command
    } else {
        mods.ctrl
    };
    let primary = cmd_held == hb.cmd && mods.shift == hb.shift && mods.alt == hb.alt;
    let android_fallback = cfg!(target_os = "android")
        && hb.cmd
        && !hb.shift
        && !hb.alt
        && mods.ctrl
        && mods.shift
        && !mods.alt
        && !mods.mac_cmd;
    primary || android_fallback
}

// === START: [2026-11-30] Динамическая проверка настроенных хоткеев Urazov SSH (исключая copy_selection) для RDP ===
pub(super) fn is_rdp_reserved_app_hotkey(
    hk: &crate::profile::HotkeySettings,
    key: Key,
    physical_key: Option<Key>,
    modifiers: egui::Modifiers,
    num_tabs: usize,
) -> bool {
    let cmd_held = if cfg!(any(target_os = "macos", target_os = "android")) {
        modifiers.mac_cmd || modifiers.command
    } else {
        modifiers.ctrl
    };

    let android_tab_switch =
        cfg!(target_os = "android") && modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd;
    if (cmd_held && !modifiers.shift && !modifiers.alt) || android_tab_switch {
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
        let primary = cmd_held == hb.cmd
            && modifiers.shift == hb.shift
            && modifiers.alt == hb.alt;
        let android_fallback = cfg!(target_os = "android")
            && hb.cmd
            && !hb.shift
            && !hb.alt
            && modifiers.ctrl
            && modifiers.shift
            && !modifiers.alt
            && !modifiers.mac_cmd;
        primary || android_fallback
    };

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

#[cfg(test)]
mod tests {
    use super::{alt_key_to_fkey, is_rdp_reserved_app_hotkey};
    use crate::profile::{HotkeyBinding, HotkeySettings};
    use eframe::egui::{Key, Modifiers};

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
        let mut hk = HotkeySettings::default();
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
    }
}
// === END: [2026-11-30] Динамическая проверка настроенных хоткеев Urazov SSH (исключая copy_selection) для RDP ===
// === END: [2026-11-30] Модуль горячих клавиш (без клонирования InputState и с изоляцией модалок) ===
