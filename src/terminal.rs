// === START: [2026-11-27] Полноценный эмулятор терминала на базе vt100 с палитрой Termius Pro ===
use egui::Color32;
use std::sync::{Arc, Mutex};
use vt100::{Color as VtColor, Parser};

/// Базовый цвет фона и текста в стиле Termius Pro
pub const TERM_BG_COLOR: Color32 = Color32::from_rgb(10, 12, 16);
pub const TERM_FG_COLOR: Color32 = Color32::from_rgb(230, 237, 243);
pub const TERM_CURSOR_COLOR: Color32 = Color32::from_rgb(220, 225, 235);
pub const TERM_SELECTION_BG: Color32 = Color32::from_rgba_premultiplied(59, 130, 246, 100);

/// Конвертация цвета vt100 в сочный RGB цвет
pub fn vt_color_to_egui(color: VtColor, is_fg: bool, is_bold: bool) -> Color32 {
    match color {
        VtColor::Default => {
            if is_fg {
                TERM_FG_COLOR
            } else {
                TERM_BG_COLOR
            }
        }
        VtColor::Idx(idx) => {
            // Если bold и стандартный цвет (0..7), делаем яркий вариант (8..15)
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

/// Палитра ANSI 256 цветов с яркой базовой 16-цветной схемой (Termius Pro / Dark)
fn ansi_256_to_rgb(idx: u8) -> Color32 {
    match idx {
        // Стандартные 8 цветов (насыщенные, читаемые)
        0 => Color32::from_rgb(18, 20, 26),     // Black
        1 => Color32::from_rgb(239, 68, 68),    // Red
        2 => Color32::from_rgb(34, 197, 94),    // Green
        3 => Color32::from_rgb(234, 179, 8),    // Yellow
        4 => Color32::from_rgb(59, 130, 246),   // Blue (папки в mc и ls)
        5 => Color32::from_rgb(192, 132, 252),  // Magenta
        6 => Color32::from_rgb(6, 182, 212),    // Cyan
        7 => Color32::from_rgb(226, 232, 240),  // White

        // Яркие 8 цветов
        8 => Color32::from_rgb(100, 116, 139),  // Bright Black (Gray)
        9 => Color32::from_rgb(248, 113, 113),  // Bright Red
        10 => Color32::from_rgb(74, 222, 128),  // Bright Green
        11 => Color32::from_rgb(250, 204, 21),  // Bright Yellow
        12 => Color32::from_rgb(96, 165, 250),  // Bright Blue
        13 => Color32::from_rgb(216, 180, 254), // Bright Magenta
        14 => Color32::from_rgb(34, 211, 238),  // Bright Cyan
        15 => Color32::from_rgb(255, 255, 255), // Bright White

        // 216-цветной куб (16..231)
        16..=231 => {
            let n = idx - 16;
            let r = (n / 36) % 6;
            let g = (n / 6) % 6;
            let b = n % 6;
            let conv = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(conv(r), conv(g), conv(b))
        }

        // Оттенки серого (232..255)
        232..=255 => {
            let v = 8 + (idx - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
    }
}

#[derive(Clone)]
pub struct SharedTerminal {
    pub parser: Arc<Mutex<Parser>>,
}

impl SharedTerminal {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            parser: Arc::new(Mutex::new(Parser::new(rows, cols, 5000))),
        }
    }

    pub fn write_bytes(&self, bytes: &[u8]) {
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
            if cur_rows != rows || cur_cols != cols {
                parser.set_size(rows, cols);
            }
        }
    }

    pub fn size(&self) -> (u16, u16) {
        if let Ok(parser) = self.parser.lock() {
            parser.screen().size()
        } else {
            (30, 100)
        }
    }

    /// Извлечение выделенного текста (координаты: (row, col))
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
// === START: [2026-11-27] Исправление заимствования &text в get_selected_text ===
                    line_str.push_str(&text);
// === END: [2026-11-27] Исправление заимствования &text в get_selected_text ===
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
// === END: [2026-11-27] Полноценный эмулятор терминала на базе vt100 с палитрой Termius Pro ===
