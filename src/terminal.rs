// === START: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
// === START: [2026-11-27] Импорты AtomicU64 и Instant для отслеживания активности и прогресса ===
// === START: [2026-11-30] Импорт BTreeMap и chrono для меток времени строк ===
use chrono::{Local, NaiveDate, TimeZone};
// === END: [2026-11-30] Импорт BTreeMap и chrono для меток времени строк ===
use crate::profile::{SavedHistoryLine, TerminalTheme};
use egui::Color32;
// === START: [2026-11-30] Импорт Cow для zero-alloc нормализации ANSI-последовательностей ===
use std::borrow::Cow;
// === END: [2026-11-30] Импорт Cow для zero-alloc нормализации ANSI-последовательностей ===
use std::collections::{BTreeMap, VecDeque};
// === START: [2026-11-30] Импорт NonZeroU16 и helper nz_u16 для vt100 0.18 ===
use std::num::NonZeroU16;
// === END: [2026-11-30] Импорт NonZeroU16 и helper nz_u16 для vt100 0.18 ===
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use vt100::{Color as VtColor, Parser};
// === END: [2026-11-27] Импорты AtomicU64 и Instant для отслеживания активности и прогресса ===

// === START: [2026-12-08] Динамический лимит raw_history пропорционально scrollback_lines ===
static GLOBAL_SCROLLBACK_LINES: AtomicUsize = AtomicUsize::new(2000);

fn max_raw_history_bytes() -> usize {
    (GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed) * 160).clamp(192 * 1024, 2 * 1024 * 1024)
}
// === END: [2026-12-08] Динамический лимит raw_history пропорционально scrollback_lines ===

pub fn set_global_scrollback(lines: usize) {
    GLOBAL_SCROLLBACK_LINES.store(lines.clamp(200, 10000), Ordering::Relaxed);
}

// === START: [2026-11-30] Helper nz_u16 для vt100 0.18 ===
fn nz_u16(v: u16) -> NonZeroU16 {
    NonZeroU16::new(v.max(1)).unwrap()
}
// === END: [2026-11-30] Helper nz_u16 для vt100 0.18 ===
// === END: [2026-11-27] Настраиваемый лимит scrollback и оптимизация памяти (192 КБ raw_history) ===
// === END: [2026-11-27] Поддержка Reflow (raw_history до 512КБ) и извлечения истории экрана в SharedTerminal ===

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub bg: Color32,
    pub fg: Color32,
    pub cursor: Color32,
    pub selection: Color32,
    pub ui_panel_bg: Color32,
    pub ui_bar_bg: Color32,
}

pub fn get_theme_palette(theme: TerminalTheme) -> ThemePalette {
    match theme {
// === START: [2026-11-27] Непрозрачный цвет выделения без сетки при перекрытии ===
        TerminalTheme::PureBlack => ThemePalette {
            bg: Color32::from_rgb(0, 0, 0),
            fg: Color32::from_rgb(245, 248, 250),
            cursor: Color32::from_rgb(240, 244, 248),
            selection: Color32::from_rgb(30, 64, 145),
            ui_panel_bg: Color32::from_rgb(10, 11, 14),
            ui_bar_bg: Color32::from_rgb(14, 16, 20),
        },
        TerminalTheme::DarkPro => ThemePalette {
            bg: Color32::from_rgb(10, 12, 16),
            fg: Color32::from_rgb(230, 237, 243),
            cursor: Color32::from_rgb(220, 225, 235),
            selection: Color32::from_rgb(30, 64, 145),
            ui_panel_bg: Color32::from_rgb(18, 21, 28),
            ui_bar_bg: Color32::from_rgb(22, 26, 35),
        },
        TerminalTheme::Dracula => ThemePalette {
            bg: Color32::from_rgb(40, 42, 54),
            fg: Color32::from_rgb(248, 248, 242),
            cursor: Color32::from_rgb(248, 248, 242),
            selection: Color32::from_rgb(68, 71, 90),
            ui_panel_bg: Color32::from_rgb(33, 34, 44),
            ui_bar_bg: Color32::from_rgb(28, 29, 38),
        },
        TerminalTheme::SolarizedDark => ThemePalette {
            bg: Color32::from_rgb(0, 43, 54),
            fg: Color32::from_rgb(238, 232, 213),
            cursor: Color32::from_rgb(147, 161, 161),
            selection: Color32::from_rgb(7, 54, 66),
            ui_panel_bg: Color32::from_rgb(0, 35, 44),
            ui_bar_bg: Color32::from_rgb(0, 30, 38),
        },
        TerminalTheme::GruvboxDark => ThemePalette {
            bg: Color32::from_rgb(29, 32, 33),
            fg: Color32::from_rgb(235, 219, 178),
            cursor: Color32::from_rgb(235, 219, 178),
            selection: Color32::from_rgb(80, 73, 69),
            ui_panel_bg: Color32::from_rgb(24, 26, 27),
            ui_bar_bg: Color32::from_rgb(20, 22, 23),
        },
// === END: [2026-11-27] Непрозрачный цвет выделения без сетки при перекрытии ===
    }
}

/// Конвертация цвета vt100 в сочный RGB цвет
pub fn vt_color_to_egui(color: VtColor, is_fg: bool, is_bold: bool, palette: &ThemePalette) -> Color32 {
    match color {
        VtColor::Default => {
            if is_fg {
                palette.fg
            } else {
                palette.bg
            }
        }
        VtColor::Idx(idx) => {
            let effective_idx = if is_fg && is_bold && idx < 8 {
                idx + 8
            } else {
                idx
            };
            ansi_256_to_rgb(effective_idx)
        }
        VtColor::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

/// Палитра ANSI 256 цветов с яркой базовой 16-цветной схемой
fn ansi_256_to_rgb(idx: u8) -> Color32 {
    match idx {
        0 => Color32::from_rgb(18, 20, 26),     // Black
        1 => Color32::from_rgb(239, 68, 68),    // Red
        2 => Color32::from_rgb(34, 197, 94),    // Green
        3 => Color32::from_rgb(234, 179, 8),    // Yellow
        4 => Color32::from_rgb(59, 130, 246),   // Blue (папки в mc и ls)
        5 => Color32::from_rgb(192, 132, 252),  // Magenta
        6 => Color32::from_rgb(6, 182, 212),    // Cyan
        7 => Color32::from_rgb(238, 242, 246),  // White

        8 => Color32::from_rgb(100, 116, 139),  // Bright Black
        9 => Color32::from_rgb(248, 113, 113),  // Bright Red
        10 => Color32::from_rgb(74, 222, 128),  // Bright Green
        11 => Color32::from_rgb(250, 204, 21),  // Bright Yellow
        12 => Color32::from_rgb(96, 165, 250),  // Bright Blue
        13 => Color32::from_rgb(216, 180, 254), // Bright Magenta
        14 => Color32::from_rgb(34, 211, 238),  // Bright Cyan
        15 => Color32::from_rgb(255, 255, 255), // Bright White

        16..=231 => {
            let n = idx - 16;
            let r = (n / 36) % 6;
            let g = (n / 6) % 6;
            let b = n % 6;
            let conv = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(conv(r), conv(g), conv(b))
        }

        232..=255 => {
            let v = 8 + (idx - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
    }
}

// === START: [2026-11-27] Реализация Reflow при изменении ширины и сохранения истории экрана ===
// === START: [2026-11-27] Трекинг активности (output_seq), времени вывода и прогресса команд в SharedTerminal ===
fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// === START: [2026-11-27] Кеш семантической подсветки и прямое пробуждение UI из SharedTerminal ===
#[derive(Default)]
struct HighlightCache {
    seq: u64,
    scrollback: usize,
    cols: u16,
    rows: u16,
    settings_sig: u64,
    rows_hl: Arc<Vec<Option<Vec<Option<Color32>>>>>,
}

fn highlight_settings_sig(cfg: &crate::profile::HighlightSettings) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cfg.hash(&mut hasher);
    hasher.finish()
}

// === START: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
fn trim_raw_history(hist: &mut VecDeque<u8>, max_bytes: usize) {
    if hist.len() <= max_bytes {
        return;
    }
    let mut cut = hist.len() - max_bytes;
    let search_end = (cut + 4096).min(hist.len());
    if let Some(rel_nl) = (cut..search_end).position(|idx| hist[idx] == b'\n') {
        cut = (cut + rel_nl + 1).min(hist.len());
    } else {
        while cut < hist.len() && (hist[cut] & 0xC0) == 0x80 {
            cut += 1;
        }
// === START: [2026-11-30] Защита от разрезания OSC-маркера времени при fallback-обрезке ===
        let bel_end = (cut + 32).min(hist.len());
        let esc_before_bel = (cut..bel_end).position(|idx| hist[idx] == 0x1b);
        if let Some(rel_bel) = (cut..bel_end).position(|idx| hist[idx] == 0x07) {
            if esc_before_bel.map(|e| rel_bel < e).unwrap_or(true) {
                cut = (cut + rel_bel + 1).min(hist.len());
                while cut < hist.len() && (hist[cut] & 0xC0) == 0x80 {
                    cut += 1;
                }
            }
        }
// === END: [2026-11-30] Защита от разрезания OSC-маркера времени при fallback-обрезке ===
    }
    hist.drain(..cut);
}
// === END: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
// === END: [2026-11-27] Кеш семантической подсветки и прямое пробуждение UI из SharedTerminal ===

// === START: [2026-11-30] Потоковый нормализатор ANSI/VT100 (IRM CSI 4h/4l, DEC Graphics, REP, IND/NEL, DECSTR, CPL/CNL/HPA/HVP/SCOSC/SCORC) ===
const MAX_CSI_PENDING: usize = 24;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum NormState {
    #[default]
    Normal,
    Esc,
    EscLParen,
    Csi,
    CsiPassthrough,
    Osc,
    OscEsc,
}

fn utf8_char_len(first: u8) -> u8 {
    match first {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    }
}

fn parse_csi_u16(params: &[u8], default: u16) -> u16 {
    if params.is_empty() {
        return default;
    }
    std::str::from_utf8(params)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(default)
}

fn csi_params_contain(params: &[u8], needle: &[u8]) -> bool {
    params.split(|&c| c == b';').any(|p| p == needle)
}

fn dec_special_graphics(b: u8) -> Option<&'static str> {
    Some(match b {
        b'_' => " ",
        b'`' => "◆",
        b'a' => "▒",
        b'f' => "°",
        b'g' => "±",
        b'j' => "┘",
        b'k' => "┐",
        b'l' => "┌",
        b'm' => "└",
        b'n' => "┼",
        b'o' => "⎺",
        b'p' => "⎻",
        b'q' => "─",
        b'r' => "⎼",
        b's' => "⎽",
        b't' => "├",
        b'u' => "┤",
        b'v' => "┴",
        b'w' => "┬",
        b'x' => "│",
        b'y' => "≤",
        b'z' => "≥",
        b'{' => "π",
        b'|' => "≠",
        b'}' => "£",
        b'~' => "·",
        _ => return None,
    })
}

#[derive(Default)]
struct AnsiNormalizer {
    state: NormState,
    pending: Vec<u8>,
    insert_mode: bool,
    dec_graphics: bool,
    last_graphic: [u8; 4],
    last_graphic_len: u8,
    utf8_buf: [u8; 4],
    utf8_buf_len: u8,
    utf8_expected: u8,
}

impl AnsiNormalizer {
    fn is_idle(&self) -> bool {
        matches!(self.state, NormState::Normal) && self.pending.is_empty() && self.utf8_buf_len == 0
    }

    fn update_last_graphic_from_slice(&mut self, input: &[u8]) {
        if input.is_empty() {
            return;
        }
        let last = input[input.len() - 1];
        if last < 0x20 || last == 0x7f {
            return;
        }
        if (0x20..=0x7e).contains(&last) {
            self.last_graphic[0] = last;
            self.last_graphic_len = 1;
            return;
        }
        let tail = &input[input.len().saturating_sub(4)..];
        if let Some(start) = tail.iter().rposition(|&b| (b & 0xC0) != 0x80) {
            if let Ok(s) = std::str::from_utf8(&tail[start..]) {
                if let Some(ch) = s.chars().next() {
                    let mut tmp = [0u8; 4];
                    let len = ch.encode_utf8(&mut tmp).len();
                    self.last_graphic[..len].copy_from_slice(&tmp[..len]);
                    self.last_graphic_len = len as u8;
                }
            }
        }
    }

    fn emit_normal_byte(&mut self, b: u8, out: &mut Vec<u8>) {
        if b < 0x20 || b == 0x7f {
            self.utf8_buf_len = 0;
            out.push(b);
        } else if (0x20..=0x7e).contains(&b) {
            self.utf8_buf_len = 0;
            if self.dec_graphics {
                if let Some(s) = dec_special_graphics(b) {
                    if self.insert_mode {
                        out.extend_from_slice(b"\x1b[@");
                    }
                    let sb = s.as_bytes();
                    out.extend_from_slice(sb);
                    let len = sb.len().min(4);
                    self.last_graphic[..len].copy_from_slice(&sb[..len]);
                    self.last_graphic_len = len as u8;
                    return;
                }
            }
            if self.insert_mode {
                out.extend_from_slice(b"\x1b[@");
            }
            out.push(b);
            self.last_graphic[0] = b;
            self.last_graphic_len = 1;
        } else if b >= 0xC0 {
            if self.insert_mode {
                out.extend_from_slice(b"\x1b[@");
            }
            out.push(b);
            self.utf8_buf[0] = b;
            self.utf8_buf_len = 1;
            self.utf8_expected = utf8_char_len(b);
        } else {
            out.push(b);
            let idx = self.utf8_buf_len as usize;
            if idx > 0 && idx < 4 {
                self.utf8_buf[idx] = b;
                self.utf8_buf_len += 1;
                if self.utf8_buf_len == self.utf8_expected {
                    let len = self.utf8_buf_len as usize;
                    self.last_graphic[..len].copy_from_slice(&self.utf8_buf[..len]);
                    self.last_graphic_len = self.utf8_buf_len;
                    self.utf8_buf_len = 0;
                }
            }
        }
    }

    /// Транслирует стандартные ANSI/DEC последовательности, отсутствующие в парсере vt100 0.15
    /// (IRM CSI 4h/4l, DEC Special Graphics, REP, IND/NEL, DECSTR, CPL/CNL и др.), сохраняя состояние между чанками.
    fn normalize<'a>(&mut self, input: &'a [u8]) -> Cow<'a, [u8]> {
        if self.state == NormState::Normal
            && !self.insert_mode
            && !self.dec_graphics
            && self.utf8_buf_len == 0
            && !input.contains(&0x1b)
        {
            self.update_last_graphic_from_slice(input);
            return Cow::Borrowed(input);
        }

        let extra = if self.insert_mode { input.len() * 3 } else { 0 };
        let mut out = Vec::with_capacity(self.pending.len() + input.len() + extra + 8);
        for &b in input {
            match self.state {
                NormState::Normal => {
                    if b == 0x1b {
                        self.state = NormState::Esc;
                    } else {
                        self.emit_normal_byte(b, &mut out);
                    }
                }
                NormState::Esc => match b {
                    b'[' => {
                        self.pending.clear();
                        self.pending.extend_from_slice(b"\x1b[");
                        self.state = NormState::Csi;
                    }
                    b']' => {
                        out.extend_from_slice(b"\x1b]");
                        self.state = NormState::Osc;
                    }
                    b'(' => {
                        self.state = NormState::EscLParen;
                    }
                    b'c' => {
                        self.insert_mode = false;
                        self.dec_graphics = false;
                        self.last_graphic_len = 0;
                        self.utf8_buf_len = 0;
                        out.extend_from_slice(b"\x1bc");
                        self.state = NormState::Normal;
                    }
                    b'D' => {
                        out.push(b'\n');
                        self.state = NormState::Normal;
                    }
                    b'E' => {
                        out.extend_from_slice(b"\r\n");
                        self.state = NormState::Normal;
                    }
                    0x1b => {
                        out.push(0x1b);
                    }
                    _ => {
                        out.push(0x1b);
                        out.push(b);
                        self.state = NormState::Normal;
                    }
                },
                NormState::EscLParen => match b {
                    b'0' => {
                        self.dec_graphics = true;
                        self.state = NormState::Normal;
                    }
                    b'B' | b'U' | b'A' => {
                        self.dec_graphics = false;
                        self.state = NormState::Normal;
                    }
                    0x1b => {
                        out.extend_from_slice(b"\x1b(");
                        self.state = NormState::Esc;
                    }
                    _ => {
                        out.extend_from_slice(b"\x1b(");
                        out.push(b);
                        self.state = NormState::Normal;
                    }
                },
                NormState::Csi => {
                    if b.is_ascii_digit() || b == b';' || (b == b'!' && self.pending.len() == 2) {
                        self.pending.push(b);
                        if self.pending.len() >= MAX_CSI_PENDING {
                            out.extend_from_slice(&self.pending);
                            self.pending.clear();
                            self.state = NormState::CsiPassthrough;
                        }
                    } else if b == 0x1b {
                        out.extend_from_slice(&self.pending);
                        self.pending.clear();
                        self.state = NormState::Esc;
                    } else if !(0x40..=0x7e).contains(&b) {
                        out.extend_from_slice(&self.pending);
                        out.push(b);
                        self.pending.clear();
                        self.state = NormState::CsiPassthrough;
                    } else {
                        let params = &self.pending[2..];
                        let digits_only = params.iter().all(|c| c.is_ascii_digit());
                        let has_bang = params.contains(&b'!');
                        match b {
                            b'h' if !has_bang && csi_params_contain(params, b"4") => {
                                self.insert_mode = true;
                                if params != b"4" {
                                    out.extend_from_slice(&self.pending);
                                    out.push(b);
                                }
                            }
                            b'l' if !has_bang && csi_params_contain(params, b"4") => {
                                self.insert_mode = false;
                                if params != b"4" {
                                    out.extend_from_slice(&self.pending);
                                    out.push(b);
                                }
                            }
                            b'p' if params == b"!" => {
                                self.insert_mode = false;
                                self.dec_graphics = false;
                                self.last_graphic_len = 0;
                                self.utf8_buf_len = 0;
                                out.extend_from_slice(b"\x1b[0m\x1b[?25h");
                            }
                            b'b' if digits_only => {
                                if self.last_graphic_len > 0 {
                                    let rep = parse_csi_u16(params, 1).min(512);
                                    let glen = self.last_graphic_len as usize;
                                    for _ in 0..rep {
                                        if self.insert_mode {
                                            out.extend_from_slice(b"\x1b[@");
                                        }
                                        out.extend_from_slice(&self.last_graphic[..glen]);
                                    }
                                }
                            }
                            b'F' if digits_only => {
                                out.extend_from_slice(b"\x1b[");
                                out.extend_from_slice(params);
                                out.extend_from_slice(b"A\r");
                            }
                            b'E' if digits_only => {
                                out.extend_from_slice(b"\x1b[");
                                out.extend_from_slice(params);
                                out.extend_from_slice(b"B\r");
                            }
                            b'`' if digits_only => {
                                out.extend_from_slice(b"\x1b[");
                                out.extend_from_slice(params);
                                out.push(b'G');
                            }
                            b'a' if digits_only => {
                                out.extend_from_slice(b"\x1b[");
                                out.extend_from_slice(params);
                                out.push(b'C');
                            }
                            b'e' if digits_only => {
                                out.extend_from_slice(b"\x1b[");
                                out.extend_from_slice(params);
                                out.push(b'B');
                            }
                            b'f' if !has_bang => {
                                out.extend_from_slice(b"\x1b[");
                                out.extend_from_slice(params);
                                out.push(b'H');
                            }
                            b's' if params.is_empty() => {
                                out.extend_from_slice(b"\x1b7");
                            }
                            b'u' if params.is_empty() => {
                                out.extend_from_slice(b"\x1b8");
                            }
                            _ => {
                                out.extend_from_slice(&self.pending);
                                out.push(b);
                            }
                        }
                        self.pending.clear();
                        self.state = NormState::Normal;
                    }
                }
                NormState::CsiPassthrough => {
                    if b == 0x1b {
                        self.state = NormState::Esc;
                    } else {
                        out.push(b);
                        if (0x40..=0x7e).contains(&b) || b < 0x20 {
                            self.state = NormState::Normal;
                        }
                    }
                }
                NormState::Osc => {
                    out.push(b);
                    if b == 0x07 {
                        self.state = NormState::Normal;
                    } else if b == 0x1b {
                        self.state = NormState::OscEsc;
                    }
                }
                NormState::OscEsc => {
                    out.push(b);
                    if b == b'\\' {
                        self.state = NormState::Normal;
                    } else if b != 0x1b {
                        self.state = NormState::Osc;
                    }
                }
            }
        }
        Cow::Owned(out)
    }
}
// === END: [2026-11-30] Потоковый нормализатор ANSI/VT100 (IRM CSI 4h/4l, DEC Graphics, REP, IND/NEL, DECSTR, CPL/CNL/HPA/HVP/SCOSC/SCORC) ===

