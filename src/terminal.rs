// === START: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
// === START: [2026-11-27] Импорты AtomicU64 и Instant для отслеживания активности и прогресса ===
use crate::profile::TerminalTheme;
use egui::Color32;
// === START: [2026-11-30] Импорт Cow для zero-alloc нормализации ANSI-последовательностей ===
use std::borrow::Cow;
// === END: [2026-11-30] Импорт Cow для zero-alloc нормализации ANSI-последовательностей ===
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use vt100::{Color as VtColor, Parser};
// === END: [2026-11-27] Импорты AtomicU64 и Instant для отслеживания активности и прогресса ===

// === START: [2026-11-27] Настраиваемый лимит scrollback и оптимизация памяти (192 КБ raw_history) ===
const MAX_RAW_HISTORY_BYTES: usize = 192 * 1024;
static GLOBAL_SCROLLBACK_LINES: AtomicUsize = AtomicUsize::new(2000);

pub fn set_global_scrollback(lines: usize) {
    GLOBAL_SCROLLBACK_LINES.store(lines.clamp(200, 10000), Ordering::Relaxed);
}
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
    }
    hist.drain(..cut);
}
// === END: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
// === END: [2026-11-27] Кеш семантической подсветки и прямое пробуждение UI из SharedTerminal ===

// === START: [2026-11-30] Потоковый нормализатор CSI-последовательностей (CPL/CNL/HPA/HVP/SCOSC/SCORC) для vt100 0.15 ===
const MAX_CSI_PENDING: usize = 24;

#[derive(Default)]
struct AnsiNormalizer {
    pending: Vec<u8>,
}

impl AnsiNormalizer {
    /// Транслирует стандартные CSI-команды, отсутствующие в парсере vt100 0.15
    /// (например CSI F / CSI E из многострочного прогресса Homebrew), сохраняя буфер между чанками.
    fn normalize<'a>(&mut self, input: &'a [u8]) -> Cow<'a, [u8]> {
        if self.pending.is_empty() && !input.contains(&0x1b) {
            return Cow::Borrowed(input);
        }

        let mut out = Vec::with_capacity(self.pending.len() + input.len() + 8);
        for &b in input {
            if self.pending.is_empty() {
                if b == 0x1b {
                    self.pending.push(0x1b);
                } else {
                    out.push(b);
                }
            } else if self.pending.len() == 1 {
                if b == b'[' {
                    self.pending.push(b'[');
                } else if b == 0x1b {
                    out.push(0x1b);
                } else {
                    out.push(0x1b);
                    out.push(b);
                    self.pending.clear();
                }
            } else if b.is_ascii_digit() || b == b';' {
                self.pending.push(b);
                if self.pending.len() >= MAX_CSI_PENDING {
                    out.extend_from_slice(&self.pending);
                    self.pending.clear();
                }
            } else {
                let params = &self.pending[2..];
                let digits_only = params.iter().all(|c| c.is_ascii_digit());
                match b {
                    b'F' if digits_only => {
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(params);
                        out.extend_from_slice(b"A\r");
                        self.pending.clear();
                    }
                    b'E' if digits_only => {
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(params);
                        out.extend_from_slice(b"B\r");
                        self.pending.clear();
                    }
                    b'`' if digits_only => {
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(params);
                        out.push(b'G');
                        self.pending.clear();
                    }
                    b'a' if digits_only => {
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(params);
                        out.push(b'C');
                        self.pending.clear();
                    }
                    b'e' if digits_only => {
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(params);
                        out.push(b'B');
                        self.pending.clear();
                    }
                    b'f' => {
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(params);
                        out.push(b'H');
                        self.pending.clear();
                    }
                    b's' if params.is_empty() => {
                        out.extend_from_slice(b"\x1b7");
                        self.pending.clear();
                    }
                    b'u' if params.is_empty() => {
                        out.extend_from_slice(b"\x1b8");
                        self.pending.clear();
                    }
                    0x1b => {
                        out.extend_from_slice(&self.pending);
                        self.pending.clear();
                        self.pending.push(0x1b);
                    }
                    _ => {
                        out.extend_from_slice(&self.pending);
                        out.push(b);
                        self.pending.clear();
                    }
                }
            }
        }
        Cow::Owned(out)
    }
}
// === END: [2026-11-30] Потоковый нормализатор CSI-последовательностей (CPL/CNL/HPA/HVP/SCOSC/SCORC) для vt100 0.15 ===

