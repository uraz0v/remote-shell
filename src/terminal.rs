// === START: [2026-11-27] Модуль терминальной эмуляции VT100/ANSI с поддержкой Paste Pacing ===
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use vte::Parser;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for TermColor {
    fn default() -> Self {
        Self { r: 210, g: 215, b: 220 }
    }
}

#[derive(Debug, Clone)]
pub struct TermCell {
    pub ch: char,
    pub fg: TermColor,
    pub bg: Option<TermColor>,
    pub bold: bool,
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TermColor::default(),
            bg: None,
            bold: false,
        }
    }
}

pub struct TerminalState {
    pub cols: usize,
    pub rows: usize,
    pub cursor_x: usize,
    pub cursor_y: usize,
    pub lines: VecDeque<Vec<TermCell>>,
    pub max_scrollback: usize,
    pub title: String,
    current_fg: TermColor,
    current_bg: Option<TermColor>,
    current_bold: bool,
}

impl TerminalState {
    pub fn new(cols: usize, rows: usize) -> Self {
        let mut lines = VecDeque::with_capacity(rows);
        for _ in 0..rows {
            lines.push_back(vec![TermCell::default(); cols]);
        }
        Self {
            cols,
            rows,
            cursor_x: 0,
            cursor_y: 0,
            lines,
            max_scrollback: 5000,
            title: "Терминал".to_string(),
            current_fg: TermColor::default(),
            current_bg: None,
            current_bold: false,
        }
    }

    pub fn resize(&mut self, new_cols: usize, new_rows: usize) {
        if new_cols == 0 || new_rows == 0 {
            return;
        }
        self.cols = new_cols;
        self.rows = new_rows;
        while self.lines.len() < new_rows {
            self.lines.push_back(vec![TermCell::default(); new_cols]);
        }
        for line in self.lines.iter_mut() {
            line.resize(new_cols, TermCell::default());
        }
        if self.cursor_x >= new_cols {
            self.cursor_x = new_cols.saturating_sub(1);
        }
        if self.cursor_y >= new_rows {
            self.cursor_y = new_rows.saturating_sub(1);
        }
    }

    fn ensure_cursor_in_bounds(&mut self) {
        if self.cursor_y >= self.lines.len() {
            self.lines.push_back(vec![TermCell::default(); self.cols]);
        }
        if self.lines.len() > self.max_scrollback {
            self.lines.pop_front();
            if self.cursor_y > 0 {
                self.cursor_y -= 1;
            }
        }
        let line = &mut self.lines[self.cursor_y];
        if line.len() < self.cols {
            line.resize(self.cols, TermCell::default());
        }
    }

    pub fn newline(&mut self) {
        self.cursor_y += 1;
        self.ensure_cursor_in_bounds();
    }

    pub fn carriage_return(&mut self) {
        self.cursor_x = 0;
    }

    pub fn backspace(&mut self) {
        if self.cursor_x > 0 {
            self.cursor_x -= 1;
        }
    }

    pub fn print_char(&mut self, c: char) {
        self.ensure_cursor_in_bounds();
        if self.cursor_x >= self.cols {
            self.cursor_x = 0;
            self.newline();
        }
        if self.cursor_y < self.lines.len() && self.cursor_x < self.cols {
            self.lines[self.cursor_y][self.cursor_x] = TermCell {
                ch: c,
                fg: self.current_fg,
                bg: self.current_bg,
                bold: self.current_bold,
            };
            self.cursor_x += 1;
        }
    }

    pub fn clear_screen(&mut self) {
        self.lines.clear();
        for _ in 0..self.rows {
            self.lines.push_back(vec![TermCell::default(); self.cols]);
        }
        self.cursor_x = 0;
        self.cursor_y = 0;
    }
}

struct VteHandler<'a> {
    state: &'a mut TerminalState,
}

impl<'a> vte::Perform for VteHandler<'a> {
    fn print(&mut self, c: char) {
        self.state.print_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.state.newline(),
            b'\r' => self.state.carriage_return(),
            b'\x08' => self.state.backspace(),
            b'\t' => {
                let next_tab = (self.state.cursor_x / 8 + 1) * 8;
                while self.state.cursor_x < next_tab && self.state.cursor_x < self.state.cols {
                    self.state.print_char(' ');
                }
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &vte::Params, _intermediates: &[u8], _ignore: bool, action: char) {
        match action {
            'J' => {
                // Clear screen / scrollback
                let param = params.iter().next().and_then(|p| p.first()).copied().unwrap_or(0);
                if param == 2 || param == 3 {
                    self.state.clear_screen();
                }
            }
            'H' | 'f' => {
                // Move cursor
                let mut iter = params.iter();
                let row = iter.next().and_then(|p| p.first()).copied().unwrap_or(1).saturating_sub(1);
                let col = iter.next().and_then(|p| p.first()).copied().unwrap_or(1).saturating_sub(1);
                self.state.cursor_y = (row as usize).min(self.state.rows.saturating_sub(1));
                self.state.cursor_x = (col as usize).min(self.state.cols.saturating_sub(1));
            }
            'm' => {
                // SGR color attributes
                for p in params.iter() {
                    for val in p.iter() {
                        match val {
                            0 => {
                                self.state.current_fg = TermColor::default();
                                self.state.current_bg = None;
                                self.state.current_bold = false;
                            }
                            1 => self.state.current_bold = true,
                            31 => self.state.current_fg = TermColor { r: 240, g: 80, b: 80 },
                            32 => self.state.current_fg = TermColor { r: 80, g: 200, b: 120 },
                            33 => self.state.current_fg = TermColor { r: 240, g: 200, b: 80 },
                            34 => self.state.current_fg = TermColor { r: 80, g: 150, b: 240 },
                            35 => self.state.current_fg = TermColor { r: 200, g: 100, b: 240 },
                            36 => self.state.current_fg = TermColor { r: 80, g: 220, b: 220 },
                            37 => self.state.current_fg = TermColor { r: 230, g: 230, b: 230 },
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
pub struct SharedTerminal {
    pub state: Arc<Mutex<TerminalState>>,
    parser: Arc<Mutex<Parser>>,
}

impl SharedTerminal {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(TerminalState::new(cols, rows))),
            parser: Arc::new(Mutex::new(Parser::new())),
        }
    }

    pub fn write_bytes(&self, bytes: &[u8]) {
        let mut state = self.state.lock().unwrap();
        let mut parser = self.parser.lock().unwrap();
        let mut handler = VteHandler { state: &mut *state };
        for &byte in bytes {
            parser.advance(&mut handler, byte);
        }
    }
}
// === END: [2026-11-27] Модуль терминальной эмуляции VT100/ANSI с поддержкой Paste Pacing ===