// === START: [2026-11-30] Метки даты/времени строк терминала (по Enter и выводу с поддержкой scrollback и reflow) ===
const TS_OSC_PREFIX: &[u8] = b"\x1b]7770;";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineStamp {
    pub unix_secs: i64,
    pub is_command: bool,
}

pub fn format_line_timestamp(unix_secs: i64, today: NaiveDate) -> String {
    if let Some(dt) = Local.timestamp_opt(unix_secs, 0).single() {
        if dt.date_naive() == today {
            dt.format("%H:%M:%S").to_string()
        } else {
            dt.format("%d.%m %H:%M:%S").to_string()
        }
    } else {
        String::new()
    }
}

#[derive(Default)]
struct LineTimestamps {
    total_scrolled: u64,
    stamps: BTreeMap<u64, LineStamp>,
    last_raw_ts_sec: i64,
    // === START: [2026-12-15] Сохранение восстановленной истории при стартовом \x1b[2J (Windows ConPTY) ===
    restored_preview_lines: usize,
    restored_pushed_to_sb: bool,
    // === END: [2026-12-15] Сохранение восстановленной истории при стартовом \x1b[2J (Windows ConPTY) ===
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EscScan {
    Normal,
    AfterEsc,
    Csi,
    Osc,
    OscEsc,
}

fn next_safe_subchunk(chunk: &[u8], start: usize, max_newlines: usize) -> usize {
    let mut esc = EscScan::Normal;
    let mut newlines = 0usize;
    let mut i = start;
    while i < chunk.len() {
        let b = chunk[i];
        match esc {
            EscScan::Normal => {
                if b == 0x1b {
                    esc = EscScan::AfterEsc;
                } else if b == b'\n' {
                    newlines += 1;
                    if newlines >= max_newlines || (i - start) >= 1536 {
                        return i + 1;
                    }
                } else if (i - start) >= 2048
                    && i + 1 < chunk.len()
                    && (chunk[i + 1] & 0xC0) != 0x80
                {
                    return i + 1;
                }
            }
            EscScan::AfterEsc => {
                esc = match b {
                    b'[' => EscScan::Csi,
                    b']' => EscScan::Osc,
                    _ => EscScan::Normal,
                };
            }
            EscScan::Csi => {
                if (0x40..=0x7e).contains(&b) {
                    esc = EscScan::Normal;
                }
            }
            EscScan::Osc => {
                if b == 0x07 {
                    esc = EscScan::Normal;
                } else if b == 0x1b {
                    esc = EscScan::OscEsc;
                }
            }
            EscScan::OscEsc => {
                esc = if b == b'\\' {
                    EscScan::Normal
                } else {
                    EscScan::Osc
                };
            }
        }
        if (i - start) >= 4096 {
            return i + 1;
        }
        i += 1;
    }
    chunk.len()
}

// === START: [2026-12-15] Прокрутка живых строк в scrollback при \x1b[2J и очистка пустых меток времени ===
fn last_non_empty_live_row(parser: &mut Parser) -> Option<u16> {
    let old_sb = parser.screen().scrollback();
    parser.screen_mut().set_scrollback(0);
    let screen = parser.screen();
    let (rows_nz, cols_nz) = screen.size();
    let (rows, cols) = (rows_nz.get(), cols_nz.get());
    let mut found = None;
    for r in (0..rows).rev() {
        let has_text = (0..cols).any(|c| {
            screen
                .cell(r, c)
                .is_some_and(|cell| cell.has_contents() && cell.contents() != " ")
        });
        if has_text {
            found = Some(r);
            break;
        }
    }
    parser.screen_mut().set_scrollback(old_sb);
    found
}

fn scroll_live_rows_to_scrollback(
    parser: &mut Parser,
    ts: &mut LineTimestamps,
    lines_to_scroll: usize,
) {
    if lines_to_scroll == 0 || parser.screen().alternate_screen() {
        return;
    }
    let rows = parser.screen().size().0.get();
    parser.screen_mut().set_scrollback(usize::MAX);
    let prev_max_sb = parser.screen().scrollback();
    parser
        .screen_mut()
        .set_scrollback(if prev_max_sb > 0 { 1 } else { 0 });

    let mut feed = format!("\x1b[{rows};1H");
    for _ in 0..lines_to_scroll {
        feed.push('\n');
    }
    parser.process(feed.as_bytes());

    let scrolled = if prev_max_sb > 0 {
        parser.screen().scrollback().saturating_sub(1)
    } else {
        parser.screen_mut().set_scrollback(usize::MAX);
        parser.screen().scrollback()
    };
    parser.screen_mut().set_scrollback(0);
    ts.total_scrolled += scrolled as u64;
}

fn find_csi_clear_screen(buf: &[u8]) -> Option<(usize, u8)> {
    let mut i = 0usize;
    while i + 3 < buf.len() {
        if buf[i] == 0x1b && buf[i + 1] == b'[' && buf[i + 3] == b'J' {
            if buf[i + 2] == b'2' {
                return Some((i, b'2'));
            }
            if buf[i + 2] == b'3' {
                return Some((i, b'3'));
            }
        }
        i += 1;
    }
    None
}

fn process_subchunk_no_clear(
    parser: &mut Parser,
    ts: &mut LineTimestamps,
    sub: &[u8],
    now_sec: i64,
    sb_cap: usize,
) {
    if sub.is_empty() {
        return;
    }
    if parser.screen().alternate_screen() {
        parser.process(sub);
        return;
    }

    let saved_sb = parser.screen().scrollback();
    let prev_row = parser.screen().cursor_position().0;
    parser.screen_mut().set_scrollback(usize::MAX);
    let prev_max_sb = parser.screen().scrollback();
    parser
        .screen_mut()
        .set_scrollback(if prev_max_sb > 0 { 1 } else { 0 });

    parser.process(sub);

    if parser.screen().alternate_screen() {
        return;
    }

    let scrolled = if prev_max_sb > 0 {
        parser.screen().scrollback().saturating_sub(1)
    } else {
        parser.screen_mut().set_scrollback(usize::MAX);
        parser.screen().scrollback()
    };

    parser.screen_mut().set_scrollback(usize::MAX);
    let new_max_sb = parser.screen().scrollback();
    let restore_sb = if saved_sb == 0 {
        0
    } else {
        (saved_sb + scrolled).min(new_max_sb)
    };
    parser.screen_mut().set_scrollback(restore_sb);

    let prev_base = ts.total_scrolled;
    ts.total_scrolled += scrolled as u64;
    let cur_row = parser.screen().cursor_position().0;
    let start_abs = prev_base + prev_row as u64;
    let end_abs = ts.total_scrolled + cur_row as u64;

    if end_abs >= start_abs {
        let from_abs = if end_abs - start_abs <= 512 {
            start_abs
        } else {
            end_abs.saturating_sub(512)
        };
        for abs_r in from_abs..=end_abs {
            if now_sec > 0 {
                ts.stamps
                    .entry(abs_r)
                    .and_modify(|st| {
                        if !st.is_command {
                            st.unix_secs = now_sec;
                        }
                    })
                    .or_insert(LineStamp {
                        unix_secs: now_sec,
                        is_command: false,
                    });
            } else if ts.stamps.get(&abs_r).is_some_and(|s| !s.is_command) {
                ts.stamps.remove(&abs_r);
            }
        }
    } else if now_sec > 0 {
        ts.stamps
            .entry(end_abs)
            .and_modify(|st| {
                if !st.is_command {
                    st.unix_secs = now_sec;
                }
            })
            .or_insert(LineStamp {
                unix_secs: now_sec,
                is_command: false,
            });
    } else if ts.stamps.get(&end_abs).is_some_and(|s| !s.is_command) {
        ts.stamps.remove(&end_abs);
    }

    let keep_from = ts.total_scrolled.saturating_sub(sb_cap as u64 + 64);
    if ts.stamps.keys().next().is_some_and(|&k| k < keep_from) {
        ts.stamps = ts.stamps.split_off(&keep_from);
    }
}

fn process_chunk_tracking_scroll(
    parser: &mut Parser,
    ts: &mut LineTimestamps,
    chunk: &[u8],
    now_sec: i64,
    sb_cap: usize,
) {
    if chunk.is_empty() {
        return;
    }
    let max_newlines = (sb_cap / 4).clamp(16, 80);
    let mut pos = 0usize;
    while pos < chunk.len() {
        let end = next_safe_subchunk(chunk, pos, max_newlines);
        let mut sub = &chunk[pos..end];
        pos = end;

        while !sub.is_empty() {
            if let Some((seq_idx, kind)) = find_csi_clear_screen(sub) {
                process_subchunk_no_clear(parser, ts, &sub[..seq_idx], now_sec, sb_cap);
                if !parser.screen().alternate_screen() {
                    if kind == b'2' {
                        if ts.restored_preview_lines > 0 {
                            if !ts.restored_pushed_to_sb {
                                if let Some(last_r) = last_non_empty_live_row(parser) {
                                    scroll_live_rows_to_scrollback(
                                        parser,
                                        ts,
                                        (last_r as usize) + 1,
                                    );
                                }
                                ts.restored_pushed_to_sb = true;
                            }
                            parser.process(b"\x1b[2J");
                            let _ = ts.stamps.split_off(&ts.total_scrolled);
                            parser.screen_mut().set_scrollback(usize::MAX);
                            let max_sb = parser.screen().scrollback();
                            let rows = parser.screen().size().0.get() as usize;
                            let preview_sb = ts
                                .restored_preview_lines
                                .min(max_sb)
                                .min(rows.saturating_sub(4));
                            parser.screen_mut().set_scrollback(preview_sb);
                        } else {
                            if let Some(last_r) = last_non_empty_live_row(parser) {
                                scroll_live_rows_to_scrollback(
                                    parser,
                                    ts,
                                    (last_r as usize) + 1,
                                );
                            }
                            parser.process(b"\x1b[2J");
                            let _ = ts.stamps.split_off(&ts.total_scrolled);
                        }
                    } else {
                        parser.process(b"\x1b[3J");
                        ts.total_scrolled = 0;
                        ts.stamps.clear();
                        ts.restored_preview_lines = 0;
                        ts.restored_pushed_to_sb = false;
                    }
                } else {
                    parser.process(&sub[seq_idx..seq_idx + 4]);
                }
                sub = &sub[seq_idx + 4..];
            } else {
                process_subchunk_no_clear(parser, ts, sub, now_sec, sb_cap);
                break;
            }
        }
    }

    if !parser.screen().alternate_screen()
        && ts.restored_preview_lines > 0
        && ts.restored_pushed_to_sb
    {
        let cur_row = parser.screen().cursor_position().0 as usize;
        let rows = parser.screen().size().0.get() as usize;
        let cur_sb = parser.screen().scrollback();
        if cur_row + cur_sb >= rows {
            let new_sb = (rows.saturating_sub(1)).saturating_sub(cur_row);
            parser.screen_mut().set_scrollback(new_sb);
            if new_sb == 0 {
                ts.restored_preview_lines = 0;
            }
        }
    }
}
// === END: [2026-12-15] Прокрутка живых строк в scrollback при \x1b[2J и очистка пустых меток времени ===

fn mark_command_on_parser(parser: &Parser, ts: &mut LineTimestamps, now_sec: i64) -> bool {
    let screen = parser.screen();
    if screen.alternate_screen() {
        return false;
    }
    let (cur_row, _) = screen.cursor_position();
    let (_, cols_nz) = screen.size();
    let cols = cols_nz.get();
    let mut cmd_row = cur_row;
    while cmd_row > 0 && screen.row_wrapped(cmd_row - 1) {
        cmd_row -= 1;
    }

    let mut has_non_ws = false;
    'outer: for r in cmd_row..=cur_row {
        for c in 0..cols {
            if let Some(cell) = screen.cell(r, c) {
                if cell.has_contents() && !cell.contents().trim().is_empty() {
                    has_non_ws = true;
                    break 'outer;
                }
            }
        }
    }
    if !has_non_ws {
        return false;
    }