#[derive(Clone)]
pub struct SharedTerminal {
    pub parser: Arc<Mutex<Parser>>,
    raw_history: Arc<Mutex<VecDeque<u8>>>,
// === START: [2026-11-30] Поле ansi_norm в SharedTerminal ===
    ansi_norm: Arc<Mutex<AnsiNormalizer>>,
// === END: [2026-11-30] Поле ansi_norm в SharedTerminal ===
    output_seq: Arc<AtomicU64>,
    last_output_ms: Arc<AtomicU64>,
    progress: Arc<Mutex<Option<(f32, Instant)>>>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    hl_cache: Arc<Mutex<HighlightCache>>,
}

impl SharedTerminal {
    pub fn new(cols: u16, rows: u16) -> Self {
        let sb = GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed);
        Self {
            parser: Arc::new(Mutex::new(Parser::new(rows, cols, sb))),
            raw_history: Arc::new(Mutex::new(VecDeque::with_capacity(16 * 1024))),
// === START: [2026-11-30] Инициализация ansi_norm в SharedTerminal::new ===
            ansi_norm: Arc::new(Mutex::new(AnsiNormalizer::default())),
// === END: [2026-11-30] Инициализация ansi_norm в SharedTerminal::new ===
            output_seq: Arc::new(AtomicU64::new(0)),
            last_output_ms: Arc::new(AtomicU64::new(now_millis())),
            progress: Arc::new(Mutex::new(None)),
            repaint_ctx: Arc::new(Mutex::new(None)),
            hl_cache: Arc::new(Mutex::new(HighlightCache::default())),
        }
    }

// === START: [2026-11-30] Лёгкая заглушка SharedTerminal для RDP-вкладок (без лишнего scrollback буфера) ===
    pub fn empty_stub() -> Self {
        Self {
            parser: Arc::new(Mutex::new(Parser::new(1, 1, 0))),
            raw_history: Arc::new(Mutex::new(VecDeque::new())),
// === START: [2026-11-30] Инициализация ansi_norm в SharedTerminal::empty_stub ===
            ansi_norm: Arc::new(Mutex::new(AnsiNormalizer::default())),
// === END: [2026-11-30] Инициализация ansi_norm в SharedTerminal::empty_stub ===
            output_seq: Arc::new(AtomicU64::new(0)),
            last_output_ms: Arc::new(AtomicU64::new(now_millis())),
            progress: Arc::new(Mutex::new(None)),
            repaint_ctx: Arc::new(Mutex::new(None)),
            hl_cache: Arc::new(Mutex::new(HighlightCache::default())),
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
        let normalized: Cow<'_, [u8]> = if let Ok(mut norm) = self.ansi_norm.lock() {
            match norm.normalize(bytes) {
                Cow::Borrowed(_) => Cow::Borrowed(bytes),
                Cow::Owned(v) => Cow::Owned(v),
            }
        } else {
            Cow::Borrowed(bytes)
        };
        let data: &[u8] = normalized.as_ref();

        if let Ok(mut hist) = self.raw_history.lock() {
            hist.extend(data);
// === START: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
            trim_raw_history(&mut hist, MAX_RAW_HISTORY_BYTES);
// === END: [2026-11-30] Безопасная обрезка raw_history по границам строк и UTF-8 ===
        }

        let mut replies = Vec::new();
        if let Ok(mut parser) = self.parser.lock() {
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
                        parser.process(&data[processed_up_to..i + qlen]);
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
                parser.process(&data[processed_up_to..]);
            }
        }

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
                    let sb = GLOBAL_SCROLLBACK_LINES.load(Ordering::Relaxed);
                    let mut new_parser = Parser::new(rows, cols, sb);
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
// === START: [2026-11-30] Zero-alloc на пустых ячейках в get_recent_lines и get_selected_text ===
                    if cell.has_contents() {
                        row_str.push_str(&cell.contents());
                    } else {
                        row_str.push(' ');
                    }
// === END: [2026-11-30] Zero-alloc на пустых ячейках в get_recent_lines и get_selected_text ===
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
// === START: [2026-11-30] Zero-alloc на пустых ячейках в get_selected_text ===
                    if cell.has_contents() {
                        line_str.push_str(&cell.contents());
                    } else {
                        line_str.push(' ');
                    }
// === END: [2026-11-30] Zero-alloc на пустых ячейках в get_selected_text ===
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
}
// === END: [2026-11-30] Unit-тесты подсветки, прогресса и безопасной обрезки raw_history ===
// === END: [2026-11-27] Семантическая подсветка вывода терминала (IPv4, IPv6, MAC, URL, ошибки и статусы) ===
// === END: [2026-11-27] Эмулятор vt100 с поддержкой тем оформления (PureBlack, DarkPro, Dracula, Solarized, Gruvbox) ===
