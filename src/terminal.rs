// === START: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
// === START: [2026-11-27] Импорты AtomicU64 и Instant для отслеживания активности и прогресса ===
use crate::profile::TerminalTheme;
use egui::Color32;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use vt100::{Color as VtColor, Parser};
// === END: [2026-11-27] Импорты AtomicU64 и Instant для отслеживания активности и прогресса ===

const MAX_RAW_HISTORY_BYTES: usize = 512 * 1024;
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

#[derive(Clone)]
pub struct SharedTerminal {
    pub parser: Arc<Mutex<Parser>>,
    raw_history: Arc<Mutex<VecDeque<u8>>>,
    output_seq: Arc<AtomicU64>,
    last_output_ms: Arc<AtomicU64>,
    progress: Arc<Mutex<Option<(f32, Instant)>>>,
}

impl SharedTerminal {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            parser: Arc::new(Mutex::new(Parser::new(rows, cols, 5000))),
            raw_history: Arc::new(Mutex::new(VecDeque::with_capacity(64 * 1024))),
            output_seq: Arc::new(AtomicU64::new(0)),
            last_output_ms: Arc::new(AtomicU64::new(now_millis())),
            progress: Arc::new(Mutex::new(None)),
        }
    }

// === START: [2026-11-27] Поддержка ответов на ANSI-запросы терминала (DSR ESC[6n, ESC[5n, DA ESC[c) для MikroTik RouterOS ===
    pub fn write_bytes(&self, bytes: &[u8]) {
        let _ = self.write_bytes_with_replies(bytes);
    }

    pub fn write_bytes_with_replies(&self, bytes: &[u8]) -> Vec<u8> {
        if let Ok(mut hist) = self.raw_history.lock() {
            hist.extend(bytes);
            if hist.len() > MAX_RAW_HISTORY_BYTES {
                let excess = hist.len() - MAX_RAW_HISTORY_BYTES;
                hist.drain(..excess);
            }
        }

        let mut replies = Vec::new();
        if let Ok(mut parser) = self.parser.lock() {
            let mut i = 0usize;
            let mut processed_up_to = 0usize;
            while i < bytes.len() {
                if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                    let rest = &bytes[i + 2..];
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
                        parser.process(&bytes[processed_up_to..i + qlen]);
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
            if processed_up_to < bytes.len() {
                parser.process(&bytes[processed_up_to..]);
            }
        }

        self.output_seq.fetch_add(1, Ordering::Relaxed);
        self.last_output_ms.store(now_millis(), Ordering::Relaxed);

        if let Some(p_update) = parse_terminal_progress(bytes) {
            if let Ok(mut pr) = self.progress.lock() {
                *pr = p_update.map(|v| (v, Instant::now()));
            }
        }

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
            let (cur_rows, cur_cols) = parser.screen().size();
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
                    let mut new_parser = Parser::new(rows, cols, 5000);
                    new_parser.process(&history_snapshot);
                    *parser = new_parser;
                    return;
                }
            }
            parser.set_size(rows, cols);
        }
    }

    pub fn size(&self) -> (u16, u16) {
        if let Ok(parser) = self.parser.lock() {
            parser.screen().size()
        } else {
            (30, 100)
        }
    }

    /// Получение последних видимых непустых строк экрана для сохранения между сессиями
// === START: [2026-11-27] Склейка перенесённых строк (row_wrapped) в get_recent_lines ===
    pub fn get_recent_lines(&self, max_lines: usize) -> Vec<String> {
        let Ok(parser) = self.parser.lock() else {
            return Vec::new();
        };
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        let mut lines = Vec::new();
        let mut current = String::new();
        for r in 0..rows {
            let mut row_str = String::new();
            for c in 0..cols {
                if let Some(cell) = screen.cell(r, c) {
                    let t = cell.contents();
                    if t.is_empty() {
                        row_str.push(' ');
                    } else {
                        row_str.push_str(&t);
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
        if lines.len() > max_lines {
            lines.split_off(lines.len() - max_lines)
        } else {
            lines
        }
    }
// === END: [2026-11-27] Склейка перенесённых строк (row_wrapped) в get_recent_lines ===
// === END: [2026-11-27] Реализация Reflow при изменении ширины и сохранения истории экрана ===

    pub fn get_selected_text(&self, start: (usize, usize), end: (usize, usize)) -> String {
        let Ok(parser) = self.parser.lock() else {
            return String::new();
        };
        let screen = parser.screen();
        let (rows, cols) = screen.size();

        let (s_pos, e_pos) = if start <= end { (start, end) } else { (end, start) };
        let mut out = String::new();

        for r in s_pos.0..=e_pos.0.min(rows as usize - 1) {
            let col_start = if r == s_pos.0 { s_pos.1 } else { 0 };
            let col_end = if r == e_pos.0 {
                e_pos.1.min(cols as usize - 1)
            } else {
                cols as usize - 1
            };

            let mut line_str = String::new();
            for c in col_start..=col_end {
                if let Some(cell) = screen.cell(r as u16, c as u16) {
                    let text = cell.contents();
                    if text.is_empty() {
                        line_str.push(' ');
                    } else {
                        line_str.push_str(&text);
                    }
                }
            }
            out.push_str(line_str.trim_end());
            if r < e_pos.0 {
                out.push('\n');
            }
        }
        out
    }
}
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
// === END: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