    let abs_row = ts.total_scrolled + cmd_row as u64;
    ts.stamps.insert(
        abs_row,
        LineStamp {
            unix_secs: now_sec,
            is_command: true,
        },
    );
    true
}

fn find_ts_marker(buf: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i + TS_OSC_PREFIX.len() <= buf.len() {
        let rel = buf[i..buf.len() - TS_OSC_PREFIX.len() + 1]
            .iter()
            .position(|&b| b == 0x1b)?;
        let pos = i + rel;
        if buf[pos..].starts_with(TS_OSC_PREFIX) {
            return Some(pos);
        }
        i = pos + 1;
    }
    None
}

// === START: [2026-12-18] Сброс устаревших DECSTBM (CSI top;bottom r) вне alternate_screen при реплее raw_history ===
fn sanitize_decstbm_for_resize_replay(history: &[u8]) -> Cow<'_, [u8]> {
    if !history.contains(&0x1b) || !history.contains(&b'r') {
        return Cow::Borrowed(history);
    }

    let mut out = Vec::with_capacity(history.len());
    let mut i = 0usize;
    let mut last_copied = 0usize;
    let mut in_alt_screen = false;

    while i < history.len() {
        if history[i] != 0x1b {
            i += 1;
            continue;
        }
        if i + 1 >= history.len() {
            break;
        }
        match history[i + 1] {
            b'[' => {
                let mut j = i + 2;
                while j < history.len() && !(0x40..=0x7e).contains(&history[j]) {
                    j += 1;
                }
                if j >= history.len() {
                    break;
                }
                let final_b = history[j];
                let params = &history[i + 2..j];
                if (final_b == b'h' || final_b == b'l') && params.starts_with(b"?") {
                    let is_alt_code = params[1..]
                        .split(|&b| b == b';')
                        .any(|p| p == b"1049" || p == b"1047" || p == b"47");
                    if is_alt_code {
                        in_alt_screen = final_b == b'h';
                    }
                } else if final_b == b'r'
                    && !in_alt_screen
                    && !params.is_empty()
                    && params.iter().all(|&b| b.is_ascii_digit() || b == b';')
                {
                    out.extend_from_slice(&history[last_copied..i]);
                    out.extend_from_slice(b"\x1b[r");
                    last_copied = j + 1;
                }
                i = j + 1;
            }
            b']' => {
                let mut j = i + 2;
                while j < history.len() {
                    if history[j] == 0x07 {
                        j += 1;
                        break;
                    }
                    if history[j] == 0x1b && j + 1 < history.len() && history[j + 1] == b'\\' {
                        j += 2;
                        break;
                    }
                    j += 1;
                }
                i = j;
            }
            _ => {
                i += 2;
            }
        }
    }

    if last_copied == 0 {
        Cow::Borrowed(history)
    } else {
        out.extend_from_slice(&history[last_copied..]);
        Cow::Owned(out)
    }
}
// === END: [2026-12-18] Сброс устаревших DECSTBM (CSI top;bottom r) вне alternate_screen при реплее raw_history ===

fn replay_history_with_timestamps(
    history: &[u8],
    parser: &mut Parser,
    ts: &mut LineTimestamps,
    fallback_sec: i64,
    sb_cap: usize,
) {
    let mut cur_sec = fallback_sec;
    let mut pos = 0usize;
    while let Some(m_pos) = find_ts_marker(history, pos) {
        if m_pos > pos {
            process_chunk_tracking_scroll(parser, ts, &history[pos..m_pos], cur_sec, sb_cap);
        }
        let body_start = m_pos + TS_OSC_PREFIX.len();
        let search_end = (body_start + 32).min(history.len());
        if let Some(rel_bel) = history[body_start..search_end]
            .iter()
            .position(|&b| b == 0x07)
        {
            let bel_pos = body_start + rel_bel;
            if let Ok(tag) = std::str::from_utf8(&history[body_start..bel_pos]) {
                if let Some(sec_str) = tag.strip_prefix("T;") {
                    if let Ok(sec) = sec_str.parse::<i64>() {
                        cur_sec = sec;
                        ts.last_raw_ts_sec = sec;
                    }
                } else if let Some(sec_str) = tag.strip_prefix("C;") {
                    if let Ok(sec) = sec_str.parse::<i64>() {
                        cur_sec = sec;
                        mark_command_on_parser(parser, ts, sec);
                    }
                }
            }
            pos = bel_pos + 1;
        } else {
            process_chunk_tracking_scroll(parser, ts, &history[m_pos..body_start], cur_sec, sb_cap);
            pos = body_start;
        }
    }
    if pos < history.len() {
        process_chunk_tracking_scroll(parser, ts, &history[pos..], cur_sec, sb_cap);
    }
}
// === END: [2026-11-30] Метки даты/времени строк терминала (по Enter и выводу с поддержкой scrollback и reflow) ===

#[derive(Clone)]
pub struct SharedTerminal {
    pub parser: Arc<Mutex<Parser>>,
    raw_history: Arc<Mutex<VecDeque<u8>>>,
// === START: [2026-11-30] Поле ansi_norm в SharedTerminal ===
    ansi_norm: Arc<Mutex<AnsiNormalizer>>,
// === END: [2026-11-30] Поле ansi_norm в SharedTerminal ===
// === START: [2026-11-30] Поле timestamps в SharedTerminal ===
    timestamps: Arc<Mutex<LineTimestamps>>,
// === END: [2026-11-30] Поле timestamps в SharedTerminal ===
    output_seq: Arc<AtomicU64>,
    last_output_ms: Arc<AtomicU64>,
    progress: Arc<Mutex<Option<(f32, Instant)>>>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    hl_cache: Arc<Mutex<HighlightCache>>,
// === START: [2026-12-18] Отслеживание CWD терминала через OSC 7 ===
    osc7_cwd: Arc<Mutex<Option<String>>>,
// === END: [2026-12-18] Отслеживание CWD терминала через OSC 7 ===
}

impl SharedTerminal {
    pub fn new(cols: u16, rows: u16) -> Self {
        let sb = GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed);
        Self {
            parser: Arc::new(Mutex::new(Parser::new(nz_u16(rows), nz_u16(cols), sb))),
            raw_history: Arc::new(Mutex::new(VecDeque::with_capacity(16 * 1024))),
// === START: [2026-11-30] Инициализация ansi_norm и timestamps в SharedTerminal::new ===
            ansi_norm: Arc::new(Mutex::new(AnsiNormalizer::default())),
            timestamps: Arc::new(Mutex::new(LineTimestamps::default())),
// === END: [2026-11-30] Инициализация ansi_norm и timestamps в SharedTerminal::new ===
            output_seq: Arc::new(AtomicU64::new(0)),
            last_output_ms: Arc::new(AtomicU64::new(now_millis())),
            progress: Arc::new(Mutex::new(None)),
            repaint_ctx: Arc::new(Mutex::new(None)),
            hl_cache: Arc::new(Mutex::new(HighlightCache::default())),
            osc7_cwd: Arc::new(Mutex::new(None)),
        }
    }

// === START: [2026-11-30] Лёгкая заглушка SharedTerminal для RDP-вкладок (без лишнего scrollback буфера) ===
    pub fn empty_stub() -> Self {
        Self {
            parser: Arc::new(Mutex::new(Parser::new(nz_u16(1), nz_u16(1), 0))),
            raw_history: Arc::new(Mutex::new(VecDeque::new())),
// === START: [2026-11-30] Инициализация ansi_norm и timestamps в SharedTerminal::empty_stub ===
            ansi_norm: Arc::new(Mutex::new(AnsiNormalizer::default())),
            timestamps: Arc::new(Mutex::new(LineTimestamps::default())),
// === END: [2026-11-30] Инициализация ansi_norm и timestamps в SharedTerminal::empty_stub ===
            output_seq: Arc::new(AtomicU64::new(0)),
            last_output_ms: Arc::new(AtomicU64::new(now_millis())),
            progress: Arc::new(Mutex::new(None)),
            repaint_ctx: Arc::new(Mutex::new(None)),
            hl_cache: Arc::new(Mutex::new(HighlightCache::default())),
            osc7_cwd: Arc::new(Mutex::new(None)),
        }
    }
// === END: [2026-11-30] Лёгкая заглушка SharedTerminal для RDP-вкладок (без лишнего scrollback буфера) ===

    pub fn set_repaint_ctx(&self, ctx: &egui::Context) {
        if let Ok(mut guard) = self.repaint_ctx.try_lock() {
            if guard.is_none() {
                *guard = Some(ctx.clone());
            }
        }
    }

// === START: [2026-11-30] Немедленное пробуждение UI при изменении состояния сессии ===
    pub fn request_repaint(&self) {
        if let Ok(ctx_guard) = self.repaint_ctx.try_lock() {
            if let Some(ctx) = ctx_guard.as_ref() {
                ctx.request_repaint();
            }
        }
    }
// === END: [2026-11-30] Немедленное пробуждение UI при изменении состояния сессии ===

    pub fn get_or_compute_highlights(
        &self,
        screen: &vt100::Screen,
        rows: u16,
        cols: u16,
        scrollback: usize,
        cfg: &crate::profile::HighlightSettings,
    ) -> Arc<Vec<Option<Vec<Option<Color32>>>>> {
        let seq = self.output_seq();
        let sig = highlight_settings_sig(cfg);
        if let Ok(cache) = self.hl_cache.lock() {
            if cache.seq == seq
                && cache.scrollback == scrollback
                && cache.cols == cols
                && cache.rows == rows
                && cache.settings_sig == sig
                && cache.rows_hl.len() == rows as usize
            {
                return Arc::clone(&cache.rows_hl);
            }
        }

        let mut rows_hl = Vec::with_capacity(rows as usize);
        let mut row_chars = Vec::with_capacity(cols as usize);
        for r in 0..rows {
            row_chars.clear();
            let mut has_non_space = false;
            for c in 0..cols {
// === START: [2026-11-30] Проверка has_contents() чтобы избежать аллокаций на пустых ячейках ===
                let ch = screen
                    .cell(r, c)
                    .filter(|cell| cell.has_contents())
                    .and_then(|cell| cell.contents().chars().next())
                    .unwrap_or(' ');
// === END: [2026-11-30] Проверка has_contents() чтобы избежать аллокаций на пустых ячейках ===
                if ch != ' ' {
                    has_non_space = true;
                }
                row_chars.push(ch);
            }
            if has_non_space {
                rows_hl.push(Some(compute_row_highlights(&row_chars, cfg)));
            } else {
                rows_hl.push(None);
            }
        }
        let arc_rows = Arc::new(rows_hl);
        if let Ok(mut cache) = self.hl_cache.lock() {
            cache.seq = seq;
            cache.scrollback = scrollback;
            cache.cols = cols;
            cache.rows = rows;
            cache.settings_sig = sig;
            cache.rows_hl = Arc::clone(&arc_rows);
        }
        arc_rows
    }

