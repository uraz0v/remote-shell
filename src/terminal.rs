// === START: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
// === START: [2026-11-27] Поддержка Reflow (raw_history до 512КБ) и извлечения истории экрана в SharedTerminal ===
use crate::profile::TerminalTheme;
use egui::Color32;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use vt100::{Color as VtColor, Parser};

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
#[derive(Clone)]
pub struct SharedTerminal {
    pub parser: Arc<Mutex<Parser>>,
    raw_history: Arc<Mutex<VecDeque<u8>>>,
}

impl SharedTerminal {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            parser: Arc::new(Mutex::new(Parser::new(rows, cols, 5000))),
            raw_history: Arc::new(Mutex::new(VecDeque::with_capacity(64 * 1024))),
        }
    }

    pub fn write_bytes(&self, bytes: &[u8]) {
        if let Ok(mut hist) = self.raw_history.lock() {
            hist.extend(bytes);
            if hist.len() > MAX_RAW_HISTORY_BYTES {
                let excess = hist.len() - MAX_RAW_HISTORY_BYTES;
                hist.drain(..excess);
            }
        }
        if let Ok(mut parser) = self.parser.lock() {
            parser.process(bytes);
        }
    }

    pub fn resize(&self, rows: u16, cols: u16) {
        if rows == 0 || cols == 0 {
            return;
        }
        if let Ok(mut parser) = self.parser.lock() {
            let (cur_rows, cur_cols) = parser.screen().size();
            if cur_rows == rows && cur_cols == cols {
                return;
            }
            // Если изменилась ширина и мы в обычном режиме (не mc/vim), пересчитываем переносы строк (reflow)!
            if cur_cols != cols && !parser.screen().alternate_screen() {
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
    pub fn get_recent_lines(&self, max_lines: usize) -> Vec<String> {
        let Ok(parser) = self.parser.lock() else {
            return Vec::new();
        };
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        let mut lines = Vec::new();
        for r in 0..rows {
            let mut line = String::new();
            for c in 0..cols {
                if let Some(cell) = screen.cell(r, c) {
                    let t = cell.contents();
                    if t.is_empty() {
                        line.push(' ');
                    } else {
                        line.push_str(&t);
                    }
                }
            }
            let trimmed = line.trim_end().to_string();
            if !trimmed.is_empty() {
                lines.push(trimmed);
            }
        }
        if lines.len() > max_lines {
            lines.split_off(lines.len() - max_lines)
        } else {
            lines
        }
    }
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
// === END: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