// === START: [2026-11-27] Поддержка ответов на ANSI-запросы терминала (DSR ESC[6n, ESC[5n, DA ESC[c) для MikroTik RouterOS ===
    pub fn write_bytes(&self, bytes: &[u8]) {
        let _ = self.write_bytes_with_replies(bytes);
    }

    pub fn write_bytes_with_replies(&self, bytes: &[u8]) -> Vec<u8> {
// === START: [2026-11-30] Нормализация CSI-последовательностей до сохранения в raw_history и разбора vt100 ===
        let (normalized, was_norm_idle): (Cow<'_, [u8]>, bool) =
            if let Ok(mut norm) = self.ansi_norm.lock() {
                let idle = norm.is_idle();
                let res = match norm.normalize(bytes) {
                    Cow::Borrowed(_) => Cow::Borrowed(bytes),
                    Cow::Owned(v) => Cow::Owned(v),
                };
                (res, idle)
            } else {
                (Cow::Borrowed(bytes), true)
            };
        let data: &[u8] = normalized.as_ref();
        if let Some(cwd) = parse_osc7_cwd(data) {
            if let Ok(mut g) = self.osc7_cwd.lock() {
                *g = Some(cwd);
            }
        }

        let now_sec = Local::now().timestamp();
        let need_raw_ts = if !data.is_empty() && was_norm_idle {
            self.timestamps
                .lock()
                .map(|mut ts| {
                    if ts.last_raw_ts_sec != now_sec {
                        ts.last_raw_ts_sec = now_sec;
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false)
        } else {
            false
        };

        if let Ok(mut hist) = self.raw_history.lock() {
            if need_raw_ts {
                hist.extend(format!("\x1b]7770;T;{}\x07", now_sec).as_bytes());
            }
            hist.extend(data);
// === START: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
            trim_raw_history(&mut hist, max_raw_history_bytes());
// === END: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
        }

        let sb_cap = GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed);
        let mut replies = Vec::new();
        if let (Ok(mut parser), Ok(mut ts)) = (self.parser.lock(), self.timestamps.lock()) {
            let mut i = 0usize;
            let mut processed_up_to = 0usize;
            while i < data.len() {
                if data[i] == 0x1b && i + 1 < data.len() && data[i + 1] == b'[' {
                    let rest = &data[i + 2..];
                    let matched: Option<(usize, u8)> = if rest.starts_with(b"6n") {
                        Some((4, 1)) // CPR: ESC[row;colR
                    } else if rest.starts_with(b"?6n") {
                        Some((5, 2)) // DECXCPR: ESC[?row;colR
                    } else if rest.starts_with(b"5n") {
                        Some((4, 3)) // DSR: ESC[0n
                    } else if rest.starts_with(b"0c") {
                        Some((4, 4)) // Primary DA
                    } else if rest.starts_with(b"c") {
                        Some((3, 4)) // Primary DA
                    } else if rest.starts_with(b">0c") {
                        Some((5, 5)) // Secondary DA
                    } else if rest.starts_with(b">c") {
                        Some((4, 5)) // Secondary DA
                    } else {
                        None
                    };

                    if let Some((qlen, kind)) = matched {
                        process_chunk_tracking_scroll(
                            &mut parser,
                            &mut ts,
                            &data[processed_up_to..i + qlen],
                            now_sec,
                            sb_cap,
                        );
                        processed_up_to = i + qlen;
                        let (row, col) = parser.screen().cursor_position();
                        match kind {
                            1 => replies.extend_from_slice(
                                format!("\x1b[{};{}R", row + 1, col + 1).as_bytes(),
                            ),
                            2 => replies.extend_from_slice(
                                format!("\x1b[?{};{}R", row + 1, col + 1).as_bytes(),
                            ),
                            3 => replies.extend_from_slice(b"\x1b[0n"),
                            4 => replies.extend_from_slice(b"\x1b[?1;2c"),
                            5 => replies.extend_from_slice(b"\x1b[>0;10;1c"),
                            _ => {}
                        }
                        i += qlen;
                        continue;
                    }
                }
                i += 1;
            }
            if processed_up_to < data.len() {
                process_chunk_tracking_scroll(
                    &mut parser,
                    &mut ts,
                    &data[processed_up_to..],
                    now_sec,
                    sb_cap,
                );
            }
        }
// === END: [2026-11-30] Запись маркеров времени в raw_history и трекинг скролла ===

        self.output_seq.fetch_add(1, Ordering::Relaxed);
        self.last_output_ms.store(now_millis(), Ordering::Relaxed);

        if let Some(p_update) = parse_terminal_progress(data) {
            if let Ok(mut pr) = self.progress.lock() {
                *pr = p_update.map(|v| (v, Instant::now()));
            }
        }

        if !data.is_empty() {
            if let Ok(ctx_guard) = self.repaint_ctx.try_lock() {
                if let Some(ctx) = ctx_guard.as_ref() {
                    ctx.request_repaint();
                }
            }
        }
// === END: [2026-11-30] Нормализация CSI-последовательностей до сохранения в raw_history и разбора vt100 ===

        replies
    }
// === END: [2026-11-27] Поддержка ответов на ANSI-запросы терминала (DSR ESC[6n, ESC[5n, DA ESC[c) для MikroTik RouterOS ===

    pub fn output_seq(&self) -> u64 {
        self.output_seq.load(Ordering::Relaxed)
    }

    pub fn last_output_elapsed_ms(&self) -> u64 {
        now_millis().saturating_sub(self.last_output_ms.load(Ordering::Relaxed))
    }

    pub fn current_progress(&self) -> Option<f32> {
        let mut pr = self.progress.lock().ok()?;
        if let Some((val, ts)) = *pr {
            // Сбрасываем прогресс-бар через 4 секунды после 100% или через 12 секунд тишины
            let ttl = if val >= 0.999 { 3 } else { 12 };
            if ts.elapsed().as_secs() >= ttl {
                *pr = None;
                return None;
            }
            return Some(val);
        }
        None
    }

    pub fn clear_progress(&self) {
        if let Ok(mut pr) = self.progress.lock() {
            *pr = None;
        }
    }

    pub fn last_non_empty_line(&self) -> Option<String> {
        self.get_recent_lines(1).into_iter().last()
    }
// === END: [2026-11-27] Трекинг активности (output_seq), времени вывода и прогресса команд в SharedTerminal ===

    pub fn resize(&self, rows: u16, cols: u16) {
        if rows == 0 || cols == 0 {
            return;
        }
        if let Ok(mut parser) = self.parser.lock() {
            let (cur_rows_nz, cur_cols_nz) = parser.screen().size();
            let (cur_rows, cur_cols) = (cur_rows_nz.get(), cur_cols_nz.get());
            if cur_rows == rows && cur_cols == cols {
                return;
            }
// === START: [2026-11-27] Пересчёт экрана из raw_history при изменении ширины ИЛИ высоты (чтобы нижние split-панели не обрезали курсор) ===
            // Если изменился размер и мы в обычном режиме (не mc/vim), пересчитываем переносы и позицию экрана!
            if (cur_cols != cols || cur_rows != rows) && !parser.screen().alternate_screen() {
// === END: [2026-11-27] Пересчёт экрана из raw_history при изменении ширины ИЛИ высоты (чтобы нижние split-панели не обрезали курсор) ===
                let history_snapshot: Vec<u8> = self
                    .raw_history
                    .lock()
                    .map(|h| h.iter().copied().collect())
                    .unwrap_or_default();
                if !history_snapshot.is_empty() {
                    let sb = GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed);
// === START: [2026-12-18] Сброс устаревших DECSTBM и origin_mode после реплея raw_history при resize ===
                    let sanitized = sanitize_decstbm_for_resize_replay(&history_snapshot);
                    let mut new_parser = Parser::new(nz_u16(rows), nz_u16(cols), sb);
                    let mut new_ts = LineTimestamps::default();
                    let fallback_sec = Local::now().timestamp();
                    replay_history_with_timestamps(
                        sanitized.as_ref(),
                        &mut new_parser,
                        &mut new_ts,
                        fallback_sec,
                        sb,
                    );
                    if !new_parser.screen().alternate_screen() {
                        let (cur_r, cur_c) = new_parser.screen().cursor_position();
                        let saved_sb = new_parser.screen().scrollback();
                        new_parser.process(
                            format!("\x1b[?6l\x1b[r\x1b[{};{}H", cur_r + 1, cur_c + 1).as_bytes(),
                        );
                        new_parser.screen_mut().set_scrollback(saved_sb);
                    }
                    *parser = new_parser;
                    if let Ok(mut ts) = self.timestamps.lock() {
                        *ts = new_ts;
                    }
                    self.output_seq.fetch_add(1, Ordering::Relaxed);
                    return;
// === END: [2026-12-18] Сброс устаревших DECSTBM и origin_mode после реплея raw_history при resize ===
                }
            }
            parser.set_size(nz_u16(rows), nz_u16(cols));
        }
    }

// === START: [2026-11-30] Методы фиксации времени запуска команды (Enter) и выборки меток для видимых строк ===
    pub fn mark_command_timestamp(&self) {
        let now_sec = Local::now().timestamp();
        let marked = if let (Ok(parser), Ok(mut ts)) = (self.parser.lock(), self.timestamps.lock()) {
            mark_command_on_parser(&parser, &mut ts, now_sec)
        } else {
            false
        };
        if marked {
            if let Ok(mut hist) = self.raw_history.lock() {
                hist.extend(format!("\x1b]7770;C;{}\x07", now_sec).as_bytes());
                trim_raw_history(&mut hist, max_raw_history_bytes());
            }
        }
    }

    pub fn visible_line_stamps(&self, rows: u16, scrollback_offset: usize) -> Vec<Option<LineStamp>> {
        let Ok(ts) = self.timestamps.lock() else {
            return vec![None; rows as usize];
        };
        (0..rows as usize)
            .map(|r| {
                (ts.total_scrolled + r as u64)
                    .checked_sub(scrollback_offset as u64)
                    .and_then(|abs_row| ts.stamps.get(&abs_row).copied())
            })
            .collect()
    }
// === END: [2026-11-30] Методы фиксации времени запуска команды (Enter) и выборки меток для видимых строк ===

    pub fn size(&self) -> (u16, u16) {
        if let Ok(parser) = self.parser.lock() {
            let (r, c) = parser.screen().size();
            (r.get(), c.get())
        } else {
            (30, 100)
        }
    }

    /// Получение последних видимых непустых строк экрана для сохранения между сессиями
// === START: [2026-11-27] Склейка перенесённых строк (row_wrapped) в get_recent_lines ===
    pub fn get_recent_lines(&self, max_lines: usize) -> Vec<String> {
        let Ok(mut parser) = self.parser.lock() else {
            return Vec::new();
        };
        let old_sb = parser.screen().scrollback();
        if old_sb > 0 {
            parser.screen_mut().set_scrollback(0);
        }
        let screen = parser.screen();
        let (rows_nz, cols_nz) = screen.size();
        let (rows, cols) = (rows_nz.get(), cols_nz.get());
        let mut lines = Vec::new();
        let mut current = String::new();
        for r in 0..rows {
            let mut row_str = String::new();
            for c in 0..cols {
                if let Some(cell) = screen.cell(r, c) {
                    if cell.has_contents() {
                        row_str.push_str(cell.contents());
                    } else {
                        row_str.push(' ');
                    }
                }
            }
            if screen.row_wrapped(r) && r + 1 < rows {
                current.push_str(&row_str);
            } else {
                current.push_str(&row_str);
                let trimmed = current.trim_end().to_string();
                if !trimmed.is_empty() {
                    lines.push(trimmed);
                }
                current.clear();
            }
        }
        if old_sb > 0 {
            parser.screen_mut().set_scrollback(old_sb);
        }
        if lines.len() > max_lines {
            lines.split_off(lines.len() - max_lines)
        } else {
            lines
        }
    }
// === END: [2026-11-27] Склейка перенесённых строк (row_wrapped) в get_recent_lines ===

// === START: [2026-12-04] Чтение полной истории (включая scrollback) в пределах scrollback_lines ===
    pub fn get_history_lines(&self, max_lines: usize) -> Vec<String> {
        if max_lines == 0 {
            return Vec::new();
        }
        let Ok(mut parser) = self.parser.lock() else {
            return Vec::new();
        };
        let saved_sb = parser.screen().scrollback();
        let is_alt = parser.screen().alternate_screen();
        let (rows_nz, cols_nz) = parser.screen().size();
        let (rows, cols) = (rows_nz.get(), cols_nz.get());
        if rows == 0 || cols == 0 {
            return Vec::new();
        }

        let max_sb = if is_alt {
            0
        } else {
            parser.screen_mut().set_scrollback(usize::MAX);
            parser.screen().scrollback()
        };
        let total_rows = max_sb + (rows as usize);
        let start_phys = total_rows.saturating_sub(max_lines.saturating_mul(2).max(rows as usize));

        let mut lines = Vec::new();
        let mut current = String::new();
        let mut phys = start_phys;
        while phys < total_rows {
            let (vis_start, vis_end) = if phys < max_sb {
                let sb = max_sb - phys;
                parser.screen_mut().set_scrollback(sb);
                let chunk = (rows as usize).min(total_rows - phys);
                (0usize, chunk)
            } else {
                parser.screen_mut().set_scrollback(0);
                (phys - max_sb, rows as usize)
            };
            let screen = parser.screen();
            for (offset, vis_r) in (vis_start..vis_end).enumerate() {
                let cur_phys = phys + offset;
                let mut row_str = String::with_capacity(cols as usize);
                for c in 0..cols {
                    if let Some(cell) = screen.cell(vis_r as u16, c) {
                        if cell.is_wide_continuation() {
                            continue;
                        }
                        if cell.has_contents() {
                            row_str.push_str(cell.contents());
                        } else {
                            row_str.push(' ');
                        }
                    }
                }
                if screen.row_wrapped(vis_r as u16) && cur_phys + 1 < total_rows {
                    current.push_str(&row_str);
                } else {
                    current.push_str(&row_str);
                    let trimmed = current.trim_end().to_string();
                    if !trimmed.is_empty() {
                        lines.push(trimmed);
                    }
                    current.clear();
                }
            }
            phys += vis_end - vis_start;
        }
        parser.screen_mut().set_scrollback(saved_sb);
        if lines.len() > max_lines {
            lines.split_off(lines.len() - max_lines)
        } else {
            lines
        }
    }
}
// === END: [2026-12-04] Чтение полной истории (включая scrollback) в пределах scrollback_lines ===

// === START: [2026-12-08] Сохранение и восстановление истории с точными метками времени, флагом команды и SGR-цветами ===
pub fn is_history_banner_line(s: &str) -> bool {
    let t = s.trim();
    t == "--- [История прошлой сессии] ---"
        || t == "--- [Новая сессия] ---"
        || t == "─── [История прошлой сессии] ───"
        || t == "─── [Новая сессия] ───"
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CellSgrAttr {
    fg: VtColor,
    bg: VtColor,
    bold: bool,
    underline: bool,
    inverse: bool,
}

impl Default for CellSgrAttr {
    fn default() -> Self {
        Self {
            fg: VtColor::Default,
            bg: VtColor::Default,
            bold: false,
            underline: false,
            inverse: false,
        }
    }
}

fn push_sgr_diff(out: &mut String, prev: CellSgrAttr, next: CellSgrAttr) {
    if prev == next {
        return;
    }
    if next == CellSgrAttr::default() {
        out.push_str("\x1b[0m");
        return;
    }
    let mut codes: Vec<String> = Vec::new();
    let need_reset = (prev.bold && !next.bold)
        || (prev.underline && !next.underline)
        || (prev.inverse && !next.inverse);
    if need_reset {
        codes.push("0".to_string());
    }
    if next.bold && (need_reset || !prev.bold) {
        codes.push("1".to_string());
    }
    if next.underline && (need_reset || !prev.underline) {
        codes.push("4".to_string());
    }
    if next.inverse && (need_reset || !prev.inverse) {
        codes.push("7".to_string());
    }
    if need_reset || prev.fg != next.fg {
        match next.fg {
            VtColor::Default => codes.push("39".to_string()),
            VtColor::Idx(i) if i < 8 => codes.push((30 + i).to_string()),
            VtColor::Idx(i) if i < 16 => codes.push((90 + (i - 8)).to_string()),
            VtColor::Idx(i) => codes.push(format!("38;5;{i}")),
            VtColor::Rgb(r, g, b) => codes.push(format!("38;2;{r};{g};{b}")),
        }
    }
    if need_reset || prev.bg != next.bg {
        match next.bg {
            VtColor::Default => codes.push("49".to_string()),
            VtColor::Idx(i) if i < 8 => codes.push((40 + i).to_string()),
            VtColor::Idx(i) if i < 16 => codes.push((100 + (i - 8)).to_string()),
            VtColor::Idx(i) => codes.push(format!("48;5;{i}")),
            VtColor::Rgb(r, g, b) => codes.push(format!("48;2;{r};{g};{b}")),
        }
    }
    if !codes.is_empty() {
        out.push_str("\x1b[");
        out.push_str(&codes.join(";"));
        out.push('m');
    }
}

#[derive(Debug, Clone)]
pub struct ActivePromptInput {
    pub prompt_prefix: String,
    pub typed_before_cursor: String,
    pub tail_after_cursor: String,
    pub cursor_row: u16,
    pub cursor_col: u16,
}

impl SharedTerminal {
    pub fn get_history_entries(&self, max_lines: usize) -> Vec<SavedHistoryLine> {
        if max_lines == 0 {
            return Vec::new();
        }
        let Ok(mut parser) = self.parser.lock() else {
            return Vec::new();
        };
        let Ok(ts_guard) = self.timestamps.lock() else {
            return Vec::new();
        };
        let saved_sb = parser.screen().scrollback();
        let is_alt = parser.screen().alternate_screen();
        let (rows_nz, cols_nz) = parser.screen().size();
        let (rows, cols) = (rows_nz.get(), cols_nz.get());
        if rows == 0 || cols == 0 {
            return Vec::new();
        }

        let max_sb = if is_alt {
            0
        } else {
            parser.screen_mut().set_scrollback(usize::MAX);
            parser.screen().scrollback()
        };
        let total_rows = max_sb + (rows as usize);
        let start_phys = total_rows.saturating_sub(max_lines.saturating_mul(2).max(rows as usize));

        let mut entries: Vec<SavedHistoryLine> = Vec::new();
        let mut cur_plain = String::new();
        let mut cur_cells: Vec<(String, CellSgrAttr)> = Vec::new();
        let mut cur_ts: Option<i64> = None;
        let mut cur_cmd = false;
        let mut phys = start_phys;

        while phys < total_rows {
            let (vis_start, vis_end) = if phys < max_sb {
                let sb = max_sb - phys;
                parser.screen_mut().set_scrollback(sb);
                let chunk = (rows as usize).min(total_rows - phys);
                (0usize, chunk)
            } else {
                parser.screen_mut().set_scrollback(0);
                (phys - max_sb, rows as usize)
            };
            let screen = parser.screen();
            for (offset, vis_r) in (vis_start..vis_end).enumerate() {
                let cur_phys = phys + offset;
                let abs_row = (ts_guard.total_scrolled + cur_phys as u64).checked_sub(max_sb as u64);
                if let Some(stamp) = abs_row.and_then(|ar| ts_guard.stamps.get(&ar)) {
                    if stamp.is_command {
                        cur_cmd = true;
                        cur_ts = Some(stamp.unix_secs);
                    } else if cur_ts.is_none() {
                        cur_ts = Some(stamp.unix_secs);
                    }
                }

                for c in 0..cols {
                    if let Some(cell) = screen.cell(vis_r as u16, c) {
                        if cell.is_wide_continuation() {
                            continue;
                        }
                        let ch_str = if cell.has_contents() {
                            cell.contents().to_string()
                        } else {
                            " ".to_string()
                        };
                        let attr = CellSgrAttr {
                            fg: cell.fgcolor(),
                            bg: cell.bgcolor(),
                            bold: cell.bold(),
                            underline: cell.underline(),
                            inverse: cell.inverse(),
                        };
                        cur_plain.push_str(&ch_str);
                        cur_cells.push((ch_str, attr));
                    }
                }

                if !(screen.row_wrapped(vis_r as u16) && cur_phys + 1 < total_rows) {
                    let trimmed = cur_plain.trim_end().to_string();
                    if !trimmed.is_empty() && !is_history_banner_line(&trimmed) {
                        while cur_cells
                            .last()
                            .is_some_and(|(s, a)| s == " " && *a == CellSgrAttr::default())
                        {
                            cur_cells.pop();
                        }
                        let has_custom_sgr = cur_cells
                            .iter()
                            .any(|(_, a)| *a != CellSgrAttr::default());
                        let fmt = if has_custom_sgr {
                            let mut sgr = String::with_capacity(trimmed.len() + 32);
                            let mut prev_attr = CellSgrAttr::default();
                            for (txt, attr) in &cur_cells {
                                push_sgr_diff(&mut sgr, prev_attr, *attr);
                                sgr.push_str(txt);
                                prev_attr = *attr;
                            }
                            if prev_attr != CellSgrAttr::default() {
                                sgr.push_str("\x1b[0m");
                            }
                            Some(sgr)
                        } else {
                            None
                        };
                        entries.push(SavedHistoryLine {
                            text: trimmed,
                            fmt,
                            ts: cur_ts.filter(|&t| t > 0),
                            cmd: cur_cmd,
                        });
                    }
                    cur_plain.clear();
                    cur_cells.clear();
                    cur_ts = None;
                    cur_cmd = false;
                }
            }
            phys += vis_end - vis_start;
        }
        parser.screen_mut().set_scrollback(saved_sb);
        if entries.len() > max_lines {
            entries.split_off(entries.len() - max_lines)
        } else {
            entries
        }
    }

    pub fn load_saved_history(&self, entries: &[SavedHistoryLine]) {
        let filtered: Vec<&SavedHistoryLine> = entries
            .iter()
            .filter(|e| !e.text.trim().is_empty() && !is_history_banner_line(&e.text))
            .collect();
        if filtered.is_empty() {
            return;
        }
        let mut buf: Vec<u8> = Vec::with_capacity(filtered.len() * 64 + 128);
        buf.extend_from_slice(
            b"\x1b]7770;T;0\x07\x1b[90m\xE2\x94\x80\xE2\x94\x80\xE2\x94\x80 [\xD0\x98\xD1\x81\xD1\x82\xD0\xBE\xD1\x80\xD0\xB8\xD1\x8F \xD0\xBF\xD1\x80\xD0\xBE\xD1\x88\xD0\xBB\xD0\xBE\xD0\xB9 \xD1\x81\xD0\xB5\xD1\x81\xD1\x81\xD0\xB8\xD0\xB8] \xE2\x94\x80\xE2\x94\x80\xE2\x94\x80\x1b[0m\r\n",
        );
        for e in &filtered {
            let sec = e.ts.unwrap_or(0);
            buf.extend_from_slice(format!("\x1b]7770;T;{sec}\x07").as_bytes());
            if let Some(fmt) = &e.fmt {
                buf.extend_from_slice(fmt.as_bytes());
                if !fmt.ends_with("\x1b[0m") {
                    buf.extend_from_slice(b"\x1b[0m");
                }
            } else {
                buf.extend_from_slice(e.text.as_bytes());
            }
            if e.cmd && sec > 0 {
                buf.extend_from_slice(format!("\x1b]7770;C;{sec}\x07").as_bytes());
            }
            buf.extend_from_slice(b"\r\n");
        }
        buf.extend_from_slice(
            b"\x1b]7770;T;0\x07\x1b[90m\xE2\x94\x80\xE2\x94\x80\xE2\x94\x80 [\xD0\x9D\xD0\xBE\xD0\xB2\xD0\xB0\xD1\x8F \xD1\x81\xD0\xB5\xD1\x81\xD1\x81\xD0\xB8\xD1\x8F] \xE2\x94\x80\xE2\x94\x80\xE2\x94\x80\x1b[0m\r\n",
        );

        if let Ok(mut hist) = self.raw_history.lock() {
            hist.extend(&buf);
            trim_raw_history(&mut hist, max_raw_history_bytes());
        }
        let restored_count = filtered.len() + 2;
        let sb_cap = GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed);
        if let (Ok(mut parser), Ok(mut ts)) = (self.parser.lock(), self.timestamps.lock()) {
            replay_history_with_timestamps(&buf, &mut parser, &mut ts, 0, sb_cap);
            ts.restored_preview_lines = restored_count;
            ts.restored_pushed_to_sb = false;
        }
        self.output_seq.fetch_add(1, Ordering::Relaxed);
        self.request_repaint();
    }

    pub fn extract_active_prompt_input(&self, exclude_csv: &str) -> Option<ActivePromptInput> {
        let Ok(parser) = self.parser.lock() else {
            return None;
        };
        let screen = parser.screen();
        let sb = screen.scrollback();
        if screen.alternate_screen() || screen.hide_cursor() {
            return None;
        }
        let (rows_nz, cols_nz) = screen.size();
        let (rows, cols) = (rows_nz.get(), cols_nz.get());
        let (cur_row, cur_col) = screen.cursor_position();
        let vis_cur_row = (cur_row as usize) + sb;
        if vis_cur_row >= (rows as usize) || cur_col >= cols {
            return None;
        }
        let sb_u16 = sb as u16;

        let mut start_r = cur_row;
        while start_r > 0 && screen.row_wrapped(start_r + sb_u16 - 1) {
            start_r -= 1;
        }
        let mut end_r = cur_row;
        while ((end_r as usize) + sb + 1) < (rows as usize) && screen.row_wrapped(end_r + sb_u16) {
            end_r += 1;
        }

        let mut before_cursor = String::new();
        let mut after_cursor = String::new();
        for r in start_r..=end_r {
            for c in 0..cols {
                let ch_str = screen
                    .cell(r + sb_u16, c)
                    .filter(|cell| !cell.is_wide_continuation())
                    .map(|cell| {
                        if cell.has_contents() {
                            cell.contents().to_string()
                        } else {
                            " ".to_string()
                        }
                    })
                    .unwrap_or_default();
                if r < cur_row || (r == cur_row && c < cur_col) {
                    before_cursor.push_str(&ch_str);
                } else {
                    after_cursor.push_str(&ch_str);
                }
            }
        }

        let lower_before = before_cursor.to_lowercase();
        if lower_before.contains("password:")
            || lower_before.contains("passphrase")
            || lower_before.contains("пароль:")
        {
            return None;
        }

        let mut best_split: Option<usize> = None;
        for sep in ["# ", "$ ", "% ", "> "] {
            if let Some(pos) = before_cursor.find(sep) {
                let prefix = before_cursor[..pos + sep.len()].trim_end();
                let excluded = exclude_csv
                    .split(',')
                    .map(|s| s.trim())
                    .any(|ex| !ex.is_empty() && prefix.ends_with(ex));
                if !excluded {
                    best_split = Some(pos + sep.len());
                    break;
                }
            }
        }
        if best_split.is_none() && before_cursor.contains(":\\") {
            if let Some(pos) = before_cursor.find('>') {
                best_split = Some(pos + 1);
            }
        }
        let split_idx = best_split?;
        let prompt_prefix = before_cursor[..split_idx].to_string();
        let typed_before_cursor = before_cursor[split_idx..].to_string();
        let tail_after_cursor = after_cursor.trim_end().to_string();

        Some(ActivePromptInput {
            prompt_prefix,
            typed_before_cursor,
            tail_after_cursor,
            cursor_row: cur_row + sb_u16,
            cursor_col: cur_col,
        })
    }
// === END: [2026-12-08] Сохранение и восстановление истории с точными метками времени, флагом команды и SGR-цветами ===
// === END: [2026-11-27] Реализация Reflow при изменении ширины и сохранения истории экрана ===

// === START: [2026-12-04] Привязка выделения к абсолютным строкам (total_scrolled) ===
    pub fn total_scrolled(&self) -> u64 {
        self.timestamps.lock().map(|t| t.total_scrolled).unwrap_or(0)
    }

    pub fn viewport_row_to_abs(&self, row: usize) -> i64 {
        let total = self.total_scrolled() as i64;
        let sb = self
            .parser
            .lock()
            .map(|p| p.screen().scrollback())
            .unwrap_or(0) as i64;
        total + (row as i64) - sb
    }
// === END: [2026-12-04] Привязка выделения к абсолютным строкам (total_scrolled) ===

// === START: [2026-11-30] Выделение слова по двойному клику, логической строки по тройному и склейка row_wrapped при копировании ===
    pub fn word_range_at(&self, row: usize, col: usize) -> Option<((i64, usize), (i64, usize))> {
        let total_scrolled = self.total_scrolled() as i64;
        let Ok(parser) = self.parser.lock() else {
            return None;
        };
        let screen = parser.screen();
        let base_abs = total_scrolled - (screen.scrollback() as i64);
        let (rows_nz, cols_nz) = screen.size();
        let (rows, cols) = (rows_nz.get() as usize, cols_nz.get() as usize);
        if row >= rows || col >= cols {
            return None;
        }

        let mut c = col;
        if let Some(cell) = screen.cell(row as u16, c as u16) {
            if cell.is_wide_continuation() && c > 0 {
                c -= 1;
            }
        }

        let target = cell_sel_class(screen, row, c);
        let mut start = (row, c);
        while let Some((nr, nc)) = step_prev_in_logical_line(screen, cols, start.0, start.1) {
            if cell_sel_class(screen, nr, nc) == target {
                start = (nr, nc);
            } else {
                break;
            }
        }

        let mut end = (row, c);
        while let Some((nr, nc)) = step_next_in_logical_line(screen, rows, cols, end.0, end.1) {
            if cell_sel_class(screen, nr, nc) == target {
                end = (nr, nc);
            } else {
                break;
            }
        }

        // Клик по пустому пространству справа от текста не должен выделять пустой хвост строки
        if target == SelCellClass::Space
            && end.1 == cols - 1
            && !screen.row_wrapped(end.0 as u16)
        {
            return None;
        }

// === START: [2026-11-30] Обрезка хвостовых '.' и ':' на конце слова при двойном клике ===
        if target == SelCellClass::Word {
            while end > start {
                let Some(end_ch) = cell_first_char(screen, end.0, end.1) else {
                    break;
                };
                let Some((pr, pc)) = step_prev_in_logical_line(screen, cols, end.0, end.1) else {
                    break;
                };
                let prev_ch = cell_first_char(screen, pr, pc);
                let trim = match end_ch {
                    '.' => !matches!(prev_ch, Some('.' | '/')),
                    ':' => !matches!(prev_ch, Some(':')),
                    _ => false,
                };
                if trim {
                    end = (pr, pc);
                } else {
                    break;
                }
            }
        }
// === END: [2026-11-30] Обрезка хвостовых '.' и ':' на конце слова при двойном клике ===

        if let Some(cell) = screen.cell(end.0 as u16, end.1 as u16) {
            if cell.is_wide() && end.1 + 1 < cols {
                end.1 += 1;
            }
        }
        Some((
            (base_abs + start.0 as i64, start.1),
            (base_abs + end.0 as i64, end.1),
        ))
    }

    pub fn logical_line_range_at(&self, row: usize) -> Option<((i64, usize), (i64, usize))> {
        let total_scrolled = self.total_scrolled() as i64;
        let Ok(parser) = self.parser.lock() else {
            return None;
        };
        let screen = parser.screen();
        let base_abs = total_scrolled - (screen.scrollback() as i64);
        let (rows_nz, cols_nz) = screen.size();
        let (rows, cols) = (rows_nz.get() as usize, cols_nz.get() as usize);
        if row >= rows || cols == 0 {
            return None;
        }

        let mut start_r = row;
        while start_r > 0 && screen.row_wrapped((start_r - 1) as u16) {
            start_r -= 1;
        }

        let mut end_r = row;
        while end_r + 1 < rows && screen.row_wrapped(end_r as u16) {
            end_r += 1;
        }

        for r in (start_r..=end_r).rev() {
            for c in (0..cols).rev() {
                if let Some(cell) = screen.cell(r as u16, c as u16) {
                    if cell.has_contents() && cell.contents().chars().any(|ch| !ch.is_whitespace()) {
                        let end_c = if cell.is_wide() {
                            (c + 1).min(cols - 1)
                        } else {
                            c
                        };
                        return Some((
                            (base_abs + start_r as i64, 0),
                            (base_abs + r as i64, end_c),
                        ));
                    }
                }
            }
        }
        None
    }

// === START: [2026-12-04] Копирование выделения по абсолютным номерам строк (с учётом scrollback) ===
    pub fn get_selected_text(&self, start: (i64, usize), end: (i64, usize)) -> String {
        let total_scrolled = self.total_scrolled() as i64;
        let Ok(mut parser) = self.parser.lock() else {
            return String::new();
        };
        let saved_sb = parser.screen().scrollback();
        let is_alt = parser.screen().alternate_screen();
        let (rows_nz, cols_nz) = parser.screen().size();
        let (rows, cols) = (rows_nz.get() as usize, cols_nz.get() as usize);
        if rows == 0 || cols == 0 {
            return String::new();
        }

        let max_sb = if is_alt {
            0
        } else {
            parser.screen_mut().set_scrollback(usize::MAX);
            let m = parser.screen().scrollback();
            parser.screen_mut().set_scrollback(saved_sb);
            m
        };
        let min_abs = total_scrolled - (max_sb as i64);
        let max_abs = total_scrolled + (rows as i64) - 1;

        let (s_pos, e_pos) = if start <= end { (start, end) } else { (end, start) };
        let from_abs = s_pos.0.max(min_abs);
        let to_abs = e_pos.0.min(max_abs);
        if from_abs > to_abs {
            return String::new();
        }

        let mut cur_sb = saved_sb;
        let mut out = String::new();

        for abs_r in from_abs..=to_abs {
            let (needed_sb, vis_r) = if abs_r >= total_scrolled {
                (0usize, (abs_r - total_scrolled) as usize)
            } else {
                ((total_scrolled - abs_r) as usize, 0usize)
            };
            if cur_sb != needed_sb {
                parser.screen_mut().set_scrollback(needed_sb);
                cur_sb = needed_sb;
            }
            let screen = parser.screen();
            let col_start = if abs_r == s_pos.0 {
                s_pos.1.min(cols - 1)
            } else {
                0
            };
            let col_end = if abs_r == e_pos.0 {
                e_pos.1.min(cols - 1)
            } else {
                cols - 1
            };

            let mut line_str = String::new();
            for c in col_start..=col_end {
                if let Some(cell) = screen.cell(vis_r as u16, c as u16) {
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    if cell.has_contents() {
                        line_str.push_str(cell.contents());
                    } else {
                        line_str.push(' ');
                    }
                }
            }
            let is_wrapped =
                screen.row_wrapped(vis_r as u16) && abs_r < e_pos.0 && col_end == cols - 1;
            if is_wrapped {
                out.push_str(&line_str);
            } else {
                out.push_str(line_str.trim_end());
                if abs_r < e_pos.0 {
                    out.push('\n');
                }
            }
        }
        if cur_sb != saved_sb {
            parser.screen_mut().set_scrollback(saved_sb);
        }
        out
    }
// === END: [2026-12-04] Копирование выделения по абсолютным номерам строк (с учётом scrollback) ===
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SelCellClass {
    Word,
    Space,
    Punct,
}

#[inline]
fn is_terminal_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':' | '~' | '@' | '+' | '%')
}

// === START: [2026-11-30] Обрезка хвостовых '.' и ':' на конце слова при двойном клике ===
fn cell_first_char(screen: &vt100::Screen, r: usize, c: usize) -> Option<char> {
    let mut cell = screen.cell(r as u16, c as u16)?;
    if cell.is_wide_continuation() && c > 0 {
        cell = screen.cell(r as u16, (c - 1) as u16)?;
    }
    if !cell.has_contents() {
        return None;
    }
    cell.contents().chars().next()
}
// === END: [2026-11-30] Обрезка хвостовых '.' и ':' на конце слова при двойном клике ===

fn cell_sel_class(screen: &vt100::Screen, r: usize, c: usize) -> SelCellClass {
    match cell_first_char(screen, r, c) {
        None => SelCellClass::Space,
        Some(ch) if ch.is_whitespace() => SelCellClass::Space,
        Some(ch) if is_terminal_word_char(ch) => SelCellClass::Word,
        Some(_) => SelCellClass::Punct,
    }
}

fn step_prev_in_logical_line(
    screen: &vt100::Screen,
    cols: usize,
    r: usize,
    c: usize,
) -> Option<(usize, usize)> {
    if c > 0 {
        Some((r, c - 1))
    } else if r > 0 && screen.row_wrapped((r - 1) as u16) {
        Some((r - 1, cols - 1))
    } else {
        None
    }
}

fn step_next_in_logical_line(
    screen: &vt100::Screen,
    rows: usize,
    cols: usize,
    r: usize,
    c: usize,
) -> Option<(usize, usize)> {
    if c + 1 < cols {
        Some((r, c + 1))
    } else if r + 1 < rows && screen.row_wrapped(r as u16) {
        Some((r + 1, 0))
    } else {
        None
    }
}
// === END: [2026-11-30] Выделение слова по двойному клику, логической строки по тройному и склейка row_wrapped при копировании ===
// === START: [2026-11-27] Парсер OSC 9;4 и процентов (dnf/apt/curl/rsync) для прогресса на вкладке ===
fn parse_terminal_progress(bytes: &[u8]) -> Option<Option<f32>> {
    let s = std::str::from_utf8(bytes).ok()?;

    // 1. Стандарт OSC 9;4;<state>;<pct>
    if let Some(pos) = s.rfind("\x1b]9;4;") {
        let rest = &s[pos + 6..];
        let end = rest.find('\x07').or_else(|| rest.find("\x1b\\")).unwrap_or(rest.len());
        let payload = &rest[..end];
        let mut parts = payload.split(';');
        if let Some(state) = parts.next() {
            match state {
                "0" => return Some(None),
                "1" | "2" | "4" => {
                    if let Some(pct_str) = parts.next() {
                        if let Ok(pct) = pct_str.trim().parse::<u32>() {
                            return Some(Some((pct.min(100) as f32) / 100.0));
                        }
                    }
                }
                _ => {}
            }
        }
    }

// === START: [2026-11-27] Фильтрация ложных процентов (ping packet loss, df, top) в parse_terminal_progress ===
    // 2. Эвристика для вывода команд вроде dnf, apt, yum, curl, wget, rsync (ищем последнее "<N>%")
    if let Some(pct_idx) = s.rfind('%') {
        let line_start = s[..pct_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_end = s[pct_idx..].find('\n').map(|i| pct_idx + i).unwrap_or(s.len());
        let line_lower = s[line_start..line_end].to_lowercase();

        let is_stats_line = [
            "packet loss",
            "loss",
            "used",
            "free",
            "idle",
            "cpu",
            "mem",
            "disk",
            "swap",
        ]
        .iter()
        .any(|kw| line_lower.contains(kw));

        if !is_stats_line {
            let prefix = &s[..pct_idx];
            let digits: String = prefix
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if !digits.is_empty() {
                let before_idx = prefix.len().saturating_sub(digits.len());
                let valid_prefix = before_idx == 0
                    || matches!(
                        prefix.as_bytes()[before_idx - 1],
                        b' ' | b'[' | b'(' | b'\t' | b'\r' | b'\n'
                    );
                if valid_prefix {
                    if let Ok(pct) = digits.parse::<u32>() {
                        if (1..=100).contains(&pct) {
                            return Some(Some((pct as f32) / 100.0));
                        }
                    }
                }
            }
        }
    }
// === END: [2026-11-27] Фильтрация ложных процентов (ping packet loss, df, top) в parse_terminal_progress ===

    None
}
// === END: [2026-11-27] Парсер OSC 9;4 и процентов (dnf/apt/curl/rsync) для прогресса на вкладке ===

// === START: [2026-11-27] Семантическая подсветка вывода терминала (IPv4, IPv6, MAC, URL, ошибки и статусы) ===
fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn match_ascii_ci(chars: &[char], pos: usize, pattern: &str) -> Option<usize> {
    let pb = pattern.as_bytes();
    if pb.is_empty() || pos + pb.len() > chars.len() {
        return None;
    }
    for (k, &b) in pb.iter().enumerate() {
        let c = chars[pos + k];
// === START: [2026-11-30] Использование eq_ignore_ascii_case (clippy) ===
        if !c.is_ascii() || !(c as u8).eq_ignore_ascii_case(&b) {
            return None;
        }
// === END: [2026-11-30] Использование eq_ignore_ascii_case (clippy) ===
    }
    let left_ok = pos == 0 || !is_ident_char(chars[pos - 1]);
    let right_ok = pos + pb.len() == chars.len() || !is_ident_char(chars[pos + pb.len()]);
    if left_ok && right_ok {
        Some(pos + pb.len())
    } else {
        None
    }
}

fn try_match_path_or_flag(chars: &[char], pos: usize) -> Option<usize> {
    let left_ok = pos == 0 || chars[pos - 1].is_whitespace() || matches!(chars[pos - 1], '(' | '[' | '"' | '\'' | '=');
    if !left_ok {
        return None;
    }
    let c = chars[pos];
    if c == '/' && pos + 1 < chars.len() && (chars[pos + 1].is_ascii_alphanumeric() || matches!(chars[pos + 1], '.' | '_' | '-')) {
        let mut end = pos + 1;
        while end < chars.len()
            && !chars[end].is_whitespace()
            && !matches!(chars[end], ')' | ']' | '"' | '\'' | '>' | ',' | ';')
        {
            end += 1;
        }
        if end - pos >= 3 {
            return Some(end);
        }
    } else if c == '-' && pos + 1 < chars.len() && (chars[pos + 1] == '-' || chars[pos + 1].is_ascii_alphabetic()) {
        let mut end = pos + 1;
        while end < chars.len()
            && (chars[end].is_ascii_alphanumeric() || matches!(chars[end], '-' | '_'))
        {
            end += 1;
        }
        if end - pos >= 2 {
            return Some(end);
        }
    }
    None
}

fn try_match_time(chars: &[char], pos: usize) -> Option<usize> {
    // HH:MM:SS or HH:MM:SS.mmm
    if pos + 8 > chars.len() {
        return None;
    }
    if pos > 0 && (chars[pos - 1].is_ascii_alphanumeric() || chars[pos - 1] == ':') {
        return None;
    }
    let is_2d = |p: usize| chars[p].is_ascii_digit() && chars[p + 1].is_ascii_digit();
    if !is_2d(pos) || chars[pos + 2] != ':' || !is_2d(pos + 3) || chars[pos + 5] != ':' || !is_2d(pos + 6) {
        return None;
    }
    let hh = (chars[pos] as u8 - b'0') * 10 + (chars[pos + 1] as u8 - b'0');
    let mm = (chars[pos + 3] as u8 - b'0') * 10 + (chars[pos + 4] as u8 - b'0');
    let ss = (chars[pos + 6] as u8 - b'0') * 10 + (chars[pos + 7] as u8 - b'0');
    if hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    let mut end = pos + 8;
    if end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
        end += 1;
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
    }
    if end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == ':') {
        return None;
    }
    Some(end)
}

fn try_match_number_unit(chars: &[char], pos: usize) -> Option<usize> {
    if pos > 0 && (chars[pos - 1].is_ascii_alphanumeric() || matches!(chars[pos - 1], '.' | ',' | ':' | '-' | '/')) {
        return None;
    }
    if try_match_time(chars, pos).is_some() {
        return None;
    }
    let mut cur = pos;
    while cur < chars.len() {
// === START: [2026-11-30] Объединение одинаковых веток в try_match_number_unit (clippy) ===
        if chars[cur].is_ascii_digit()
            || ((chars[cur] == '.' || chars[cur] == ',')
                && cur + 1 < chars.len()
                && chars[cur + 1].is_ascii_digit())
        {
            cur += 1;
        } else {
            break;
        }
// === END: [2026-11-30] Объединение одинаковых веток в try_match_number_unit (clippy) ===
    }
    if cur == pos {
        return None;
    }
    let mut unit_start = cur;
    if unit_start < chars.len() && chars[unit_start] == ' ' {
        unit_start += 1;
    }
    if unit_start == cur && unit_start < chars.len() && chars[unit_start] == '%' {
        return Some(unit_start + 1);
    }
    let mut matched_end: Option<usize> = None;
    for unit in [
        "bytes", "byte", "bits", "bit", "KiB", "MiB", "GiB", "TiB", "kbps", "Mbps", "Gbps", "bps",
        "pps", "fps", "GHz", "MHz", "kHz", "Hz", "sec", "min", "ms", "us", "ns", "KB", "MB", "GB",
        "TB", "hr", "B",
    ] {
        let ub = unit.as_bytes();
        if unit_start + ub.len() <= chars.len() {
            let matches_u = ub.iter().enumerate().all(|(k, &b)| {
                chars[unit_start + k].is_ascii()
                    && (chars[unit_start + k] as u8).eq_ignore_ascii_case(&b)
            });
            let end = unit_start + ub.len();
            if matches_u && (end == chars.len() || !chars[end].is_ascii_alphanumeric()) {
                matched_end = Some(end);
                break;
            }
        }
    }
    let mut end = matched_end?;
    // Optional rate suffix: /s, /sec, /min, /h, /hr
    if end + 1 < chars.len() && chars[end] == '/' {
        for suf in ["sec", "min", "hr", "s", "m", "h"] {
            let sb = suf.as_bytes();
            if end + 1 + sb.len() <= chars.len() {
                let m = sb.iter().enumerate().all(|(k, &b)| {
                    chars[end + 1 + k].is_ascii()
                        && (chars[end + 1 + k] as u8).eq_ignore_ascii_case(&b)
                });
                let suf_end = end + 1 + sb.len();
                if m && (suf_end == chars.len() || !chars[suf_end].is_ascii_alphanumeric()) {
                    end = suf_end;
                    break;
                }
            }
        }
    }
    Some(end)
}

fn try_match_mac(chars: &[char], pos: usize) -> Option<usize> {
    // 1. xx:xx:xx:xx:xx:xx or xx-xx-xx-xx-xx-xx (17 chars)
    if pos + 17 <= chars.len() {
        let sep = chars[pos + 2];
        if sep == ':' || sep == '-' {
            let left_ok = pos == 0 || (!chars[pos - 1].is_ascii_hexdigit() && chars[pos - 1] != sep);
            let right_ok = pos + 17 == chars.len()
                || (!chars[pos + 17].is_ascii_hexdigit() && chars[pos + 17] != sep);
            if left_ok && right_ok {
                let mut ok = true;
                for g in 0..6 {
                    let base = pos + g * 3;
                    if !chars[base].is_ascii_hexdigit() || !chars[base + 1].is_ascii_hexdigit() {
                        ok = false;
                        break;
                    }
                    if g < 5 && chars[base + 2] != sep {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    return Some(pos + 17);
                }
            }
        }
    }
    // 2. xxxx.xxxx.xxxx (14 chars, Cisco MAC)
    if pos + 14 <= chars.len() && chars[pos + 4] == '.' && chars[pos + 9] == '.' {
        let left_ok = pos == 0 || (!chars[pos - 1].is_ascii_hexdigit() && chars[pos - 1] != '.');
        let right_ok = pos + 14 == chars.len()
            || (!chars[pos + 14].is_ascii_hexdigit() && chars[pos + 14] != '.');
        if left_ok && right_ok {
            let ok = (0..4).all(|k| chars[pos + k].is_ascii_hexdigit())
                && (5..9).all(|k| chars[pos + k].is_ascii_hexdigit())
                && (10..14).all(|k| chars[pos + k].is_ascii_hexdigit());
            if ok {
                return Some(pos + 14);
            }
        }
    }
    None
}

fn try_match_ipv4(chars: &[char], pos: usize) -> Option<usize> {
    if pos > 0 && (chars[pos - 1].is_ascii_alphanumeric() || chars[pos - 1] == '.') {
        return None;
    }
    if try_match_time(chars, pos).is_some() {
        return None;
    }
    let mut cur = pos;
    for part in 0..4 {
        let start = cur;
        let mut val: u32 = 0;
        let mut digits = 0;
        while cur < chars.len() && chars[cur].is_ascii_digit() && digits < 3 {
            val = val * 10 + (chars[cur] as u32 - '0' as u32);
            cur += 1;
            digits += 1;
        }
        if cur == start || val > 255 {
            return None;
        }
        if cur < chars.len() && chars[cur].is_ascii_digit() {
            return None;
        }
        if part < 3 {
            if cur >= chars.len() || chars[cur] != '.' {
                return None;
            }
            cur += 1;
        }
    }
    if cur < chars.len() && (chars[cur] == '.' || chars[cur].is_ascii_alphabetic()) {
        return None;
    }
    // Optional /CIDR
    if cur + 1 < chars.len() && chars[cur] == '/' && chars[cur + 1].is_ascii_digit() {
        let mut pcur = cur + 1;
        let mut pval = 0u32;
        while pcur < chars.len() && chars[pcur].is_ascii_digit() {
            pval = pval * 10 + (chars[pcur] as u32 - '0' as u32);
            pcur += 1;
        }
        if pval <= 32 {
            cur = pcur;
        }
    }
    Some(cur)
}

fn try_match_ipv6(chars: &[char], pos: usize) -> Option<usize> {
    if pos > 0 && (chars[pos - 1].is_ascii_alphanumeric() || chars[pos - 1] == ':') {
        return None;
    }
    if try_match_time(chars, pos).is_some() {
        return None;
    }
    let mut cur = pos;
    let mut colons = 0usize;
    let mut hex_count = 0usize;
    while cur < chars.len() && (chars[cur].is_ascii_hexdigit() || chars[cur] == ':') {
        if chars[cur] == ':' {
            colons += 1;
        } else {
            hex_count += 1;
        }
        cur += 1;
    }
    if colons < 2 || hex_count == 0 {
        return None;
    }
    if cur < chars.len() && chars[cur].is_ascii_alphanumeric() {
        return None;
    }
    // Optional /prefix
    if cur + 1 < chars.len() && chars[cur] == '/' && chars[cur + 1].is_ascii_digit() {
        let mut pcur = cur + 1;
        let mut pval = 0u32;
        while pcur < chars.len() && chars[pcur].is_ascii_digit() {
            pval = pval * 10 + (chars[pcur] as u32 - '0' as u32);
            pcur += 1;
        }
        if pval <= 128 {
            cur = pcur;
        }
    }
    Some(cur)
}

pub fn compute_row_highlights(
    chars: &[char],
    cfg: &crate::profile::HighlightSettings,
) -> Vec<Option<Color32>> {
    let mut out = vec![None; chars.len()];
    if !cfg.enabled {
        return out;
    }
    let to_col = |rgb: [u8; 3]| Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let col_err = to_col(cfg.errors_color);
    let col_warn = to_col(cfg.warnings_color);
    let col_ok = to_col(cfg.ok_color);
    let col_ipv4 = to_col(cfg.ipv4_color);
    let col_ipv6 = to_col(cfg.ipv6_color);
    let col_mac = to_col(cfg.mac_color);
    let col_url = to_col(cfg.url_color);
    let col_time = to_col(cfg.time_color);
    let col_pf = to_col(cfg.paths_flags_color);
    let col_num = to_col(cfg.numbers_units_color);

// === START: [2026-11-30] Предразбор списков ключевых слов до посимвольного цикла ===
    fn parse_kws(enabled: bool, csv: &str) -> Vec<&str> {
        if enabled {
            csv.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect()
        } else {
            Vec::new()
        }
    }
    let err_kws = parse_kws(cfg.errors_enabled, &cfg.errors_keywords);
    let warn_kws = parse_kws(cfg.warnings_enabled, &cfg.warnings_keywords);
    let ok_kws = parse_kws(cfg.ok_enabled, &cfg.ok_keywords);
// === END: [2026-11-30] Предразбор списков ключевых слов до посимвольного цикла ===

    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' {
            i += 1;
            continue;
        }

        // 1. URL (http:// or https://)
        if cfg.url_enabled
            && (c == 'h' || c == 'H')
            && (match_ascii_ci_prefix(chars, i, "https://")
                || match_ascii_ci_prefix(chars, i, "http://"))
        {
            let mut end = i;
            while end < chars.len()
                && !chars[end].is_whitespace()
                && !matches!(chars[end], ')' | ']' | '"' | '\'' | '>' | ',')
            {
                end += 1;
            }
            out[i..end].fill(Some(col_url));
            i = end;
            continue;
        }

        // 2. Time (HH:MM:SS)
        if cfg.time_enabled && c.is_ascii_digit() {
            if let Some(end) = try_match_time(chars, i) {
                out[i..end].fill(Some(col_time));
                i = end;
                continue;
            }
        }

        // 3. MAC address
        if cfg.mac_enabled && c.is_ascii_hexdigit() {
            if let Some(end) = try_match_mac(chars, i) {
                out[i..end].fill(Some(col_mac));
                i = end;
                continue;
            }
        }

        // 3. IPv4
        if cfg.ipv4_enabled && c.is_ascii_digit() {
            if let Some(end) = try_match_ipv4(chars, i) {
                out[i..end].fill(Some(col_ipv4));
                i = end;
                continue;
            }
        }

        // 4. IPv6
        if cfg.ipv6_enabled && (c.is_ascii_hexdigit() || c == ':') {
            if let Some(end) = try_match_ipv6(chars, i) {
                out[i..end].fill(Some(col_ipv6));
                i = end;
                continue;
            }
        }

        // 5. Semantic keywords (errors / warnings / ok from settings)
// === START: [2026-11-30] Поиск по предразобранным спискам ключевых слов ===
        let mut matched_kw: Option<(usize, Color32)> = None;
        for (kws, col) in [
            (&err_kws, col_err),
            (&warn_kws, col_warn),
            (&ok_kws, col_ok),
        ] {
            if kws.is_empty() {
                continue;
            }
            for &kw in kws {
                if let Some(end) = match_ascii_ci(chars, i, kw) {
                    matched_kw = Some((end, col));
                    break;
                }
            }
            if matched_kw.is_some() {
                break;
            }
        }
// === END: [2026-11-30] Поиск по предразобранным спискам ключевых слов ===
        if let Some((end, col)) = matched_kw {
            out[i..end].fill(Some(col));
            i = end;
            continue;
        }

        // 6. Paths & CLI flags
        if cfg.paths_flags_enabled && (c == '/' || c == '-') {
            if let Some(end) = try_match_path_or_flag(chars, i) {
                out[i..end].fill(Some(col_pf));
                i = end;
                continue;
            }
        }

        // 7. Numbers with units (ms, MiB, %)
        if cfg.numbers_units_enabled && c.is_ascii_digit() {
            if let Some(end) = try_match_number_unit(chars, i) {
                out[i..end].fill(Some(col_num));
                i = end;
                continue;
            }
        }

        i += 1;
    }
    out
}

fn match_ascii_ci_prefix(chars: &[char], pos: usize, pattern: &str) -> bool {
    let pb = pattern.as_bytes();
    if pos + pb.len() > chars.len() {
        return false;
    }
    pb.iter()
        .enumerate()
        .all(|(k, &b)| chars[pos + k].is_ascii() && (chars[pos + k] as u8).to_ascii_lowercase() == b)
}

// === START: [2026-11-30] Unit-тесты подсветки, прогресса и безопасной обрезки raw_history ===
#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::HighlightSettings;

    #[test]
    fn highlights_network_entities_and_keywords() {
        let cfg = HighlightSettings::default();
        let line = "12:34:56 IP 10.20.30.40/24 mac aa:bb:cc:dd:ee:ff cisco aabb.ccdd.eeff https://example.com ERROR WARN OK";
        let chars: Vec<char> = line.chars().collect();
        let hl = compute_row_highlights(&chars, &cfg);

        let col = |needle: &str| {
            let idx = line.find(needle).unwrap();
            let char_idx = line[..idx].chars().count();
            hl[char_idx]
        };
        let to_c = |rgb: [u8; 3]| Some(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));

        assert_eq!(col("12:34:56"), to_c(cfg.time_color));
        assert_eq!(col("10.20.30.40/24"), to_c(cfg.ipv4_color));
        assert_eq!(col("aa:bb:cc:dd:ee:ff"), to_c(cfg.mac_color));
        assert_eq!(col("aabb.ccdd.eeff"), to_c(cfg.mac_color));
        assert_eq!(col("https://example.com"), to_c(cfg.url_color));
        assert_eq!(col("ERROR"), to_c(cfg.errors_color));
        assert_eq!(col("WARN"), to_c(cfg.warnings_color));
        assert_eq!(col("OK"), to_c(cfg.ok_color));
    }

    #[test]
    fn progress_parser_osc_and_filters() {
        assert_eq!(parse_terminal_progress(b"\x1b]9;4;1;45\x07"), Some(Some(0.45)));
        assert_eq!(parse_terminal_progress(b"\x1b]9;4;0\x07"), Some(None));
        assert_eq!(parse_terminal_progress(b"Downloading package 55%"), Some(Some(0.55)));
        assert_eq!(parse_terminal_progress(b"10 packets transmitted, 0% packet loss"), None);
        assert_eq!(parse_terminal_progress(b"/dev/sda1 used 80%"), None);
    }

    #[test]
    fn trim_raw_history_preserves_utf8_boundaries() {
        let mut hist = VecDeque::new();
        // Сначала длинная строка без переноса из кириллицы, затем строка с \n
        for _ in 0..30 {
            hist.extend("Привет".as_bytes());
        }
        trim_raw_history(&mut hist, 32);
        let kept: Vec<u8> = hist.iter().copied().collect();
        assert!(std::str::from_utf8(&kept).is_ok());
        assert!(kept.len() <= 32);

        // С переносами строк обрезка происходит по границе строки
        let mut hist_nl = VecDeque::new();
        hist_nl.extend(b"first-line\nsecond-line\nthird-line\n");
        trim_raw_history(&mut hist_nl, 24);
        let kept_nl: Vec<u8> = hist_nl.iter().copied().collect();
        assert_eq!(kept_nl, b"second-line\nthird-line\n");
    }

// === START: [2026-11-30] Unit-тесты AnsiNormalizer и перезаписи многострочного прогресса ===
    #[test]
    fn ansi_normalizer_handles_cpl_cnl_and_split_chunks() {
        let mut norm = AnsiNormalizer::default();
        assert_eq!(norm.normalize(b"\x1b[5F").as_ref(), b"\x1b[5A\r");
        assert_eq!(norm.normalize(b"\x1b[F").as_ref(), b"\x1b[A\r");
        assert_eq!(norm.normalize(b"\x1b[3E").as_ref(), b"\x1b[3B\r");
        assert_eq!(norm.normalize(b"\x1b[10`").as_ref(), b"\x1b[10G");
        assert_eq!(norm.normalize(b"\x1b[4a").as_ref(), b"\x1b[4C");
        assert_eq!(norm.normalize(b"\x1b[2e").as_ref(), b"\x1b[2B");
        assert_eq!(norm.normalize(b"\x1b[5;10f").as_ref(), b"\x1b[5;10H");
        assert_eq!(norm.normalize(b"\x1b[s").as_ref(), b"\x1b7");
        assert_eq!(norm.normalize(b"\x1b[u").as_ref(), b"\x1b8");

        // Приватные режимы Homebrew, области прокрутки, DSR, SGR и OSC остаются нетронутыми
        let passthrough =
            b"\x1b[?7s\x1b[?7l\x1b[1;20s\x1b[?2026h\x1b[6n\x1b[32m\x1b]9;4;1;50\x07";
        assert_eq!(norm.normalize(passthrough).as_ref(), passthrough);

        // Разрыв CSI-последовательности на границе чанков чтения
        let mut combined = Vec::new();
        combined.extend_from_slice(norm.normalize(b"abc\x1b").as_ref());
        combined.extend_from_slice(norm.normalize(b"[5").as_ref());
        combined.extend_from_slice(norm.normalize(b"Fxyz").as_ref());
        assert_eq!(combined, b"abc\x1b[5A\rxyz");
    }

    #[test]
    fn shared_terminal_brew_style_multiline_progress_overwrites_in_place() {
        let term = SharedTerminal::new(80, 12);
        // Кадр 1
        term.write_bytes(b"A1\r\nB1\r\nC1");
        // Кадр 2 с разрывом ESC[2F между чанками чтения
        term.write_bytes(b"\x1b[");
        term.write_bytes(b"2FA2\x1b[K\r\nB2\x1b[K\r\nC2\x1b[K");
        // Кадр 3
        term.write_bytes(b"\x1b[2FA3\x1b[K\r\nB3\x1b[K\r\nC3\x1b[K");

        assert_eq!(
            term.get_recent_lines(10),
            vec!["A3".to_string(), "B3".to_string(), "C3".to_string()]
        );

        // Reflow при изменении ширины переигрывает нормализованную raw_history без дублей
        term.resize(12, 60);
        assert_eq!(
            term.get_recent_lines(10),
            vec!["A3".to_string(), "B3".to_string(), "C3".to_string()]
        );
    }
// === END: [2026-11-30] Unit-тесты AnsiNormalizer и перезаписи многострочного прогресса ===

// === START: [2026-11-30] Unit-тесты меток времени строк (команды, scrollback, reflow и форматирование) ===
    #[test]
    fn format_line_timestamp_today_vs_other_day() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let same_day = Local
            .with_ymd_and_hms(2026, 11, 30, 3, 5, 29)
            .single()
            .unwrap()
            .timestamp();
        let prev_day = Local
            .with_ymd_and_hms(2026, 11, 29, 23, 40, 12)
            .single()
            .unwrap()
            .timestamp();

        assert_eq!(format_line_timestamp(same_day, today), "03:05:29");
        assert_eq!(format_line_timestamp(prev_day, today), "29.11 23:40:12");
    }

    #[test]
    fn line_timestamps_track_commands_scroll_and_reflow() {
        let term = SharedTerminal::new(80, 16);
        term.write_bytes(b"uragan@mac ~ % echo hello");
        term.mark_command_timestamp();

        let stamps_before = term.visible_line_stamps(16, 0);
        assert!(stamps_before[0].is_some_and(|s| s.is_command));

        // Генерируем вывод, который утащит строку команды вверх в scrollback (без превышения rows для vt100 debug)
        let mut out = String::from("\r\nhello\r\n");
        for i in 1..=20 {
            out.push_str(&format!("line-{}\r\n", i));
        }
        term.write_bytes(out.as_bytes());

        let (sb_max, cmd_idx) = {
            let mut p = term.parser.lock().unwrap();
            p.screen_mut().set_scrollback(usize::MAX);
            let max_sb = p.screen().scrollback();
            let mut found = None;
            for r in 0..16 {
                let mut line = String::new();
                for c in 0..80 {
                    if let Some(cell) = p.screen().cell(r, c) {
                        if cell.has_contents() {
                            line.push_str(cell.contents());
                        } else {
                            line.push(' ');
                        }
                    }
                }
                if line.contains("echo hello") {
                    found = Some(r as usize);
                    break;
                }
            }
            (max_sb, found.expect("command line must be in scrollback"))
        };

        let stamps_scrolled = term.visible_line_stamps(16, sb_max);
        assert!(stamps_scrolled[cmd_idx].is_some_and(|s| s.is_command));
        // Следующие строки вывода имеют отметку времени без флага is_command
        assert!(stamps_scrolled[cmd_idx + 1].is_some_and(|s| !s.is_command));

        // Проверяем сохранность метки после resize / reflow
        term.resize(16, 60);
        let (sb_after_resize, cmd_idx_after) = {
            let mut p = term.parser.lock().unwrap();
            p.screen_mut().set_scrollback(usize::MAX);
            let max_sb = p.screen().scrollback();
            let mut found = None;
            for r in 0..16 {
                let mut line = String::new();
                for c in 0..60 {
                    if let Some(cell) = p.screen().cell(r, c) {
                        if cell.has_contents() {
                            line.push_str(cell.contents());
                        } else {
                            line.push(' ');
                        }
                    }
                }
                if line.contains("echo hello") {
                    found = Some(r as usize);
                    break;
                }
            }
            (max_sb, found.expect("command line must remain after reflow"))
        };
        let stamps_after_resize = term.visible_line_stamps(16, sb_after_resize);
        assert!(stamps_after_resize[cmd_idx_after].is_some_and(|s| s.is_command));
    }
// === END: [2026-11-30] Unit-тесты меток времени строк (команды, scrollback, reflow и форматирование) ===

// === START: [2026-11-30] Unit-тесты IRM (FreeBSD insert mode), DEC Special Graphics, REP и IND/NEL ===
    #[test]
    fn ansi_normalizer_irm_freebsd_insert_mode_and_utf8() {
        let term = SharedTerminal::new(80, 10);
        term.write_bytes(b"$ ls /var/log\x1b[8D");
        // Режим вставки (CSI 4h) + ASCII + кириллица с разрывом чанка + выход (CSI 4l)
        term.write_bytes(b"\x1b[4h-la ");
        term.write_bytes("те".as_bytes());
        term.write_bytes("ст \x1b[4l".as_bytes());

        assert_eq!(term.get_recent_lines(5), vec!["$ ls -la тест /var/log"]);

        // Reflow при ресайзе сохраняет вставленный текст
        term.resize(10, 60);
        assert_eq!(term.get_recent_lines(5), vec!["$ ls -la тест /var/log"]);

        // При активном insert_mode управляющие CSI/OSC не получают ESC[@, а DECSTR/RIS сбрасывают режим
        let mut norm = AnsiNormalizer::default();
        assert_eq!(
            norm.normalize(b"\x1b[4h\x1b[32m\x1b[?25h\x1b]0;title\x07ab\x1b[!pcd")
                .as_ref(),
            b"\x1b[32m\x1b[?25h\x1b]0;title\x07\x1b[@a\x1b[@b\x1b[0m\x1b[?25hcd"
        );
        assert_eq!(
            norm.normalize(b"\x1b[4hx\x1bcy").as_ref(),
            b"\x1b[@x\x1bcy"
        );
    }

    #[test]
    fn ansi_normalizer_dec_graphics_rep_and_ind_nel() {
        let mut norm = AnsiNormalizer::default();
        assert_eq!(
            norm.normalize(b"\x1b(0lqqk\x1b(B").as_ref(),
            "┌──┐".as_bytes()
        );
        assert_eq!(norm.normalize(b"=\x1b[4b").as_ref(), b"=====");

        // Zero-alloc быстрый путь без ESC всё равно запоминает last_graphic для последующего REP
        let borrowed = norm.normalize(b"A");
        assert!(matches!(borrowed, Cow::Borrowed(b"A")));
        assert_eq!(norm.normalize(b"\x1b[3b").as_ref(), b"AAA");

        assert_eq!(norm.normalize(b"x\x1bDy\x1bEz").as_ref(), b"x\ny\r\nz");
    }
// === END: [2026-11-30] Unit-тесты IRM (FreeBSD insert mode), DEC Special Graphics, REP и IND/NEL ===

// === START: [2026-11-30] Unit-тесты выделения слова по двойному клику, строки по тройному и склейки row_wrapped ===
    #[test]
    fn word_range_at_handles_terminal_tokens_cyrillic_punct_and_wrap() {
        let term = SharedTerminal::new(30, 8);
        // Строка 0: IP, путь, user@host, кириллица, кавычки, key=value
        term.write_bytes("ssh root@192.168.1.10 /etc/nginx/nginx.conf \"hello\" key=привет".as_bytes());
        // Находим координаты на экране:
        // "ssh root@192.168.1.10 /etc/ngi" (30 симв -> перенос)
        // "nx/nginx.conf \"hello\" key=прив" (30 симв -> перенос)
        // "ет" (2 симв)
        let (s_ip, e_ip) = term.word_range_at(0, 10).expect("IP/user@host must select");
        assert_eq!(term.get_selected_text(s_ip, e_ip), "root@192.168.1.10");

        // Путь разорван мягким переносом между строкой 0 и строкой 1
        let (s_path, e_path) = term.word_range_at(0, 24).expect("wrapped path must select");
        assert_eq!(term.get_selected_text(s_path, e_path), "/etc/nginx/nginx.conf");

        // Слово в кавычках (кавычки не входят в слово)
        let (s_q, e_q) = term.word_range_at(1, 16).expect("quoted word must select");
        assert_eq!(term.get_selected_text(s_q, e_q), "hello");

        // key=привет: '=' отделяет key от привет
        let (s_cyr, e_cyr) = term.word_range_at(2, 0).expect("cyrillic wrapped tail must select");
        assert_eq!(term.get_selected_text(s_cyr, e_cyr), "привет");

        // Пробел между словами выделяется как диапазон пробелов, а пустой хвост справа — None
        let (s_sp, e_sp) = term.word_range_at(0, 3).expect("space between words");
        assert_eq!((s_sp, e_sp), ((0, 3), (0, 3)));
        assert!(term.word_range_at(2, 10).is_none());
    }

    #[test]
    fn logical_line_range_at_and_get_selected_text_join_wrapped_lines() {
        let term = SharedTerminal::new(20, 6);
        term.write_bytes(b"first short line\r\n");
        term.write_bytes(b"0123456789abcdefghijKLMNO\r\n");
        term.write_bytes(b"\r\n");

        // Строка 0: обычная короткая строка
        let (s0, e0) = term.logical_line_range_at(0).expect("line 0 must select");
        assert_eq!(term.get_selected_text(s0, e0), "first short line");

        // Строка 1 + 2: мягкий перенос (клик по второй половине логической строки)
        let (s1, e1) = term.logical_line_range_at(2).expect("wrapped line must select");
        assert_eq!(s1, (1, 0));
        assert_eq!(term.get_selected_text(s1, e1), "0123456789abcdefghijKLMNO");

        // Выделение с 0 по 2 строку склеивает 1+2 без лишнего \n, но сохраняет \n после 0
        assert_eq!(
            term.get_selected_text((0, 0), (2, 4)),
            "first short line\n0123456789abcdefghijKLMNO"
        );

        // Пустая строка 3 -> None
        assert!(term.logical_line_range_at(3).is_none());
    }

// === START: [2026-11-30] Unit-тест обрезки хвостовых '.' и ':' при сохранении IP, IPv6, '..' и '.env' ===
    #[test]
    fn word_range_at_trims_trailing_dot_colon_and_keeps_special_tokens() {
        let term = SharedTerminal::new(100, 4);
        let line = "is now zsh. Error: 192.168.1.10. 2001:db8:: .. .env Выполнено! Complete!";
        term.write_bytes(line.as_bytes());

        let select_at_substr = |needle: &str| {
            let char_col = line
                .find(needle)
                .map(|byte_idx| line[..byte_idx].chars().count())
                .unwrap();
            let (s, e) = term.word_range_at(0, char_col).expect("must select word");
            term.get_selected_text(s, e)
        };

        assert_eq!(select_at_substr("zsh."), "zsh");
        assert_eq!(select_at_substr("Error:"), "Error");
        assert_eq!(select_at_substr("192.168.1.10."), "192.168.1.10");
        assert_eq!(select_at_substr("2001:db8::"), "2001:db8::");
        assert_eq!(select_at_substr(".."), "..");
        assert_eq!(select_at_substr(".env"), ".env");
        assert_eq!(select_at_substr("Выполнено!"), "Выполнено");
        assert_eq!(select_at_substr("Complete!"), "Complete");
    }
// === END: [2026-11-30] Unit-тест обрезки хвостовых '.' и ':' при сохранении IP, IPv6, '..' и '.env' ===
// === START: [2026-12-04] Тест привязки выделения к абсолютным строкам при скролле и новом выводе ===
    #[test]
    fn selection_stays_anchored_across_scrollback_and_new_output() {
        let term = SharedTerminal::new(40, 5);
        term.write_bytes(b"first_target_token\r\nline2\r\nline3\r\n");

        let (s, e) = term.word_range_at(0, 2).expect("word must exist");
        assert_eq!(term.get_selected_text(s, e), "first_target_token");

        // Добавляем новые строки, чтобы первая строка ушла в scrollback
        term.write_bytes(b"line4\r\nline5\r\nline6\r\nline7\r\n");
        assert_eq!(term.get_selected_text(s, e), "first_target_token");
    }
// === END: [2026-12-04] Тест привязки выделения к абсолютным строкам при скролле и новом выводе ===
// === START: [2026-12-04] Тест чтения полной истории из scrollback-буфера (get_history_lines) ===
    #[test]
    fn get_history_lines_reads_full_scrollback_up_to_limit() {
        let term = SharedTerminal::new(30, 5);
        for i in 1..=40 {
            term.write_bytes(format!("line_{i:03}\r\n").as_bytes());
        }
        let hist = term.get_history_lines(25);
        assert_eq!(hist.len(), 25);
        assert_eq!(hist.first().map(String::as_str), Some("line_016"));
        assert_eq!(hist.last().map(String::as_str), Some("line_040"));
    }
// === END: [2026-12-04] Тест чтения полной истории из scrollback-буфера (get_history_lines) ===
// === START: [2026-12-08] Unit-тест сохранения и восстановления истории с точными метками времени и reflow ===
    #[test]
    fn saved_history_entries_preserve_timestamps_commands_and_reflow() {
        let term = SharedTerminal::new(60, 10);
        term.write_bytes(b"\x1b[32muragan@mac\x1b[0m ~ % ls -la");
        term.mark_command_timestamp();
        term.write_bytes(b"\r\nfile1.txt\r\n");

        let mut entries = term.get_history_entries(50);
        assert!(entries.len() >= 2);
        entries[0].ts = Some(1_700_000_100);
        entries[0].cmd = true;
        entries[1].ts = Some(1_700_000_105);
        entries[1].cmd = false;

        let restored = SharedTerminal::new(60, 10);
        restored.load_saved_history(&entries);
        let stamps = restored.visible_line_stamps(10, 0);
        // Строка 0 — рамка "─── [История прошлой сессии] ───", без метки времени
        assert!(stamps[0].is_none());
        // Строка 1 — команда с cmd = true и временем 1_700_000_100
        assert_eq!(stamps[1].map(|s| (s.unix_secs, s.is_command)), Some((1_700_000_100, true)));
        // Строка 2 — вывод с cmd = false и временем 1_700_000_105
        assert_eq!(stamps[2].map(|s| (s.unix_secs, s.is_command)), Some((1_700_000_105, false)));

        // После resize/reflow метки сохраняются, а рамки не дублируются при повторном сохранении
        restored.resize(10, 45);
        let stamps_after = restored.visible_line_stamps(10, 0);
        assert_eq!(stamps_after[1].map(|s| (s.unix_secs, s.is_command)), Some((1_700_000_100, true)));
        let re_saved = restored.get_history_entries(50);
        assert!(!re_saved.iter().any(|e| super::is_history_banner_line(&e.text)));
    }
// === END: [2026-12-08] Unit-тест сохранения и восстановления истории с точными метками времени и reflow ===

// === START: [2026-12-15] Тест сохранения восстановленной истории и очистки пустых меток при стартовом \x1b[2J (ConPTY) ===
    #[test]
    fn conpty_clear_screen_preserves_restored_history_and_clears_blank_stamps() {
        let term = SharedTerminal::new(80, 24);
        term.load_saved_history(&[
            crate::profile::SavedHistoryLine {
                text: "PS C:\\Users\\USER> ping 1.1.1.1".to_string(),
                fmt: None,
                ts: Some(1_700_000_100),
                cmd: true,
            },
            crate::profile::SavedHistoryLine {
                text: "PS C:\\Users\\USER> ipconfig".to_string(),
                fmt: None,
                ts: Some(1_700_000_200),
                cmd: true,
            },
        ]);

        let _ = term.write_bytes_with_replies(b"\x1b[2J\x1b[HPS C:\\Users\\USER> ");
        let _ = term.write_bytes_with_replies(b"\x1b[2J\x1b[HPS C:\\Users\\USER> ");

        let lines = term.get_history_entries(100);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("ping 1.1.1.1")));
        assert!(texts.iter().any(|t| t.contains("ipconfig")));
        assert!(texts.iter().any(|t| t.contains("PS C:\\Users\\USER>")));

        let sb = term.parser.lock().unwrap().screen().scrollback();
        let stamps = term.visible_line_stamps(24, sb);
        assert!(stamps.iter().flatten().any(|s| s.unix_secs == 1_700_000_100));
        assert!(stamps[23].is_none());
        assert!(stamps[20].is_none());
    }
// === END: [2026-12-15] Тест сохранения восстановленной истории и очистки пустых меток при стартовом \x1b[2J (ConPTY) ===

// === START: [2026-12-18] Тест сброса устаревших DECSTBM при переносе окна на более высокий монитор ===
    #[test]
    fn resize_clears_stale_scroll_region_and_fills_taller_monitor() {
        let term = SharedTerminal::new(80, 39);
        term.write_bytes(b"\x1b[?1049h\x1b[1;39r\x1b[?1049l\x1b[1;39r\x1b[39;1H");
        for i in 1..=30 {
            term.write_bytes(format!("line {i}\r\n").as_bytes());
        }

        term.resize(65, 160);
        for i in 31..=60 {
            term.write_bytes(format!("line {i}\r\n").as_bytes());
        }

        let cur_row = term.parser.lock().unwrap().screen().cursor_position().0;
        assert!(
            cur_row > 50,
            "expected cursor below row 50 after resize to 65 rows, got {cur_row}"
        );
        assert!(
            !term.parser.lock().unwrap().screen().alternate_screen(),
            "expected normal screen after exiting alternate_screen"
        );
    }
// === END: [2026-12-18] Тест сброса устаревших DECSTBM при переносе окна на более высокий монитор ===
}
// === END: [2026-11-30] Unit-тесты подсветки, прогресса и безопасной обрезки raw_history ===
// === END: [2026-11-27] Семантическая подсветка вывода терминала (IPv4, IPv6, MAC, URL, ошибки и статусы) ===
// === END: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===

// === START: [2026-12-18] Парсинг OSC 7 и извлечение CWD из промпта терминала ===
fn percent_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub(crate) fn parse_osc7_cwd(data: &[u8]) -> Option<String> {
    let marker = b"\x1b]7;";
    let mut pos = 0;
    let mut last_cwd: Option<String> = None;
    while let Some(rel) = data[pos..].windows(marker.len()).position(|w| w == marker) {
        let start = pos + rel + marker.len();
        let rest = &data[start..];
        let mut end = None;
        for i in 0..rest.len() {
            if rest[i] == 0x07 {
                end = Some((i, i + 1));
                break;
            }
            if rest[i] == 0x1b && i + 1 < rest.len() && rest[i + 1] == b'\\' {
                end = Some((i, i + 2));
                break;
            }
        }
        let Some((len, advance)) = end else {
            break;
        };
        let uri = String::from_utf8_lossy(&rest[..len]);
        if let Some(after_scheme) = uri.strip_prefix("file://") {
            if let Some(slash_idx) = after_scheme.find('/') {
                let decoded = percent_decode_path(&after_scheme[slash_idx..]);
                if !decoded.is_empty() {
                    last_cwd = Some(decoded);
                }
            }
        }
        pos = start + advance;
    }
    last_cwd
}

pub(crate) fn parse_prompt_cwd_line(line: &str) -> (Option<String>, Option<String>) {
    let trimmed = line.trim_end();
    if trimmed.is_empty() {
        return (None, None);
    }
    // Ищем завершающий символ приглашения ($ / # / %)
    let Some(prompt_end_idx) = trimmed.rfind(['$', '#', '%']) else {
        return (None, None);
    };
    let head = trimmed[..prompt_end_idx].trim_end();
    if head.is_empty() {
        return (None, None);
    }
    // Вариант 1: [user@host dir] (RHEL/CentOS/AlmaLinux)
    if let Some(without_bracket) = head.strip_suffix(']') {
        if let Some(open_idx) = without_bracket.rfind('[') {
            let inside = without_bracket[open_idx + 1..].trim();
            if let Some((_, dir_part)) = inside.rsplit_once(' ') {
                let dir = dir_part.trim();
                if dir == "~" || dir.starts_with("~/") || dir.starts_with('/') {
                    return (Some(dir.to_string()), None);
                }
                if !dir.is_empty() && !dir.contains('@') {
                    return (None, Some(dir.to_string()));
                }
            }
        }
    }
    // Вариант 2: user@host:/path или :/path (Ubuntu/Debian/OpenWrt/Android)
    if let Some((_, after_colon)) = head.rsplit_once(':') {
        let dir = after_colon.trim();
        if dir == "~" || dir.starts_with("~/") || dir.starts_with('/') {
            return (Some(dir.to_string()), None);
        }
    }
    (None, None)
}

impl SharedTerminal {
    pub fn detect_terminal_cwd_hints(&self) -> (Option<String>, Option<String>) {
        if let Ok(g) = self.osc7_cwd.lock() {
            if let Some(cwd) = g.as_ref() {
                if !cwd.trim().is_empty() {
                    return (Some(cwd.clone()), None);
                }
            }
        }
        let Ok(mut parser) = self.parser.lock() else {
            return (None, None);
        };
        let old_sb = parser.screen().scrollback();
        if old_sb > 0 {
            parser.screen_mut().set_scrollback(0);
        }
        let screen = parser.screen();
        let (cur_row, _) = screen.cursor_position();
        let (rows, cols) = screen.size();
        let start_row = cur_row.min(rows.get().saturating_sub(1));
        let mut checked = 0usize;
        let mut result = (None, None);
        for r in (0..=start_row).rev() {
            let mut line = String::with_capacity(cols.get() as usize);
            for c in 0..cols.get() {
                if let Some(cell) = screen.cell(r, c) {
                    let s = cell.contents();
                    if s.is_empty() {
                        line.push(' ');
                    } else {
                        line.push_str(s);
                    }
                } else {
                    line.push(' ');
                }
            }
            if line.trim().is_empty() {
                continue;
            }
            let (full, base) = parse_prompt_cwd_line(&line);
            if full.is_some() || base.is_some() {
                result = (full, base);
                break;
            }
            checked += 1;
            if checked >= 3 {
                break;
            }
        }
        if old_sb > 0 {
            parser.screen_mut().set_scrollback(old_sb);
        }
        result
    }
}

#[cfg(test)]
mod cwd_hint_tests {
    use super::*;

    #[test]
    fn parse_osc7_handles_bel_and_st_and_percent_encoding() {
        let bel = b"\x1b]7;file://srv01/var/log/my%20app\x07prompt";
        assert_eq!(parse_osc7_cwd(bel).as_deref(), Some("/var/log/my app"));

        let st = b"\x1b]7;file://localhost/etc/nginx\x1b\\";
        assert_eq!(parse_osc7_cwd(st).as_deref(), Some("/etc/nginx"));
    }

    #[test]
    fn parse_prompt_cwd_line_recognizes_ubuntu_openwrt_android_and_rhel() {
        assert_eq!(
            parse_prompt_cwd_line("root@gate:/etc/config# "),
            (Some("/etc/config".to_string()), None)
        );
        assert_eq!(
            parse_prompt_cwd_line("user@ubuntu:~/projects/app$ "),
            (Some("~/projects/app".to_string()), None)
        );
        assert_eq!(
            parse_prompt_cwd_line(":/data/data/com.remoteshell.app/files $ "),
            (Some("/data/data/com.remoteshell.app/files".to_string()), None)
        );
        assert_eq!(
            parse_prompt_cwd_line("[root@kafka1 nginx]# "),
            (None, Some("nginx".to_string()))
        );
        assert_eq!(
            parse_prompt_cwd_line("[root@kafka1 ~]# "),
            (Some("~".to_string()), None)
        );
    }
}
// === END: [2026-12-18] Парсинг OSC 7 и извлечение CWD из промпта терминала ===
