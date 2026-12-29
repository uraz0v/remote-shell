// === START: [2026-11-27] Модуль RDP-подключений (встроенный IronRDP + внешний клиент macOS/Windows/Linux) ===
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
#[cfg(not(target_os = "android"))]
use std::process::Command;
// === START: [2026-11-30] Импорты AtomicBool/Ordering и RdpQuality ===
use std::sync::atomic::{AtomicBool, Ordering};
// === END: [2026-11-30] Импорты AtomicBool/Ordering и RdpQuality ===
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use ironrdp_cliprdr::backend::{ClipboardMessage, CliprdrBackend};
use ironrdp_cliprdr::pdu::{
    ClipboardFormat, ClipboardFormatId, ClipboardGeneralCapabilityFlags, FileContentsRequest,
    FileContentsResponse, FormatDataRequest, FormatDataResponse, LockDataId,
    OwnedFormatDataResponse,
};
use ironrdp_cliprdr::CliprdrClient;
use ironrdp_connector::connection_activation::{
    ConnectionActivationFactory, ConnectionActivationState,
};
use ironrdp_connector::credssp::CredsspSequence;
use ironrdp_connector::{
    self as connector, ClientConnector, ClientConnectorState, ConnectionOutcome, ConnectorError,
    ConnectorErrorExt, ConnectorResult, Credentials, DesktopSize, MultitransportResult, Sequence as _,
    ServerName,
};
use ironrdp_core::{impl_as_any, WriteBuf};
use ironrdp_displaycontrol::client::DisplayControlClient;
use ironrdp_dvc::DrdynvcClient;
#[cfg(not(target_os = "android"))]
use ironrdp_dvc::encode_dvc_messages;
// === START: [2026-11-27] Импорты MS-RDPEGFX (EGFX + OpenH264 + PersistentCache) ===
use ironrdp_egfx::cache::{
    CachedBitmap, PersistentCacheEntry, PersistentCacheError, PersistentCacheStore,
    MAX_CACHE_IMPORT_ENTRY_BYTES, SMALL_CACHE_BYTES, SMALL_CACHE_SLOTS,
};
use ironrdp_egfx::client::{GraphicsPipelineClient, GraphicsPipelineHandler};
use ironrdp_egfx::decode::H264Decoder;
#[cfg(not(target_os = "android"))]
use ironrdp_egfx::decode::OpenH264Decoder;
use ironrdp_egfx::pdu::CacheEntryMetadata;
// === END: [2026-11-27] Импорты MS-RDPEGFX (EGFX + OpenH264 + PersistentCache) ===
#[cfg(not(target_os = "android"))]
use ironrdp_svc::ChannelFlags;
use ironrdp_graphics::image_processing::PixelFormat;
use ironrdp_input::{
    Database as InputDatabase, MouseButton as RdpMouseButton, MousePosition, Operation as InputOp,
    Scancode, WheelRotations,
};
use ironrdp_pdu::gcc::{ConnectionType, KeyboardType};
// === START: [2026-12-01] Импорты PDU для однократного keepalive-пинга RDP после пробуждения ===
use ironrdp_pdu::geometry::InclusiveRectangle;
use ironrdp_pdu::rdp::capability_sets::{MajorPlatformType, RailSupportLevel};
use ironrdp_pdu::rdp::client_info::{CompressionType, PerformanceFlags, TimezoneInfo};
use ironrdp_pdu::rdp::headers::ShareDataPdu;
use ironrdp_pdu::rdp::refresh_rectangle::RefreshRectanglePdu;
// === END: [2026-12-01] Импорты PDU для однократного keepalive-пинга RDP после пробуждения ===
#[cfg(any(windows, target_os = "android"))]
use ironrdp_rdpdr::NoopRdpdrBackend;
use ironrdp_rdpdr::Rdpdr;
#[cfg(not(target_os = "android"))]
use ironrdp_rdpeusb::client::{UrbdrcControlClient, UrbdrcDeviceClient};
#[cfg(not(target_os = "android"))]
use ironrdp_rdpeusb::io::CompletionData;
#[cfg(not(target_os = "android"))]
use ironrdp_rdpeusb_native::{urbdrc_listener, UrbdrcEvent, UrbdrcEventKind, UsbRedirectionConfig};
use ironrdp_rdpsnd::client::{NoopRdpsndBackend, Rdpsnd};
use ironrdp_session::image::DecodedImage;
use ironrdp_session::{ActiveStage, ActiveStageBuilder, ActiveStageOutput};
use ironrdp_tokio::{
    complete_multitransport, connect_begin, mark_as_upgraded, perform_credssp,
    single_sequence_step, split_tokio_framed, Framed, FramedRead, FramedWrite, NetworkClient,
    TokioFramed, Upgraded,
};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

// === START: [2026-11-30] Импорт RdpQuality и FFI-счётчика буфера обмена macOS ===
use crate::profile::{Profile, RdpQuality};

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn urazov_pasteboard_change_count() -> i64;
// === START: [2026-12-15] FFI-проверка состояния CapsLock на macOS ===
    fn urazov_is_caps_lock_on() -> std::os::raw::c_int;
// === END: [2026-12-15] FFI-проверка состояния CapsLock на macOS ===
}

// === START: [2026-12-15] Кроссплатформенный запрос состояния CapsLock ===
pub fn local_caps_lock_state() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        Some(unsafe { urazov_is_caps_lock_on() != 0 })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
// === END: [2026-12-15] Кроссплатформенный запрос состояния CapsLock ===
// === END: [2026-11-30] Импорт RdpQuality и FFI-счётчика буфера обмена macOS ===

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RdpStatus {
    NeedPassword,
    NeedReconnect,
    Connecting,
    Connected,
    Error(String),
    Closed,
}

// === START: [2026-11-27] Zero-buffer очередь патчей/кадров RDP и поддержка картинок в буфере обмена ===
pub struct RdpFrameBuffer {
    pub width: u16,
    pub height: u16,
    pub full_frame: Option<(u16, u16, egui::ColorImage)>,
    pub patches: Vec<([usize; 2], egui::ColorImage)>,
}

impl RdpFrameBuffer {
    fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            full_frame: None,
            patches: Vec::new(),
        }
    }
}

pub enum RdpCmd {
    Ops(Vec<InputOp>),
// === START: [2026-11-30] Команды Resize с scale_pct и RequestFullFrame для возврата на вкладку ===
    Resize {
        width: u16,
        height: u16,
        scale_pct: u32,
    },
    RequestFullFrame,
// === END: [2026-11-30] Команды Resize с scale_pct и RequestFullFrame для возврата на вкладку ===
    LocalClipboardText(String),
    LocalClipboardImage(Vec<u8>),
// === START: [2026-11-30] Отложенный Ctrl+V после синхронизации буфера обмена CLIPRDR ===
    DelayedCtrlV {
        with_shift: bool,
        delay_ms: u64,
    },
// === END: [2026-11-30] Отложенный Ctrl+V после синхронизации буфера обмена CLIPRDR ===
// === START: [2026-12-01] Однократный keepalive-пинг RDP при пробуждении macOS ===
    ProbeAlive,
// === END: [2026-12-01] Однократный keepalive-пинг RDP при пробуждении macOS ===
// === START: [2026-12-15] Синхронизация lock-клавиш RDP ===
    SyncLocks {
        caps_lock: bool,
        num_lock: bool,
    },
// === END: [2026-12-15] Синхронизация lock-клавиш RDP ===
    CtrlAltDel,
    CtrlShiftEsc,
    Close,
}
// === END: [2026-11-27] Zero-buffer очередь патчей/кадров RDP и поддержка картинок в буфере обмена ===

// === START: [2026-11-30] Неблокирующий буфер обмена, пауза скрытых вкладок и динамический scale_pct в RdpSession ===
#[cfg(not(target_os = "android"))]
struct BusyReset(Arc<AtomicBool>);
#[cfg(not(target_os = "android"))]
impl Drop for BusyReset {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub struct RdpSession {
    pub profile: Profile,
    pub status: Arc<Mutex<RdpStatus>>,
    pub frame: Arc<Mutex<RdpFrameBuffer>>,
    tx: mpsc::UnboundedSender<RdpCmd>,
    last_sent_geom: (u16, u16, u32),
    last_actual_mismatch_retry: Option<(u16, u16)>,
// === START: [2026-12-15] Защита от повторного ресайза при aspect-locked Linux PipeWire ===
    aspect_adjusted_for: Option<(u16, u16)>,
// === END: [2026-12-15] Защита от повторного ресайза при aspect-locked Linux PipeWire ===
    pending_resize: Option<((u16, u16, u32), Instant)>,
    last_clipboard_check: Instant,
    #[cfg(target_os = "macos")]
    last_pasteboard_change_count: i64,
    clipboard_busy: Arc<AtomicBool>,
    last_clipboard_state: Arc<Mutex<(String, u64)>>,
    is_visible: Arc<AtomicBool>,
    repaint_ctx: Option<egui::Context>,
}

impl RdpSession {
    // === START: [2026-12-14] Компиляция current_pasteboard_count только на macOS (фикс clippy dead_code на Linux/Windows) ===
    #[cfg(target_os = "macos")]
    fn current_pasteboard_count() -> i64 {
        unsafe { urazov_pasteboard_change_count() }
    }
    // === END: [2026-12-14] Компиляция current_pasteboard_count только на macOS (фикс clippy dead_code на Linux/Windows) ===

    fn resolve_initial_geometry(
        profile: &Profile,
        initial_width: u16,
        initial_height: u16,
        initial_scale_pct: u32,
    ) -> (u16, u16, u32) {
        if profile.rdp_auto_resize {
            let (w, h) = adjust_rdp_dimensions(initial_width, initial_height);
            (w, h, snap_windows_scale_pct(initial_scale_pct as f32))
        } else {
            let (w, h) = adjust_rdp_dimensions(profile.rdp_width, profile.rdp_height);
            let scale = if w <= 1920 && h <= 1200 {
                100
            } else {
                snap_windows_scale_pct(initial_scale_pct as f32)
            };
            (w, h, scale)
        }
    }

    fn build_inactive(
        profile: Profile,
        status: RdpStatus,
        w: u16,
        h: u16,
        scale: u32,
        repaint_ctx: Option<egui::Context>,
    ) -> Self {
        let (tx, _rx) = mpsc::unbounded_channel();
        Self {
            profile,
            status: Arc::new(Mutex::new(status)),
            frame: Arc::new(Mutex::new(RdpFrameBuffer::new(w, h))),
            tx,
            last_sent_geom: (w, h, scale),
            last_actual_mismatch_retry: None,
            aspect_adjusted_for: None,
            pending_resize: None,
            last_clipboard_check: Instant::now(),
            #[cfg(target_os = "macos")]
            last_pasteboard_change_count: Self::current_pasteboard_count(),
            clipboard_busy: Arc::new(AtomicBool::new(false)),
            last_clipboard_state: Arc::new(Mutex::new((String::new(), 0))),
            is_visible: Arc::new(AtomicBool::new(true)),
            repaint_ctx,
        }
    }

    pub fn connect(
        profile: Profile,
        initial_width: u16,
        initial_height: u16,
        initial_scale_pct: u32,
        repaint_ctx: Option<egui::Context>,
    ) -> Self {
        let (w, h, scale_pct) =
            Self::resolve_initial_geometry(&profile, initial_width, initial_height, initial_scale_pct);

        let status = Arc::new(Mutex::new(RdpStatus::Connecting));
        let frame = Arc::new(Mutex::new(RdpFrameBuffer::new(w, h)));
        let (tx, rx) = mpsc::unbounded_channel();
        let is_visible = Arc::new(AtomicBool::new(true));
        let last_clipboard_state = Arc::new(Mutex::new((String::new(), 0u64)));

        let prof_clone = profile.clone();
        let status_clone = Arc::clone(&status);
        let frame_clone = Arc::clone(&frame);
        let ctx_clone = repaint_ctx.clone();
        let visible_clone = Arc::clone(&is_visible);
        let clip_state_clone = Arc::clone(&last_clipboard_state);

        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    *status_clone.lock().unwrap() =
                        RdpStatus::Error(format!("Ошибка запуска Tokio: {e}"));
                    if let Some(ctx) = ctx_clone {
                        ctx.request_repaint();
                    }
                    return;
                }
            };

            rt.block_on(run_rdp_loop(RdpLoopArgs {
                profile: prof_clone,
                init_w: w,
                init_h: h,
                scale_pct,
                cmd_rx: rx,
                status: status_clone,
                frame: frame_clone,
                is_visible: visible_clone,
                last_clipboard_state: clip_state_clone,
                repaint_ctx: ctx_clone,
            }));
        });

        Self {
            profile,
            status,
            frame,
            tx,
            last_sent_geom: (w, h, scale_pct),
            last_actual_mismatch_retry: None,
            aspect_adjusted_for: None,
            pending_resize: None,
            last_clipboard_check: Instant::now(),
            #[cfg(target_os = "macos")]
            last_pasteboard_change_count: Self::current_pasteboard_count(),
            clipboard_busy: Arc::new(AtomicBool::new(false)),
            last_clipboard_state,
            is_visible,
            repaint_ctx,
        }
    }

    pub fn pending_password(
        profile: Profile,
        initial_width: u16,
        initial_height: u16,
        initial_scale_pct: u32,
        repaint_ctx: Option<egui::Context>,
    ) -> Self {
        let (w, h, scale) =
            Self::resolve_initial_geometry(&profile, initial_width, initial_height, initial_scale_pct);
        Self::build_inactive(profile, RdpStatus::NeedPassword, w, h, scale, repaint_ctx)
    }

    pub fn deferred_connect(
        profile: Profile,
        repaint_ctx: Option<egui::Context>,
    ) -> Self {
        Self::build_inactive(profile, RdpStatus::NeedReconnect, 1280, 800, 100, repaint_ctx)
    }

    pub fn connect_with_password(
        &mut self,
        username: String,
        password: String,
        width: u16,
        height: u16,
        scale_pct: u32,
    ) {
        self.profile.username = username;
        self.profile.session_password = if password.is_empty() { None } else { Some(password) };
        self.reconnect(width, height, scale_pct);
    }

    pub fn reconnect(&mut self, width: u16, height: u16, scale_pct: u32) {
        self.close();
        let new_sess = Self::connect(
            self.profile.clone(),
            width,
            height,
            scale_pct,
            self.repaint_ctx.clone(),
        );
        *self = new_sess;
    }

// === START: [2026-12-01] Методы probe_alive и reconnect_last_geom для RDP ===
    pub fn probe_alive(&self) {
        let _ = self.tx.send(RdpCmd::ProbeAlive);
    }

    pub fn reconnect_last_geom(&mut self) {
        let (w, h, s) = self.last_sent_geom;
        self.reconnect(w.max(640), h.max(480), s.max(100));
    }
// === END: [2026-12-01] Методы probe_alive и reconnect_last_geom для RDP ===

    pub fn set_visible(&self, visible: bool) {
        let prev = self.is_visible.swap(visible, Ordering::AcqRel);
        if visible && !prev {
            let _ = self.tx.send(RdpCmd::RequestFullFrame);
        }
    }

    pub fn close(&self) {
        let _ = self.tx.send(RdpCmd::Close);
    }

    pub fn get_status(&self) -> RdpStatus {
        self.status.lock().unwrap().clone()
    }

    pub fn send_ops(&self, ops: Vec<InputOp>) {
        if !ops.is_empty() {
            let _ = self.tx.send(RdpCmd::Ops(ops));
        }
    }

    pub fn send_mouse_move(&self, x: u16, y: u16) {
        self.send_ops(vec![InputOp::MouseMove(MousePosition { x, y })]);
    }

    pub fn send_mouse_button(&self, button: RdpMouseButton, pressed: bool, x: u16, y: u16) {
        let mut ops = vec![InputOp::MouseMove(MousePosition { x, y })];
        if pressed {
            ops.push(InputOp::MouseButtonPressed(button));
        } else {
            ops.push(InputOp::MouseButtonReleased(button));
        }
        self.send_ops(ops);
    }

    pub fn send_wheel(&self, vertical: bool, delta: f32, x: u16, y: u16) {
        let units = (delta * 6.0).round().clamp(-32_400.0, 32_400.0) as i16;
        if units == 0 {
            return;
        }
        self.send_ops(vec![
            InputOp::MouseMove(MousePosition { x, y }),
            InputOp::WheelRotations(WheelRotations {
                is_vertical: vertical,
                rotation_units: units,
            }),
        ]);
    }

    pub fn send_key_scancode(&self, scancode: Scancode, pressed: bool) {
        let op = if pressed {
            InputOp::KeyPressed(scancode)
        } else {
            InputOp::KeyReleased(scancode)
        };
        self.send_ops(vec![op]);
    }

// === START: [2026-12-15] Атомарное нажатие-отпускание сканкода и синхронизация lock-клавиш ===
    pub fn send_scancode_tap(&self, scancode: Scancode) {
        self.send_ops(vec![
            InputOp::KeyPressed(scancode),
            InputOp::KeyReleased(scancode),
        ]);
    }

    pub fn send_sync_locks(&self, caps_lock: bool, num_lock: bool) {
        let _ = self.tx.send(RdpCmd::SyncLocks {
            caps_lock,
            num_lock,
        });
    }
// === END: [2026-12-15] Атомарное нажатие-отпускание сканкода и синхронизация lock-клавиш ===

    pub fn send_unicode_char(&self, ch: char) {
        self.send_ops(vec![
            InputOp::UnicodeKeyPressed(ch),
            InputOp::UnicodeKeyReleased(ch),
        ]);
    }

// === START: [2026-11-30] Атомарная отправка Ctrl+[Shift]+<scancode>, Unicode-вставка и синхронизированная вставка CLIPRDR ===
    pub fn send_ctrl_scancode_tap(&self, scancode: Scancode, with_shift: bool) {
        let mut ops = Vec::with_capacity(6);
        ops.push(InputOp::KeyPressed(Scancode::from_u16(0x1D)));
        if with_shift {
            ops.push(InputOp::KeyPressed(Scancode::from_u16(0x2A)));
        }
        ops.push(InputOp::KeyPressed(scancode));
        ops.push(InputOp::KeyReleased(scancode));
        if with_shift {
            ops.push(InputOp::KeyReleased(Scancode::from_u16(0x2A)));
        }
        ops.push(InputOp::KeyReleased(Scancode::from_u16(0x1D)));
        self.send_ops(ops);
    }

    pub fn send_text_unicode(&self, text: &str) {
        let mut ops = Vec::with_capacity(text.len() * 2);
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                let enter = Scancode::from_u16(0x1C);
                ops.push(InputOp::KeyPressed(enter));
                ops.push(InputOp::KeyReleased(enter));
            } else if !ch.is_control() {
                ops.push(InputOp::UnicodeKeyPressed(ch));
                ops.push(InputOp::UnicodeKeyReleased(ch));
            }
        }
        if !ops.is_empty() {
            self.send_ops(ops);
        }
    }

    pub fn sync_clipboard_and_paste(&mut self, text: Option<String>, with_shift: bool) {
        let sc_v = Scancode::from_u16(0x2F);
        if !self.profile.rdp_clipboard {
            if let Some(txt) = text {
                self.send_text_unicode(&txt);
            } else {
                self.send_ctrl_scancode_tap(sc_v, with_shift);
            }
            return;
        }

        if let Some(txt) = text {
            let need_sync = if let Ok(mut st) = self.last_clipboard_state.lock() {
                if st.0 != txt {
                    st.0 = txt.clone();
                    true
                } else {
                    false
                }
            } else {
                true
            };
            if need_sync {
                #[cfg(target_os = "macos")]
                {
                    self.last_pasteboard_change_count = Self::current_pasteboard_count();
                }
                let _ = self.tx.send(RdpCmd::LocalClipboardText(txt));
                let _ = self.tx.send(RdpCmd::DelayedCtrlV {
                    with_shift,
                    delay_ms: 80,
                });
            } else {
                self.send_ctrl_scancode_tap(sc_v, with_shift);
            }
            return;
        }

        #[cfg(target_os = "macos")]
        let changed = Self::current_pasteboard_count() != self.last_pasteboard_change_count;
        #[cfg(not(target_os = "macos"))]
        let changed = false;

        if changed {
            self.last_clipboard_check = Instant::now() - Duration::from_secs(1);
            self.tick(true);
            let _ = self.tx.send(RdpCmd::DelayedCtrlV {
                with_shift,
                delay_ms: 120,
            });
        } else {
            self.send_ctrl_scancode_tap(sc_v, with_shift);
        }
    }
// === END: [2026-11-30] Атомарная отправка Ctrl+[Shift]+<scancode>, Unicode-вставка и синхронизированная вставка CLIPRDR ===

    pub fn send_ctrl_alt_del(&self) {
        let _ = self.tx.send(RdpCmd::CtrlAltDel);
    }

    pub fn send_ctrl_shift_esc(&self) {
        let _ = self.tx.send(RdpCmd::CtrlShiftEsc);
    }

    pub fn request_resize(&mut self, width: u16, height: u16, scale_pct: u32) {
        if !self.profile.rdp_auto_resize {
            return;
        }
        let (tw, th) = adjust_rdp_dimensions(width, height);
        let ts = snap_windows_scale_pct(scale_pct as f32);
        let target = (tw, th, ts);
        if target == self.last_sent_geom {
            let actual = {
                let fb = self.frame.lock().unwrap();
                (fb.width, fb.height)
            };
// === START: [2026-12-15] Защита от серверного даунскейла PipeWire при фиксированных пропорциях экрана Linux RDP ===
            if actual.0 > 0 && actual != (tw, th) {
                if let Some((adj_w, adj_h)) =
                    circumscribe_aspect_locked_size((tw, th), actual, self.profile.rdp_quality)
                {
                    if self.aspect_adjusted_for != Some((tw, th)) && (adj_w, adj_h) != (tw, th) {
                        self.aspect_adjusted_for = Some((tw, th));
                        self.last_actual_mismatch_retry = Some((adj_w, adj_h));
                        self.pending_resize = Some(((adj_w, adj_h, ts), Instant::now()));
                    }
                    return;
                }
                if self.last_actual_mismatch_retry != Some((tw, th)) {
                    self.last_actual_mismatch_retry = Some((tw, th));
                    self.pending_resize = Some((target, Instant::now()));
                }
            } else if actual == (tw, th) {
                self.pending_resize = None;
            }
// === END: [2026-12-15] Защита от серверного даунскейла PipeWire при фиксированных пропорциях экрана Linux RDP ===
            return;
        }
        self.last_actual_mismatch_retry = None;
        self.aspect_adjusted_for = None;
        match self.pending_resize {
            Some((prev, _)) if prev == target => {}
            _ => {
                self.pending_resize = Some((target, Instant::now()));
            }
        }
    }

    pub fn force_resize_now(&mut self, width: u16, height: u16, scale_pct: u32) {
        if !self.profile.rdp_auto_resize {
            return;
        }
        let (tw, th) = adjust_rdp_dimensions(width, height);
        let ts = snap_windows_scale_pct(scale_pct as f32);
        self.pending_resize = None;
        self.last_actual_mismatch_retry = None;
        self.last_sent_geom = (tw, th, ts);
        let _ = self.tx.send(RdpCmd::Resize {
            width: tw,
            height: th,
            scale_pct: ts,
        });
    }

    pub fn tick(&mut self, is_focused: bool) {
        if let Some(((w, h, scale_pct), since)) = self.pending_resize {
            if since.elapsed() >= Duration::from_millis(350) {
                self.pending_resize = None;
                self.last_sent_geom = (w, h, scale_pct);
                let _ = self.tx.send(RdpCmd::Resize {
                    width: w,
                    height: h,
                    scale_pct,
                });
            }
        }

        if !is_focused || !self.profile.rdp_clipboard {
            return;
        }

        #[cfg(target_os = "macos")]
        let should_poll = {
            if self.last_clipboard_check.elapsed() < Duration::from_millis(350) {
                false
            } else {
                self.last_clipboard_check = Instant::now();
                let cc = Self::current_pasteboard_count();
                if cc == self.last_pasteboard_change_count {
                    false
                } else if !self.clipboard_busy.swap(true, Ordering::AcqRel) {
                    self.last_pasteboard_change_count = cc;
                    true
                } else {
                    false
                }
            }
        };

        #[cfg(not(target_os = "macos"))]
        let should_poll = {
            if self.last_clipboard_check.elapsed() < Duration::from_millis(600) {
                false
            } else {
                self.last_clipboard_check = Instant::now();
                !self.clipboard_busy.swap(true, Ordering::AcqRel)
            }
        };

        if should_poll {
            #[cfg(not(target_os = "android"))]
            {
                let busy = Arc::clone(&self.clipboard_busy);
                let state = Arc::clone(&self.last_clipboard_state);
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let _guard = BusyReset(busy);
                    let Ok(mut cb) = arboard::Clipboard::new() else {
                        return;
                    };
                    if let Ok(txt) = cb.get_text() {
                        if !txt.is_empty() {
                            let changed = {
                                let mut st = state.lock().unwrap();
                                if txt != st.0 {
                                    st.0 = txt.clone();
                                    true
                                } else {
                                    false
                                }
                            };
                            if changed {
                                let _ = tx.send(RdpCmd::LocalClipboardText(txt));
                            }
                            return;
                        }
                    }
                    if let Ok(img) = cb.get_image() {
                        let sig = fast_img_sig(img.width, img.height, &img.bytes);
                        if sig != 0 {
                            let changed = {
                                let mut st = state.lock().unwrap();
                                if sig != st.1 {
                                    st.1 = sig;
                                    true
                                } else {
                                    false
                                }
                            };
                            if changed {
                                if let Some(dib) = encode_rgba_to_dib(img.width, img.height, &img.bytes) {
                                    let _ = tx.send(RdpCmd::LocalClipboardImage(dib));
                                }
                            }
                        }
                    }
                });
            }
            #[cfg(target_os = "android")]
            self.clipboard_busy.store(false, Ordering::Release);
        }
    }
}
// === END: [2026-11-30] Неблокирующий буфер обмена, пауза скрытых вкладок и динамический scale_pct в RdpSession ===

impl Drop for RdpSession {
    fn drop(&mut self) {
        self.close();
    }
}

// === START: [2026-11-30] Пропорциональный расчёт геометрии и Windows DPI для 34" и HiDPI экранов ===
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RdpTargetGeometry {
    pub width: u16,
    pub height: u16,
    pub scale_pct: u32,
}

pub fn adjust_rdp_dimensions(width: u16, height: u16) -> (u16, u16) {
    let w = width.clamp(320, 8192) & !1; // ширина должна быть чётной по спецификации MS-RDPEDISP
    let h = height.clamp(240, 8192);
    (w, h)
}

pub fn snap_windows_scale_pct(raw_pct: f32) -> u32 {
    const STEPS: &[u32] = &[100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];
    let clamped = raw_pct.clamp(100.0, 500.0);
    *STEPS
        .iter()
        .min_by(|&&a, &&b| {
            (a as f32 - clamped)
                .abs()
                .partial_cmp(&(b as f32 - clamped).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(&100)
}

pub fn compute_rdp_target_geometry(
    logical_width: f32,
    logical_height: f32,
    pixels_per_point: f32,
    quality: RdpQuality,
) -> RdpTargetGeometry {
    compute_rdp_target_geometry_with_mode(logical_width, logical_height, pixels_per_point, quality, false)
}

// === START: [2026-12-15] Расчёт целевой геометрии RDP с режимом логического масштаба 1x и защитой от даунскейла PipeWire ===
pub fn compute_rdp_target_geometry_with_mode(
    logical_width: f32,
    logical_height: f32,
    pixels_per_point: f32,
    quality: RdpQuality,
    logical_scale_1x: bool,
) -> RdpTargetGeometry {
    let lw = logical_width.max(320.0);
    let lh = logical_height.max(240.0);
    let ppp = if logical_scale_1x {
        1.0
    } else {
        pixels_per_point.clamp(0.5, 4.0)
    };

    let phys_w = (lw * ppp).max(320.0);
    let phys_h = (lh * ppp).max(240.0);

    let (max_dim, max_area) = match quality {
        RdpQuality::Low => (2560.0_f32, 2560.0_f32 * 1600.0_f32),
        RdpQuality::Balanced => (4096.0_f32, 4096.0_f32 * 2160.0_f32),
        RdpQuality::Ultra => (8192.0_f32, 6400.0_f32 * 3200.0_f32),
    };

    let mut scale = 1.0_f32.min(max_dim / phys_w).min(max_dim / phys_h);
    let area = (phys_w * scale) * (phys_h * scale);
    if area > max_area {
        scale *= (max_area / area).sqrt();
    }

    let raw_w = (phys_w * scale).round().clamp(320.0, 8192.0) as u16;
    let raw_h = (phys_h * scale).round().clamp(240.0, 8192.0) as u16;
    let (width, height) = adjust_rdp_dimensions(raw_w, raw_h);

    let scale_pct = if logical_scale_1x {
        100
    } else {
        let actual_ratio = (f32::from(width) / lw).min(f32::from(height) / lh);
        snap_windows_scale_pct(actual_ratio * 100.0)
    };

    RdpTargetGeometry {
        width,
        height,
        scale_pct,
    }
}

pub fn circumscribe_aspect_locked_size(
    requested: (u16, u16),
    actual: (u16, u16),
    quality: RdpQuality,
) -> Option<(u16, u16)> {
    let (tw, th) = requested;
    let (aw, ah) = actual;
    if aw < 320 || ah < 240 || (aw == tw && ah == th) {
        return None;
    }
    let max_dim = match quality {
        RdpQuality::Low => 2560.0_f32,
        RdpQuality::Balanced => 4096.0_f32,
        RdpQuality::Ultra => 8192.0_f32,
    };
    let aspect = f32::from(aw) / f32::from(ah);
    let w_matched = (i32::from(aw) - i32::from(tw)).abs() <= 2 && ah.saturating_add(8) < th;
    let h_matched = (i32::from(ah) - i32::from(th)).abs() <= 2 && aw.saturating_add(8) < tw;
    if w_matched {
        let new_w = (f32::from(th) * aspect).round().clamp(320.0, max_dim) as u16;
        Some(adjust_rdp_dimensions(new_w, th))
    } else if h_matched {
        let new_h = (f32::from(tw) / aspect).round().clamp(240.0, max_dim) as u16;
        Some(adjust_rdp_dimensions(tw, new_h))
    } else {
        None
    }
}
// === END: [2026-12-15] Расчёт целевой геометрии RDP с режимом логического масштаба 1x и защитой от даунскейла PipeWire ===
// === END: [2026-11-30] Пропорциональный расчёт геометрии и Windows DPI для 34" и HiDPI экранов ===

pub fn egui_key_to_scancode(key: egui::Key) -> Option<Scancode> {
    use egui::Key;
    let code: u16 = match key {
        Key::Escape => 0x01,
        Key::Num1 => 0x02,
        Key::Num2 => 0x03,
        Key::Num3 => 0x04,
        Key::Num4 => 0x05,
        Key::Num5 => 0x06,
        Key::Num6 => 0x07,
        Key::Num7 => 0x08,
        Key::Num8 => 0x09,
        Key::Num9 => 0x0A,
        Key::Num0 => 0x0B,
        Key::Minus => 0x0C,
        Key::Equals => 0x0D,
        Key::Backspace => 0x0E,
        Key::Tab => 0x0F,
        Key::Q => 0x10,
        Key::W => 0x11,
        Key::E => 0x12,
        Key::R => 0x13,
        Key::T => 0x14,
        Key::Y => 0x15,
        Key::U => 0x16,
        Key::I => 0x17,
        Key::O => 0x18,
        Key::P => 0x19,
        Key::OpenBracket => 0x1A,
        Key::CloseBracket => 0x1B,
        Key::Enter => 0x1C,
        Key::A => 0x1E,
        Key::S => 0x1F,
        Key::D => 0x20,
        Key::F => 0x21,
        Key::G => 0x22,
        Key::H => 0x23,
        Key::J => 0x24,
        Key::K => 0x25,
        Key::L => 0x26,
        Key::Semicolon => 0x27,
        Key::Quote => 0x28,
        Key::Backtick => 0x29,
        Key::Backslash => 0x2B,
        Key::Z => 0x2C,
        Key::X => 0x2D,
        Key::C => 0x2E,
        Key::V => 0x2F,
        Key::B => 0x30,
        Key::N => 0x31,
        Key::M => 0x32,
        Key::Comma => 0x33,
        Key::Period => 0x34,
        Key::Slash => 0x35,
        Key::Space => 0x39,
        Key::F1 => 0x3B,
        Key::F2 => 0x3C,
        Key::F3 => 0x3D,
        Key::F4 => 0x3E,
        Key::F5 => 0x3F,
        Key::F6 => 0x40,
        Key::F7 => 0x41,
        Key::F8 => 0x42,
        Key::F9 => 0x43,
        Key::F10 => 0x44,
        Key::F11 => 0x57,
        Key::F12 => 0x58,
        Key::Home => 0xE047,
        Key::ArrowUp => 0xE048,
        Key::PageUp => 0xE049,
        Key::ArrowLeft => 0xE04B,
        Key::ArrowRight => 0xE04D,
        Key::End => 0xE04F,
        Key::ArrowDown => 0xE050,
        Key::PageDown => 0xE051,
        Key::Insert => 0xE052,
        Key::Delete => 0xE053,
// === START: [2026-12-15] Расширение таблицы сканкодов RDP (CapsLock, NumLock, ScrollLock, Plus, IntlBackslash, PrintScreen, Menu) ===
        Key::CapsLock => 0x3A,
        Key::NumLock => 0x45,
        Key::ScrollLock => 0x46,
        Key::Plus => 0x4E,
        Key::IntlBackslash => 0x56,
        Key::PrintScreen => 0xE037,
        Key::Menu => 0xE05D,
// === END: [2026-12-15] Расширение таблицы сканкодов RDP (CapsLock, NumLock, ScrollLock, Plus, IntlBackslash, PrintScreen, Menu) ===
        _ => return None,
    };
    Some(Scancode::from_u16(code))
}

fn resolve_addrs_ipv4_first(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let clean_host = crate::session::clean_host_for_socket(host);
    let addrs: Vec<SocketAddr> = (clean_host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Ошибка DNS для {clean_host}:{port}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("Не найдены адреса для {clean_host}:{port}"));
    }
    let mut v4: Vec<SocketAddr> = addrs.iter().copied().filter(|a| a.is_ipv4()).collect();
    let v6: Vec<SocketAddr> = addrs.into_iter().filter(|a| a.is_ipv6()).collect();
    v4.extend(v6);
    Ok(v4)
}

async fn connect_tcp_ipv4_first(host: &str, port: u16) -> Result<TcpStream, String> {
    let addrs = resolve_addrs_ipv4_first(host, port)?;
    let mut last_err = String::new();
    for addr in addrs {
        match tokio::time::timeout(Duration::from_secs(8), TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => {
                let _ = stream.set_nodelay(true);
// === START: [2026-12-01] TCP Keepalive и TCP_RXT_CONNDROPTIME для RDP-сокета ===
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                {
                    use std::os::unix::io::AsRawFd;
                    crate::session::configure_tcp_keepalive_raw_fd(
                        stream.as_raw_fd(),
                        crate::session::global_ssh_keepalive_secs(),
                    );
                }
// === END: [2026-12-01] TCP Keepalive и TCP_RXT_CONNDROPTIME для RDP-сокета ===
                return Ok(stream);
            }
            Ok(Err(e)) => last_err = e.to_string(),
            Err(_) => last_err = "таймаут подключения".to_string(),
        }
    }
    Err(format!("Не удалось подключиться к {host}:{port}: {last_err}"))
}

// === START: [2026-11-27] Буфер обмена (CLIPRDR поверх arboard: текст и изображения CF_DIB) ===
fn fast_img_sig(w: usize, h: usize, bytes: &[u8]) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    if w == 0 || h == 0 || bytes.is_empty() {
        return 0;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    bytes.len().hash(&mut hasher);
    let step = (bytes.len() / 64).max(1);
    for &b in bytes.iter().step_by(step) {
        b.hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(not(target_os = "android"))]
fn encode_rgba_to_dib(w: usize, h: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 || w > 8192 || h > 8192 {
        return None;
    }
    let img_bytes = w * h * 4;
    let mut dib = Vec::with_capacity(40 + img_bytes);
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&(w as i32).to_le_bytes()); // biWidth
    dib.extend_from_slice(&(h as i32).to_le_bytes()); // biHeight (>0 = bottom-up)
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    dib.extend_from_slice(&(img_bytes as u32).to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    let stride = w * 4;
    for y in (0..h).rev() {
        let row = &rgba[y * stride..(y + 1) * stride];
// === START: [2026-11-30] Использование as_chunks в encode_rgba_to_dib (clippy) ===
        let (chunks, _) = row.as_chunks::<4>();
        for px in chunks {
            dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
// === END: [2026-11-30] Использование as_chunks в encode_rgba_to_dib (clippy) ===
    }
    Some(dib)
}

fn decode_dib_to_rgba(dib: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if dib.len() < 40 {
        return None;
    }
    let bi_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if bi_size < 40 || bi_size > dib.len() {
        return None;
    }
    let w_raw = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let h_raw = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    if w_raw <= 0 || h_raw == 0 || w_raw > 8192 || h_raw.abs() > 8192 {
        return None;
    }
    let w = w_raw as usize;
    let top_down = h_raw < 0;
    let h = h_raw.unsigned_abs() as usize;
    let bpp = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let comp = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;
    let bitfields_extra = if comp == 3 && bi_size == 40 { 12 } else { 0 };
    let px_off = bi_size + bitfields_extra + clr_used * 4;
    if px_off >= dib.len() || (comp != 0 && comp != 3) {
        return None;
    }
    let pixels = &dib[px_off..];
    let mut rgba = vec![0u8; w * h * 4];
    match bpp {
        32 => {
            let row_stride = w * 4;
            if pixels.len() < row_stride * h {
                return None;
            }
            for row in 0..h {
                let src_y = if top_down { row } else { h - 1 - row };
                let src = &pixels[src_y * row_stride..(src_y + 1) * row_stride];
                let dst = &mut rgba[row * row_stride..(row + 1) * row_stride];
// === START: [2026-11-30] Использование as_chunks в decode_dib_to_rgba (clippy) ===
                let (src_chunks, _) = src.as_chunks::<4>();
                let (dst_chunks, _) = dst.as_chunks_mut::<4>();
                for (s, d) in src_chunks.iter().zip(dst_chunks.iter_mut()) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = if comp == 0 && s[3] == 0 { 255 } else { s[3] };
                }
            }
        }
        24 => {
            let row_stride = (w * 3 + 3) & !3;
            if pixels.len() < row_stride * h {
                return None;
            }
            for row in 0..h {
                let src_y = if top_down { row } else { h - 1 - row };
                let src = &pixels[src_y * row_stride..src_y * row_stride + w * 3];
                let dst = &mut rgba[row * w * 4..(row + 1) * w * 4];
                let (src_chunks, _) = src.as_chunks::<3>();
                let (dst_chunks, _) = dst.as_chunks_mut::<4>();
                for (s, d) in src_chunks.iter().zip(dst_chunks.iter_mut()) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
// === END: [2026-11-30] Использование as_chunks в decode_dib_to_rgba (clippy) ===
            }
        }
        _ => return None,
    }
    Some((w, h, rgba))
}

#[derive(Debug)]
struct ArboardCliprdrBackend {
    tx: mpsc::UnboundedSender<ClipboardMessage>,
    local_text: Arc<Mutex<String>>,
    local_image_dib: Arc<Mutex<Option<Vec<u8>>>>,
    last_clipboard_state: Arc<Mutex<(String, u64)>>,
    temp_dir: String,
    remote_requested_fmt: Option<ClipboardFormatId>,
}

impl ArboardCliprdrBackend {
    fn new(
        tx: mpsc::UnboundedSender<ClipboardMessage>,
        local_text: Arc<Mutex<String>>,
        local_image_dib: Arc<Mutex<Option<Vec<u8>>>>,
        last_clipboard_state: Arc<Mutex<(String, u64)>>,
    ) -> Self {
        let temp_dir = std::env::temp_dir().to_string_lossy().to_string();
        Self {
            tx,
            local_text,
            local_image_dib,
            last_clipboard_state,
            temp_dir,
            remote_requested_fmt: None,
        }
    }
}

impl_as_any!(ArboardCliprdrBackend);

impl CliprdrBackend for ArboardCliprdrBackend {
    fn temporary_directory(&self) -> &str {
        &self.temp_dir
    }

    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        ClipboardGeneralCapabilityFlags::USE_LONG_FORMAT_NAMES
    }

    fn on_ready(&mut self) {}

    fn on_request_format_list(&mut self) {
        #[cfg(not(target_os = "android"))]
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(txt) = cb.get_text() {
                if !txt.is_empty() {
                    *self.local_text.lock().unwrap() = txt;
                    let formats = vec![ClipboardFormat::new(ClipboardFormatId::CF_UNICODETEXT)];
                    let _ = self.tx.send(ClipboardMessage::SendInitiateCopy(formats));
                    return;
                }
            }
            if let Ok(img) = cb.get_image() {
                if let Some(dib) = encode_rgba_to_dib(img.width, img.height, &img.bytes) {
                    *self.local_image_dib.lock().unwrap() = Some(dib);
                    let formats = vec![ClipboardFormat::new(ClipboardFormatId::CF_DIB)];
                    let _ = self.tx.send(ClipboardMessage::SendInitiateCopy(formats));
                }
            }
        }
    }

    fn on_process_negotiated_capabilities(&mut self, _caps: ClipboardGeneralCapabilityFlags) {}

    fn on_remote_copy(&mut self, available_formats: &[ClipboardFormat]) {
        if available_formats
            .iter()
            .any(|f| f.id == ClipboardFormatId::CF_UNICODETEXT)
        {
            self.remote_requested_fmt = Some(ClipboardFormatId::CF_UNICODETEXT);
            let _ = self
                .tx
                .send(ClipboardMessage::SendInitiatePaste(ClipboardFormatId::CF_UNICODETEXT));
        } else if available_formats
            .iter()
            .any(|f| f.id == ClipboardFormatId::CF_DIB)
        {
            self.remote_requested_fmt = Some(ClipboardFormatId::CF_DIB);
            let _ = self
                .tx
                .send(ClipboardMessage::SendInitiatePaste(ClipboardFormatId::CF_DIB));
        } else {
            self.remote_requested_fmt = None;
        }
    }

    fn on_format_data_request(&mut self, request: FormatDataRequest) {
        if request.format == ClipboardFormatId::CF_UNICODETEXT {
            let text = self.local_text.lock().unwrap().clone();
            let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
            for u in text.encode_utf16() {
                bytes.extend_from_slice(&u.to_le_bytes());
            }
            bytes.extend_from_slice(&[0u8, 0u8]);
            let resp = OwnedFormatDataResponse::new_data(bytes);
            let _ = self.tx.send(ClipboardMessage::SendFormatData(resp));
        } else if request.format == ClipboardFormatId::CF_DIB {
            if let Some(dib) = self.local_image_dib.lock().unwrap().clone() {
                let resp = OwnedFormatDataResponse::new_data(dib);
                let _ = self.tx.send(ClipboardMessage::SendFormatData(resp));
            } else {
                let _ = self
                    .tx
                    .send(ClipboardMessage::SendFormatData(OwnedFormatDataResponse::new_error()));
            }
        } else {
            let _ = self
                .tx
                .send(ClipboardMessage::SendFormatData(OwnedFormatDataResponse::new_error()));
        }
    }

    fn on_format_data_response(&mut self, response: FormatDataResponse<'_>) {
        if response.is_error() {
            return;
        }
        let data = response.data();
        if self.remote_requested_fmt == Some(ClipboardFormatId::CF_DIB) {
            if let Some((width, height, rgba)) = decode_dib_to_rgba(data) {
// === START: [2026-11-30] Предотвращение эха при копировании картинки из RDP в macOS ===
                let sig = fast_img_sig(width, height, &rgba);
                self.last_clipboard_state.lock().unwrap().1 = sig;
// === END: [2026-11-30] Предотвращение эха при копировании картинки из RDP в macOS ===
                #[cfg(not(target_os = "android"))]
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_image(arboard::ImageData {
                        width,
                        height,
                        bytes: std::borrow::Cow::Owned(rgba),
                    });
                }
                #[cfg(target_os = "android")]
                let _ = rgba;
            }
            return;
        }
        if data.len() >= 2 {
// === START: [2026-11-30] Использование as_chunks::<2> для UTF-16 буфера обмена (clippy) ===
            let (u16_chunks, _) = data.as_chunks::<2>();
            let u16s: Vec<u16> = u16_chunks
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&u| u != 0)
                .collect();
// === END: [2026-11-30] Использование as_chunks::<2> для UTF-16 буфера обмена (clippy) ===
            if let Ok(text) = String::from_utf16(&u16s) {
                if !text.is_empty() {
                    *self.local_text.lock().unwrap() = text.clone();
// === START: [2026-11-30] Предотвращение эха при копировании текста из RDP в macOS ===
                    self.last_clipboard_state.lock().unwrap().0 = text.clone();
// === END: [2026-11-30] Предотвращение эха при копировании текста из RDP в macOS ===
                    #[cfg(not(target_os = "android"))]
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(text);
                    }
                }
            }
        }
    }

    fn on_file_contents_request(&mut self, _request: FileContentsRequest) {}
    fn on_file_contents_response(&mut self, _response: FileContentsResponse<'_>) {}
    fn on_lock(&mut self, _data_id: LockDataId) {}
    fn on_unlock(&mut self, _data_id: LockDataId) {}
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
}
// === END: [2026-11-27] Буфер обмена (CLIPRDR поверх arboard: текст и изображения CF_DIB) ===

struct NoopNetworkClient;
impl NetworkClient for NoopNetworkClient {
    async fn send(
        &mut self,
        _request: &ironrdp_connector::sspi::generator::NetworkRequest,
    ) -> ConnectorResult<Vec<u8>> {
        Err(ConnectorError::general("KDC HTTP proxy not configured"))
    }
}

// === START: [2026-11-27] Обработчик EGFX (MS-RDPEGFX), дисковый кеш и реактивация DeactivateAll ===
// === START: [2026-12-15] Обработчик EGFX с режимом чёткого текста (AVC_DISABLED -> RemoteFX Progressive / ClearCodec) ===
struct CustomGfxHandler {
    sharp_text_no_avc420: bool,
}

impl GraphicsPipelineHandler for CustomGfxHandler {
    fn capabilities(&self) -> Vec<ironrdp_egfx::pdu::CapabilitySet> {
        use ironrdp_egfx::pdu::{
            CapabilitiesV103Flags, CapabilitiesV104Flags, CapabilitiesV107Flags,
            CapabilitiesV10Flags, CapabilitiesV81Flags, CapabilitiesV8Flags, CapabilitySet,
        };
        if !self.sharp_text_no_avc420 {
            return vec![
                CapabilitySet::V10_7 {
                    flags: CapabilitiesV107Flags::SMALL_CACHE,
                },
                CapabilitySet::V10_6 {
                    flags: CapabilitiesV104Flags::SMALL_CACHE,
                },
                CapabilitySet::V10_5 {
                    flags: CapabilitiesV104Flags::SMALL_CACHE,
                },
                CapabilitySet::V10_4 {
                    flags: CapabilitiesV104Flags::SMALL_CACHE,
                },
                CapabilitySet::V10_3 {
                    flags: CapabilitiesV103Flags::empty(),
                },
                CapabilitySet::V10_2 {
                    flags: CapabilitiesV10Flags::SMALL_CACHE,
                },
                CapabilitySet::V10_1,
                CapabilitySet::V10 {
                    flags: CapabilitiesV10Flags::SMALL_CACHE,
                },
                CapabilitySet::V8_1 {
                    flags: CapabilitiesV81Flags::AVC420_ENABLED | CapabilitiesV81Flags::SMALL_CACHE,
                },
                CapabilitySet::V8 {
                    flags: CapabilitiesV8Flags::SMALL_CACHE,
                },
            ];
        }
        vec![
            CapabilitySet::V10_7 {
                flags: CapabilitiesV107Flags::SMALL_CACHE | CapabilitiesV107Flags::AVC_DISABLED,
            },
            CapabilitySet::V10_6 {
                flags: CapabilitiesV104Flags::SMALL_CACHE | CapabilitiesV104Flags::AVC_DISABLED,
            },
            CapabilitySet::V10_5 {
                flags: CapabilitiesV104Flags::SMALL_CACHE | CapabilitiesV104Flags::AVC_DISABLED,
            },
            CapabilitySet::V10_4 {
                flags: CapabilitiesV104Flags::SMALL_CACHE | CapabilitiesV104Flags::AVC_DISABLED,
            },
            CapabilitySet::V10_3 {
                flags: CapabilitiesV103Flags::AVC_DISABLED,
            },
            CapabilitySet::V10_2 {
                flags: CapabilitiesV10Flags::SMALL_CACHE | CapabilitiesV10Flags::AVC_DISABLED,
            },
            CapabilitySet::V10 {
                flags: CapabilitiesV10Flags::SMALL_CACHE | CapabilitiesV10Flags::AVC_DISABLED,
            },
            CapabilitySet::V8 {
                flags: CapabilitiesV8Flags::SMALL_CACHE,
            },
        ]
    }
}
// === END: [2026-12-15] Обработчик EGFX с режимом чёткого текста (AVC_DISABLED -> RemoteFX Progressive / ClearCodec) ===

// === START: [2026-11-30] Персональный EGFX кеш по хосту/порту и уникальный .tmp файл без гонки ===
struct DiskPersistentCache {
    path: PathBuf,
    host_hash: u64,
    loaded: std::collections::HashMap<u64, PersistentCacheEntry>,
}

impl DiskPersistentCache {
    fn open(host: &str, port: u16) -> Self {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        host.trim().to_lowercase().hash(&mut hasher);
        port.hash(&mut hasher);
        let host_hash = hasher.finish();
        #[cfg(target_os = "android")]
        let dir = crate::profile::app_data_dir().join("cache");
        #[cfg(not(target_os = "android"))]
        let dir = dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
// === START: [2026-12-08] Каталог кеша Remote Shell ===
            .join("remote-shell");
// === END: [2026-12-08] Каталог кеша Remote Shell ===
        Self {
            path: dir.join(format!("egfx_cache_{host_hash:016x}.bin")),
            host_hash,
            loaded: std::collections::HashMap::new(),
        }
    }
}
// === END: [2026-11-30] Персональный EGFX кеш по хосту/порту и уникальный .tmp файл без гонки ===

impl PersistentCacheStore for DiskPersistentCache {
    fn entries(&mut self) -> Result<Vec<CacheEntryMetadata>, PersistentCacheError> {
        self.loaded.clear();
        let data = match std::fs::read(&self.path) {
            Ok(d) => d,
            Err(_) => return Ok(Vec::new()),
        };
        if data.len() < 9 || &data[..5] != b"EGFX1" {
            return Ok(Vec::new());
        }
        let count = u32::from_le_bytes([data[5], data[6], data[7], data[8]]) as usize;
        let max_count = count.min(SMALL_CACHE_SLOTS as usize);
        let mut pos = 9usize;
        let mut meta = Vec::new();
        let mut total_bytes = 0usize;

        for _ in 0..max_count {
            if pos + 16 > data.len() {
                break;
            }
            let cache_key = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap());
            let width = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
            let height = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
            let len = u32::from_le_bytes(data[pos + 12..pos + 16].try_into().unwrap()) as usize;
            pos += 16;
            if pos + len > data.len() {
                break;
            }
            let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
            if len > 0 && len == expected && len <= MAX_CACHE_IMPORT_ENTRY_BYTES && total_bytes + len <= SMALL_CACHE_BYTES {
                let pixels = data[pos..pos + len].to_vec();
                total_bytes += len;
                meta.push(CacheEntryMetadata {
                    cache_key,
                    bitmap_len: len as u32,
                });
                self.loaded.insert(
                    cache_key,
                    PersistentCacheEntry {
                        cache_key,
                        width,
                        height,
                        data: pixels,
                    },
                );
            }
            pos += len;
        }
        Ok(meta)
    }

    fn load(&mut self, cache_key: u64) -> Result<Option<PersistentCacheEntry>, PersistentCacheError> {
        Ok(self.loaded.remove(&cache_key))
    }

    fn import_finished(&mut self) {
        self.loaded.clear();
        self.loaded.shrink_to_fit();
    }

    fn save(&mut self, entries: &[CachedBitmap<'_>]) -> Result<(), PersistentCacheError> {
        use std::io::Write as _;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut valid: Vec<&CachedBitmap<'_>> = Vec::new();
        let mut total = 0usize;
        for e in entries {
            let expected = (e.width as usize).saturating_mul(e.height as usize).saturating_mul(4);
            if !e.data.is_empty()
                && e.data.len() == expected
                && e.data.len() <= MAX_CACHE_IMPORT_ENTRY_BYTES
                && valid.len() < SMALL_CACHE_SLOTS as usize
                && total + e.data.len() <= SMALL_CACHE_BYTES
            {
                total += e.data.len();
                valid.push(e);
            }
        }
// === START: [2026-11-30] Уникальный временный файл egfx_cache для безопасной параллельной записи ===
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp_name = format!(
            "egfx_cache_{:016x}.{}.{}.tmp",
            self.host_hash,
            std::process::id(),
            nanos
        );
        let tmp = self
            .path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join(tmp_name);
// === END: [2026-11-30] Уникальный временный файл egfx_cache для безопасной параллельной записи ===
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(b"EGFX1")?;
        f.write_all(&(valid.len() as u32).to_le_bytes())?;
        for e in valid {
            f.write_all(&e.cache_key.to_le_bytes())?;
            f.write_all(&e.width.to_le_bytes())?;
            f.write_all(&e.height.to_le_bytes())?;
            f.write_all(&(e.data.len() as u32).to_le_bytes())?;
            f.write_all(e.data)?;
        }
        f.flush()?;
        drop(f);
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

struct ReactivationResult {
    desktop_size: DesktopSize,
    share_id: u32,
    enable_server_pointer: bool,
    pointer_software_rendering: bool,
    static_channel_chunk_size: usize,
}

async fn run_reactivation<R, W>(
    factory: &ConnectionActivationFactory,
    framed_read: &mut Framed<R>,
    framed_write: &mut Framed<W>,
) -> ConnectorResult<Option<ReactivationResult>>
where
    R: FramedRead,
    W: FramedWrite,
{
    let mut seq = factory.create();
    let mut buf = WriteBuf::new();
    loop {
        let input_bytes = match seq.next_pdu_hint() {
            Some(hint) => framed_read
                .read_by_hint(hint)
                .await
                .map_err(|e| ironrdp_connector::custom_err!("reactivation read", e))?,
            None => ironrdp_tokio::bytes::Bytes::new(),
        };
        buf.clear();
        let written = seq.step(&input_bytes, None, &mut buf)?;
        if let Some(len) = written.size() {
            framed_write
                .write_all(&buf[..len])
                .await
                .map_err(|e| ironrdp_connector::custom_err!("reactivation write", e))?;
        }
        match seq.connection_activation_state() {
            ConnectionActivationState::Finalized {
                desktop_size,
                share_id,
                enable_server_pointer,
                pointer_software_rendering,
                static_channel_chunk_size,
                ..
            } => {
                return Ok(Some(ReactivationResult {
                    desktop_size,
                    share_id,
                    enable_server_pointer,
                    pointer_software_rendering,
                    static_channel_chunk_size,
                }));
            }
            ConnectionActivationState::Redirected { .. } => return Ok(None),
            _ => {}
        }
    }
}

async fn connect_finalize_with_diag<S, N>(
    _: Upgraded,
    mut connector: ClientConnector,
    framed: &mut Framed<S>,
    network_client: &mut N,
    server_name: ServerName,
    server_public_key: Vec<u8>,
) -> Result<ConnectionOutcome, (&'static str, ConnectorError)>
where
    S: FramedRead + FramedWrite,
    N: NetworkClient,
{
    use ironrdp_connector::State as _;
    let mut buf = WriteBuf::new();

    if connector.should_perform_credssp() {
        let stage = connector.state.name();
        let selected_protocol = match connector.state {
            ClientConnectorState::Credssp {
                selected_protocol, ..
            } => selected_protocol,
            _ => {
                return Err((
                    stage,
                    ConnectorError::general("invalid connector state for CredSSP sequence"),
                ))
            }
        };
        let (sequence, ts_request) = CredsspSequence::init(
            connector.config.credentials.clone(),
            connector.config.domain.as_deref(),
            selected_protocol,
            server_name,
            server_public_key,
            None,
        )
        .map_err(|e| (stage, e))?;
        perform_credssp(framed, network_client, &mut buf, sequence, ts_request)
            .await
            .map_err(|e| (stage, e))?;
        connector.mark_credssp_as_done();
    }

    loop {
        if connector.should_perform_multitransport() {
            let stage = connector.state.name();
            complete_multitransport(
                &mut connector,
                framed,
                MultitransportResult::Failure(
                    ironrdp_pdu::rdp::multitransport::MultitransportResponsePdu::E_ABORT,
                ),
            )
            .await
            .map_err(|e| (stage, e))?;
            continue;
        }

        let stage = connector.state.name();
        single_sequence_step(framed, &mut connector, &mut buf)
            .await
            .map_err(|e| (stage, e))?;

        if let Some(outcome) = connector.state.take_outcome() {
            return Ok(outcome);
        }
    }
}
// === END: [2026-11-27] Обработчик EGFX (MS-RDPEGFX) и диагностика этапов connect_finalize ===

// === START: [2026-11-30] Аргументы run_rdp_loop, отмена зависшего подключения, TLS strict, RDPDR-защита и пауза скрытых вкладок ===
struct RdpLoopArgs {
    profile: Profile,
    init_w: u16,
    init_h: u16,
    scale_pct: u32,
    cmd_rx: mpsc::UnboundedReceiver<RdpCmd>,
    status: Arc<Mutex<RdpStatus>>,
    frame: Arc<Mutex<RdpFrameBuffer>>,
    is_visible: Arc<AtomicBool>,
    last_clipboard_state: Arc<Mutex<(String, u64)>>,
    repaint_ctx: Option<egui::Context>,
}

fn calc_physical_mm(w: u16, h: u16, scale_pct: u32) -> (u32, u32) {
    let eff_dpi = 96.0 * (scale_pct.max(100) as f64 / 100.0);
    let pw = ((f64::from(w) * 25.4) / eff_dpi).round().clamp(100.0, 2000.0) as u32;
    let ph = ((f64::from(h) * 25.4) / eff_dpi).round().clamp(100.0, 2000.0) as u32;
    (pw, ph)
}

fn set_status_and_repaint(
    status: &Arc<Mutex<RdpStatus>>,
    repaint_ctx: &Option<egui::Context>,
    new_status: RdpStatus,
) {
    *status.lock().unwrap() = new_status;
    if let Some(ctx) = repaint_ctx {
        ctx.request_repaint();
    }
}

async fn wait_for_close(cmd_rx: &mut mpsc::UnboundedReceiver<RdpCmd>) {
    loop {
        match cmd_rx.recv().await {
            Some(RdpCmd::Close) | None => return,
            Some(_) => {}
        }
    }
}

async fn send_resize_pdu<W: FramedWrite>(
    active_stage: &mut ActiveStage,
    framed_write: &mut Framed<W>,
    w: u16,
    h: u16,
    scale_pct: u32,
) {
    if let Some(Ok(frame_bytes)) = active_stage.encode_resize(
        u32::from(w),
        u32::from(h),
        Some(scale_pct),
        Some(calc_physical_mm(w, h, scale_pct)),
    ) {
        let _ = framed_write.write_all(&frame_bytes).await;
    }
}

async fn send_fastpath_ops<W: FramedWrite>(
    input_db: &mut InputDatabase,
    active_stage: &mut ActiveStage,
    image: &mut DecodedImage,
    framed_write: &mut Framed<W>,
    ops: impl IntoIterator<Item = InputOp>,
) {
    let events: Vec<_> = input_db.apply(ops).into_iter().collect();
    if !events.is_empty() {
        if let Ok(outputs) = active_stage.process_fastpath_input(image, &events) {
            for out in outputs {
                if let ActiveStageOutput::ResponseFrame(bytes) = out {
                    let _ = framed_write.write_all(&bytes).await;
                }
            }
        }
    }
}

async fn run_rdp_loop(args: RdpLoopArgs) {
    let RdpLoopArgs {
        profile,
        init_w,
        init_h,
        scale_pct,
        mut cmd_rx,
        status,
        frame,
        is_visible,
        last_clipboard_state,
        repaint_ctx,
    } = args;

    let tcp_stream = tokio::select! {
        res = connect_tcp_ipv4_first(&profile.host, profile.port) => match res {
            Ok(s) => s,
            Err(e) => {
                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error(e));
                return;
            }
        },
        _ = wait_for_close(&mut cmd_rx) => {
            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Closed);
            return;
        }
    };

    let client_addr = match tcp_stream.local_addr() {
        Ok(a) => a,
        Err(e) => {
            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error(format!("local_addr: {e}")));
            return;
        }
    };

    let mut framed = TokioFramed::new(tcp_stream);
    let password = profile.session_password.clone().unwrap_or_default();
    let domain = if profile.rdp_domain.trim().is_empty() {
        None
    } else {
        Some(profile.rdp_domain.trim().to_string())
    };

    let dev_scale = if scale_pct >= 180 {
        180
    } else if scale_pct >= 140 {
        140
    } else {
        100
    };
    let init_phys = calc_physical_mm(init_w, init_h, scale_pct);
    let performance_flags = if profile.rdp_quality == RdpQuality::Low {
        PerformanceFlags::DISABLE_WALLPAPER
            | PerformanceFlags::DISABLE_FULLWINDOWDRAG
            | PerformanceFlags::DISABLE_MENUANIMATIONS
    } else {
        PerformanceFlags::default()
    };

    let config = connector::Config {
        credentials: Credentials::UsernamePassword {
            username: profile.username.clone(),
            password,
        },
        domain,
        enable_tls: true,
        enable_credssp: true,
        enable_standard_rdp_security: false,
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_layout: 0,
        keyboard_functional_keys_count: 12,
        connection_type: ConnectionType::Lan,
        ime_file_name: String::new(),
        dig_product_id: String::new(),
        desktop_size: DesktopSize {
            width: init_w,
            height: init_h,
        },
// === START: [2026-11-27] Передача monitor_layout при подключении ===
        monitor_layout: Some(ironrdp_pdu::gcc::ClientMonitorData {
            monitors: vec![ironrdp_pdu::gcc::Monitor {
                left: 0,
                top: 0,
                right: i32::from(init_w).saturating_sub(1),
                bottom: i32::from(init_h).saturating_sub(1),
                flags: ironrdp_pdu::gcc::MonitorFlags::PRIMARY,
            }],
        }),
// === END: [2026-11-27] Передача monitor_layout при подключении ===
        monitor_extended_layout: None,
        desktop_orientation: None,
        desktop_physical_size: Some(init_phys),
        device_scale_factor: Some(dev_scale),
        relative_mouse_input: false,
        bitmap: None,
        client_build: 0,
        client_name: "RemoteShell".to_owned(),
        client_dir: "C:\\Windows\\System32\\mstscax.dll".to_owned(),
        #[cfg(windows)]
        platform: MajorPlatformType::WINDOWS,
        #[cfg(target_os = "macos")]
        platform: MajorPlatformType::MACINTOSH,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        platform: MajorPlatformType::UNIX,
        enable_server_pointer: false,
        request_data: None,
        autologon: false,
        enable_audio_playback: false,
        enable_audio_capture: false,
        compression_type: Some(CompressionType::Rdp61),
        pointer_software_rendering: true,
        multitransport_flags: None,
        performance_flags,
        desktop_scale_factor: scale_pct,
        hardware_id: None,
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: RailSupportLevel::empty(),
// === START: [2026-11-27] Реклама поддержки MS-RDPEGFX для Fedora / GNOME Remote Desktop ===
        support_dyn_vc_gfx_protocol: true,
// === END: [2026-11-27] Реклама поддержки MS-RDPEGFX для Fedora / GNOME Remote Desktop ===
    };

    let mut connector = ClientConnector::new(config, client_addr);

    // Подключаем каналы: буфер обмена, проброс папок (RDPDR + RDPSND) и динамический ресайз (DVC)
    let (clip_tx, mut clip_rx) = mpsc::unbounded_channel();
    let local_clip_text = Arc::new(Mutex::new(String::new()));
    let local_clip_image = Arc::new(Mutex::new(None));
    if profile.rdp_clipboard {
        let clip_backend = Box::new(ArboardCliprdrBackend::new(
            clip_tx,
            Arc::clone(&local_clip_text),
            Arc::clone(&local_clip_image),
            Arc::clone(&last_clipboard_state),
        ));
        connector.attach_static_channel(CliprdrClient::new(clip_backend));
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        if let Some(first_folder) = profile.rdp_shared_folders.first() {
            let backend = Box::new(ironrdp_rdpdr_native::backend::NixRdpdrBackend::new(
                first_folder.path.clone(),
            ));
            let rdpdr = Rdpdr::new(backend, "RemoteShell".to_string())
                .with_drives(Some(vec![(1, first_folder.name.clone())]));
            connector.attach_static_channel(rdpdr);
        }
        if !profile.rdp_shared_folders.is_empty() || profile.rdp_redirect_devices {
            connector.attach_static_channel(Rdpsnd::new(Box::new(NoopRdpsndBackend)));
        }
    }
    #[cfg(windows)]
    {
        let mut valid_drives = Vec::new();
        for (idx, f) in profile.rdp_shared_folders.iter().enumerate() {
            let dev_id = ironrdp_rdpdr_native::FIRST_NAMED_DRIVE_DEVICE_ID + (idx as u32);
            if let Ok(drv) = ironrdp_rdpdr_native::RedirectedDrive::new(
                dev_id,
                f.name.clone(),
                f.path.as_str(),
                false,
            ) {
                valid_drives.push(drv);
            }
        }
        if !valid_drives.is_empty() {
            if let Ok(factory) = ironrdp_rdpdr_native::WindowsRdpdrBackendFactory::from_drives(valid_drives) {
                let initial = factory.initial_drives();
                let rdpdr = Rdpdr::new(Box::new(factory.build()), "RemoteShell".to_string())
                    .with_drives(Some(initial));
                connector.attach_static_channel(rdpdr);
            }
            connector.attach_static_channel(Rdpsnd::new(Box::new(NoopRdpsndBackend)));
        } else if profile.rdp_redirect_devices {
            let rdpdr = Rdpdr::new(Box::new(NoopRdpdrBackend), "RemoteShell".to_string())
                .with_drives(None);
            connector.attach_static_channel(rdpdr);
            connector.attach_static_channel(Rdpsnd::new(Box::new(NoopRdpsndBackend)));
        }
    }

    #[cfg(target_os = "android")]
    {
        if !profile.rdp_shared_folders.is_empty() || profile.rdp_redirect_devices {
            let rdpdr = Rdpdr::new(Box::new(NoopRdpdrBackend), "RemoteShell".to_string())
                .with_drives(None);
            connector.attach_static_channel(rdpdr);
            connector.attach_static_channel(Rdpsnd::new(Box::new(NoopRdpsndBackend)));
        }
    }

    #[cfg(not(target_os = "android"))]
    let (usb_tx, mut usb_rx) = mpsc::unbounded_channel::<UrbdrcEvent>();
// === START: [2026-11-27] Подключение канала GraphicsPipelineClient (MS-RDPEGFX + OpenH264) и сигнала готовности DisplayControl ===
    let (disp_ready_tx, mut disp_ready_rx) = mpsc::unbounded_channel::<()>();
    #[cfg(not(target_os = "android"))]
    let h264_decoder: Option<Box<dyn H264Decoder>> = if profile.rdp_sharp_text {
        None
    } else {
        OpenH264Decoder::new()
            .ok()
            .map(|d| Box::new(d) as Box<dyn H264Decoder>)
    };
    #[cfg(target_os = "android")]
    let h264_decoder: Option<Box<dyn H264Decoder>> = None;
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut dvc = DrdynvcClient::new()
        .with_dynamic_channel(DisplayControlClient::new(move |_| {
            let _ = disp_ready_tx.send(());
            Ok(Vec::new())
        }))
        .with_dynamic_channel(
            GraphicsPipelineClient::new(
                Box::new(CustomGfxHandler {
                    sharp_text_no_avc420: profile.rdp_sharp_text,
                }),
                h264_decoder,
            )
                .with_persistent_cache(Box::new(DiskPersistentCache::open(&profile.host, profile.port))),
        );
// === END: [2026-11-27] Подключение канала GraphicsPipelineClient (MS-RDPEGFX + OpenH264) и сигнала готовности DisplayControl ===
    #[cfg(not(target_os = "android"))]
    if profile.rdp_redirect_devices {
        let sink = Arc::new(move |ev: UrbdrcEvent| {
            let _ = usb_tx.send(ev);
        });
        dvc = dvc.with_listener(urbdrc_listener(UsbRedirectionConfig::default(), sink));
    }
    connector.attach_static_channel(dvc);

    let should_upgrade = tokio::select! {
        res = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            connect_begin(&mut framed, &mut connector),
        ) => match res {
            Ok(Ok(u)) => u,
            Ok(Err(e)) => {
                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error(format!("Ошибка рукопожатия RDP: {e}")));
                return;
            }
            Err(_) => {
                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error("Таймаут рукопожатия RDP (15с)".to_string()));
                return;
            }
        },
        _ = wait_for_close(&mut cmd_rx) => {
            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Closed);
            return;
        }
    };

    let clean_host = crate::session::clean_host_for_socket(&profile.host);
    let initial_stream = framed.into_inner_no_leftover();
    let cert_policy = if profile.rdp_ignore_cert {
        ironrdp_tls::CertificateValidation::DangerouslyAcceptInvalidCertificate
    } else {
        ironrdp_tls::CertificateValidation::Strict
    };
    let (upgraded_stream, tls_cert) = tokio::select! {
        res = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            ironrdp_tls::upgrade_with_certificate_validation(initial_stream, clean_host, cert_policy),
        ) => match res {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error(format!("Ошибка TLS: {e}")));
                return;
            }
            Err(_) => {
                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error("Таймаут TLS-рукопожатия RDP (15с)".to_string()));
                return;
            }
        },
        _ = wait_for_close(&mut cmd_rx) => {
            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Closed);
            return;
        }
    };

    let server_public_key = match ironrdp_tls::extract_tls_server_public_key(&tls_cert) {
        Some(pk) => pk.to_vec(),
        None => {
            set_status_and_repaint(
                &status,
                &repaint_ctx,
                RdpStatus::Error("Не удалось извлечь публичный ключ сертификата".to_string()),
            );
            return;
        }
    };

    let upgraded = mark_as_upgraded(should_upgrade, &mut connector);
    let mut upgraded_framed = TokioFramed::new(upgraded_stream);
    let mut network_client = NoopNetworkClient;

// === START: [2026-11-27] Финализация RDP-подключения с диагностикой этапа ===
    let outcome = tokio::select! {
        res = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            connect_finalize_with_diag(
                upgraded,
                connector,
                &mut upgraded_framed,
                &mut network_client,
                ServerName::new(clean_host),
                server_public_key,
            ),
        ) => match res {
            Ok(Ok(r)) => r,
            Ok(Err((stage, e))) => {
                let mut detail = format!("{e}");
                if let Some(src) = std::error::Error::source(&e) {
                    detail.push_str(&format!(" ({src})"));
                }
                set_status_and_repaint(
                    &status,
                    &repaint_ctx,
                    RdpStatus::Error(format!("Ошибка авторизации RDP [{stage}]: {detail}")),
                );
                return;
            }
            Err(_) => {
                set_status_and_repaint(
                    &status,
                    &repaint_ctx,
                    RdpStatus::Error("Таймаут авторизации RDP (15с)".to_string()),
                );
                return;
            }
        },
        _ = wait_for_close(&mut cmd_rx) => {
            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Closed);
            return;
        }
    };

    let connection_result = match outcome.into_connected() {
        Ok(res) => res,
        Err(e) => {
            let mut detail = format!("{e}");
            if let Some(src) = std::error::Error::source(&e) {
                detail.push_str(&format!(" ({src})"));
            }
            set_status_and_repaint(
                &status,
                &repaint_ctx,
                RdpStatus::Error(format!("Ошибка авторизации RDP: {detail}")),
            );
            return;
        }
    };
// === END: [2026-11-27] Финализация RDP-подключения с диагностикой этапа ===

    set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Connected);

    let activation_factory = connection_result.activation_factory;
    let io_channel_id = connection_result.io_channel_id;
    let user_channel_id = connection_result.user_channel_id;

    let mut image = DecodedImage::new(
        PixelFormat::RgbA32,
        connection_result.desktop_size.width,
        connection_result.desktop_size.height,
    );

    let mut active_stage: ActiveStage = ActiveStageBuilder {
        static_channels: connection_result.static_channels,
        user_channel_id,
        io_channel_id,
        message_channel_id: connection_result.message_channel_id,
        share_id: connection_result.share_id,
        compression_type: connection_result.compression_type,
        enable_server_pointer: connection_result.enable_server_pointer,
        pointer_software_rendering: connection_result.pointer_software_rendering,
    }
    .build();

    let (mut framed_read, mut framed_write) = split_tokio_framed(upgraded_framed);
    let mut input_db = InputDatabase::new();
// === START: [2026-12-15] Начальная синхронизация NumLock/CapsLock при входе в RDP ===
    let init_caps = local_caps_lock_state().unwrap_or(false);
    let sync_ev = ironrdp_input::synchronize_event(false, true, init_caps, false);
    if let Ok(outputs) = active_stage.process_fastpath_input(&mut image, &[sync_ev]) {
        for out in outputs {
            if let ActiveStageOutput::ResponseFrame(bytes) = out {
                let _ = framed_write.write_all(&bytes).await;
            }
        }
    }
// === END: [2026-12-15] Начальная синхронизация NumLock/CapsLock при входе в RDP ===
    let mut desired_size = adjust_rdp_dimensions(init_w, init_h);
    let mut cur_scale_pct = scale_pct;
    let mut display_control_ready = false;
    let mut post_frame_deadline: Option<tokio::time::Instant> = None;
    let mut post_frame_resize_scheduled = false;
    let mut sent_first_frame = false;
// === START: [2026-11-30] Таймер отложенного Ctrl+V после синхронизации буфера обмена ===
    let mut pending_paste_deadline: Option<(tokio::time::Instant, bool)> = None;
// === END: [2026-11-30] Таймер отложенного Ctrl+V после синхронизации буфера обмена ===

    loop {
        tokio::select! {
            _ = async {
                match pending_paste_deadline {
                    Some((dl, _)) => tokio::time::sleep_until(dl).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                if let Some((_, with_shift)) = pending_paste_deadline.take() {
                    let mut ops = Vec::with_capacity(6);
                    ops.push(InputOp::KeyPressed(Scancode::from_u16(0x1D)));
                    if with_shift {
                        ops.push(InputOp::KeyPressed(Scancode::from_u16(0x2A)));
                    }
                    ops.push(InputOp::KeyPressed(Scancode::from_u16(0x2F)));
                    ops.push(InputOp::KeyReleased(Scancode::from_u16(0x2F)));
                    if with_shift {
                        ops.push(InputOp::KeyReleased(Scancode::from_u16(0x2A)));
                    }
                    ops.push(InputOp::KeyReleased(Scancode::from_u16(0x1D)));
                    send_fastpath_ops(&mut input_db, &mut active_stage, &mut image, &mut framed_write, ops).await;
                }
            }
            _ = async {
                match post_frame_deadline {
                    Some(dl) => tokio::time::sleep_until(dl).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                post_frame_deadline = None;
                if profile.rdp_auto_resize && display_control_ready {
                    let (w, h) = desired_size;
                    send_resize_pdu(&mut active_stage, &mut framed_write, w, h, cur_scale_pct).await;
                }
            }
            Some(()) = disp_ready_rx.recv() => {
                display_control_ready = true;
                if profile.rdp_auto_resize {
                    send_resize_pdu(
                        &mut active_stage,
                        &mut framed_write,
                        desired_size.0,
                        desired_size.1,
                        cur_scale_pct,
                    )
                    .await;
                }
            }
            pdu_res = framed_read.read_pdu() => {
                match pdu_res {
                    Ok((action, payload)) => {
                        match active_stage.process(&mut image, action, &payload, None) {
                            Ok(outputs) => {
                                let mut need_repaint = false;
                                let mut dirty_bounds: Option<[u16; 4]> = None;
                                let mut need_reactivate = false;
                                for out in outputs {
                                    match out {
                                        ActiveStageOutput::ResponseFrame(bytes) => {
                                            if framed_write.write_all(&bytes).await.is_err() {
                                                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error("Соединение разорвано при отправке".to_string()));
                                                return;
                                            }
                                        }
                                        ActiveStageOutput::GraphicsUpdate(r) => {
                                            need_repaint = true;
                                            dirty_bounds = Some(match dirty_bounds {
                                                Some([l, t, ri, b]) => [
                                                    l.min(r.left),
                                                    t.min(r.top),
                                                    ri.max(r.right),
                                                    b.max(r.bottom),
                                                ],
                                                None => [r.left, r.top, r.right, r.bottom],
                                            });
                                        }
                                        ActiveStageOutput::DeactivateAll => {
                                            need_reactivate = true;
                                        }
                                        ActiveStageOutput::Terminate(_) => {
                                            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Closed);
                                            return;
                                        }
                                        _ => {}
                                    }
                                }
                                if need_repaint {
                                    let iw = image.width();
                                    let ih = image.height();
                                    if !post_frame_resize_scheduled && (iw, ih) != desired_size {
                                        post_frame_resize_scheduled = true;
                                        post_frame_deadline = Some(tokio::time::Instant::now() + Duration::from_millis(800));
                                    }
                                    if is_visible.load(Ordering::Relaxed) {
                                        let data = image.data();
                                        if iw > 0 && ih > 0 && data.len() == usize::from(iw) * usize::from(ih) * 4 {
                                            let use_patch = if sent_first_frame {
                                                dirty_bounds.and_then(|[l, t, r, b]| {
                                                    let l = l.min(iw - 1);
                                                    let r = r.min(iw - 1);
                                                    let t = t.min(ih - 1);
                                                    let b = b.min(ih - 1);
                                                    if l <= r && t <= b {
                                                        let area = usize::from(r - l + 1) * usize::from(b - t + 1);
                                                        let total = usize::from(iw) * usize::from(ih);
                                                        if area * 100 <= total * 65 {
                                                            Some((l, t, r, b))
                                                        } else {
                                                            None
                                                        }
                                                    } else {
                                                        None
                                                    }
                                                })
                                            } else {
                                                None
                                            };

                                            let mut fallback_full = false;
                                            if let Some((l, t, r, b)) = use_patch {
                                                let pw = usize::from(r - l + 1);
                                                let ph = usize::from(b - t + 1);
                                                let stride = usize::from(iw) * 4;
                                                let row_off = usize::from(l) * 4;
                                                let row_bytes = pw * 4;
                                                let mut patch = Vec::with_capacity(pw * ph * 4);
                                                for y in usize::from(t)..=usize::from(b) {
                                                    let start = y * stride + row_off;
                                                    patch.extend_from_slice(&data[start..start + row_bytes]);
                                                }
                                                let patch_img = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &patch);
                                                let mut fb = frame.lock().unwrap();
                                                if fb.width == iw && fb.height == ih && fb.full_frame.is_none() && fb.patches.len() < 16 {
                                                    fb.patches.push(([usize::from(l), usize::from(t)], patch_img));
                                                } else {
                                                    fallback_full = true;
                                                }
                                            } else {
                                                fallback_full = true;
                                            }

                                            if fallback_full {
                                                let full_img = egui::ColorImage::from_rgba_unmultiplied(
                                                    [usize::from(iw), usize::from(ih)],
                                                    data,
                                                );
                                                let mut fb = frame.lock().unwrap();
                                                fb.width = iw;
                                                fb.height = ih;
                                                fb.patches.clear();
                                                fb.full_frame = Some((iw, ih, full_img));
                                                sent_first_frame = true;
                                            }

                                            if let Some(ctx) = &repaint_ctx {
                                                ctx.request_repaint();
                                            }
                                        }
                                    } else {
                                        sent_first_frame = false;
                                    }
                                }
                                if need_reactivate {
                                    match run_reactivation(&activation_factory, &mut framed_read, &mut framed_write).await {
                                        Ok(Some(re))
                                            if active_stage.reactivate(
                                                io_channel_id,
                                                user_channel_id,
                                                re.share_id,
                                                re.enable_server_pointer,
                                                re.pointer_software_rendering,
                                                re.static_channel_chunk_size,
                                            ) =>
                                        {
                                            if image.width() != re.desktop_size.width || image.height() != re.desktop_size.height {
                                                image = DecodedImage::new(
                                                    PixelFormat::RgbA32,
                                                    re.desktop_size.width,
                                                    re.desktop_size.height,
                                                );
                                                sent_first_frame = false;
                                            }
                                        }
                                        _ => {
                                            set_status_and_repaint(&status, &repaint_ctx, RdpStatus::NeedReconnect);
                                            return;
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error(format!("Ошибка обработки RDP PDU: {e}")));
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        set_status_and_repaint(&status, &repaint_ctx, RdpStatus::Error(format!("Разрыв соединения: {e}")));
                        return;
                    }
                }
            }
            Some(cmd) = cmd_rx.recv() => {
                match cmd {
                    RdpCmd::Ops(ops) => {
                        send_fastpath_ops(&mut input_db, &mut active_stage, &mut image, &mut framed_write, ops).await;
                    }
// === START: [2026-12-15] Обработка команды SyncLocks в run_rdp_loop ===
                    RdpCmd::SyncLocks {
                        caps_lock,
                        num_lock,
                    } => {
                        let sync_ev = ironrdp_input::synchronize_event(false, num_lock, caps_lock, false);
                        if let Ok(outputs) = active_stage.process_fastpath_input(&mut image, &[sync_ev]) {
                            for out in outputs {
                                if let ActiveStageOutput::ResponseFrame(bytes) = out {
                                    let _ = framed_write.write_all(&bytes).await;
                                }
                            }
                        }
                    }
// === END: [2026-12-15] Обработка команды SyncLocks в run_rdp_loop ===
                    RdpCmd::CtrlAltDel => {
                        send_fastpath_ops(
                            &mut input_db,
                            &mut active_stage,
                            &mut image,
                            &mut framed_write,
                            [
                                InputOp::KeyPressed(Scancode::from_u16(0x1D)),  // Left Ctrl
                                InputOp::KeyPressed(Scancode::from_u16(0x38)),  // Left Alt
                                InputOp::KeyPressed(Scancode::from_u16(0xE053)), // Delete
                                InputOp::KeyReleased(Scancode::from_u16(0xE053)),
                                InputOp::KeyReleased(Scancode::from_u16(0x38)),
                                InputOp::KeyReleased(Scancode::from_u16(0x1D)),
                            ],
                        )
                        .await;
                    }
                    RdpCmd::CtrlShiftEsc => {
                        send_fastpath_ops(
                            &mut input_db,
                            &mut active_stage,
                            &mut image,
                            &mut framed_write,
                            [
                                InputOp::KeyPressed(Scancode::from_u16(0x1D)), // Left Ctrl
                                InputOp::KeyPressed(Scancode::from_u16(0x2A)), // Left Shift
                                InputOp::KeyPressed(Scancode::from_u16(0x01)), // Esc
                                InputOp::KeyReleased(Scancode::from_u16(0x01)),
                                InputOp::KeyReleased(Scancode::from_u16(0x2A)),
                                InputOp::KeyReleased(Scancode::from_u16(0x1D)),
                            ],
                        )
                        .await;
                    }
                    RdpCmd::Resize { width, height, scale_pct } => {
                        let (w, h) = adjust_rdp_dimensions(width, height);
                        desired_size = (w, h);
                        cur_scale_pct = snap_windows_scale_pct(scale_pct as f32);
                        if display_control_ready {
                            send_resize_pdu(&mut active_stage, &mut framed_write, w, h, cur_scale_pct).await;
                        }
                    }
                    RdpCmd::RequestFullFrame => {
                        let iw = image.width();
                        let ih = image.height();
                        let data = image.data();
                        if iw > 0 && ih > 0 && data.len() == usize::from(iw) * usize::from(ih) * 4 {
                            let full_img = egui::ColorImage::from_rgba_unmultiplied(
                                [usize::from(iw), usize::from(ih)],
                                data,
                            );
                            let mut fb = frame.lock().unwrap();
                            fb.width = iw;
                            fb.height = ih;
                            fb.patches.clear();
                            fb.full_frame = Some((iw, ih, full_img));
                            sent_first_frame = true;
                            if let Some(ctx) = &repaint_ctx {
                                ctx.request_repaint();
                            }
                        }
                    }
                    RdpCmd::LocalClipboardText(txt) => {
                        *local_clip_text.lock().unwrap() = txt;
                        let msgs = active_stage
                            .get_svc_processor_mut::<CliprdrClient>()
                            .and_then(|cliprdr| {
                                cliprdr
                                    .initiate_copy(&[ClipboardFormat::new(ClipboardFormatId::CF_UNICODETEXT)])
                                    .ok()
                            });
                        if let Some(msgs) = msgs {
                            if let Ok(frame_bytes) = active_stage.process_svc_processor_messages(msgs) {
                                let _ = framed_write.write_all(&frame_bytes).await;
                            }
                        }
                    }
                    RdpCmd::LocalClipboardImage(dib) => {
                        *local_clip_image.lock().unwrap() = Some(dib);
                        let msgs = active_stage
                            .get_svc_processor_mut::<CliprdrClient>()
                            .and_then(|cliprdr| {
                                cliprdr
                                    .initiate_copy(&[ClipboardFormat::new(ClipboardFormatId::CF_DIB)])
                                    .ok()
                            });
                        if let Some(msgs) = msgs {
                            if let Ok(frame_bytes) = active_stage.process_svc_processor_messages(msgs) {
                                let _ = framed_write.write_all(&frame_bytes).await;
                            }
                        }
                    }
                    RdpCmd::DelayedCtrlV { with_shift, delay_ms } => {
                        pending_paste_deadline = Some((
                            tokio::time::Instant::now() + Duration::from_millis(delay_ms),
                            with_shift,
                        ));
                    }
// === START: [2026-12-01] Однократная проверка живого TCP-канала RDP после пробуждения ===
                    RdpCmd::ProbeAlive => {
                        let mut frame_buf = WriteBuf::new();
                        let pdu = ShareDataPdu::RefreshRectangle(RefreshRectanglePdu {
                            areas_to_refresh: vec![InclusiveRectangle {
                                left: 0,
                                top: 0,
                                right: 0,
                                bottom: 0,
                            }],
                        });
                        if active_stage.encode_static(&mut frame_buf, pdu).is_ok() {
                            if let Err(e) = framed_write.write_all(frame_buf.filled()).await {
                                set_status_and_repaint(
                                    &status,
                                    &repaint_ctx,
                                    RdpStatus::Error(format!("Разрыв соединения после пробуждения: {e}")),
                                );
                                return;
                            }
                        }
                    }
// === END: [2026-12-01] Однократная проверка живого TCP-канала RDP после пробуждения ===
                    RdpCmd::Close => {
                        *status.lock().unwrap() = RdpStatus::Closed;
                        return;
                    }
                }
            }
            Some(clip_msg) = clip_rx.recv() => {
                let msgs = active_stage
                    .get_svc_processor_mut::<CliprdrClient>()
                    .and_then(|cliprdr| match clip_msg {
                        ClipboardMessage::SendInitiateCopy(fmts) => cliprdr.initiate_copy(&fmts).ok(),
                        ClipboardMessage::SendFormatData(resp) => cliprdr.submit_format_data(resp).ok(),
                        ClipboardMessage::SendInitiatePaste(fmt) => cliprdr.initiate_paste(fmt).ok(),
                        _ => None,
                    });
                if let Some(msgs) = msgs {
                    if let Ok(frame_bytes) = active_stage.process_svc_processor_messages(msgs) {
                        let _ = framed_write.write_all(&frame_bytes).await;
                    }
                }
            }
            Some(usb_ev) = async {
                #[cfg(not(target_os = "android"))]
                {
                    usb_rx.recv().await
                }
                #[cfg(target_os = "android")]
                {
                    std::future::pending::<Option<()>>().await
                }
            } => {
                #[cfg(not(target_os = "android"))]
                if let Some(kind) = usb_ev.into_current() {
                    match kind {
                        UrbdrcEventKind::Completion { channel_id, request_id, completion } => {
                            let dvc_msg = active_stage
                                .get_svc_processor_mut::<DrdynvcClient>()
                                .and_then(|dvc| dvc.get_dvc_by_channel_id_mut::<UrbdrcDeviceClient>(channel_id))
                                .and_then(|mut chan| {
                                    let dev = chan.processor_mut();
                                    match completion {
                                        CompletionData::IoControl(r) => dev.io_ctl_completion(request_id, r).ok(),
                                        CompletionData::InternalIoControl(r) => dev.internal_io_ctl_completion(request_id, r).ok(),
                                        CompletionData::TransferIn(r) => dev.transfer_in_completion(request_id, r).ok(),
                                        CompletionData::TransferOut(r) => dev.transfer_out_completion(request_id, r).ok(),
                                    }
                                });
                            if let Some(msg) = dvc_msg {
                                if let Ok(svc_msgs) = encode_dvc_messages(channel_id, vec![msg], ChannelFlags::empty()) {
                                    if let Ok(bytes) = active_stage.encode_dvc_messages(svc_msgs) {
                                        let _ = framed_write.write_all(&bytes).await;
                                    }
                                }
                            }
                        }
                        UrbdrcEventKind::AddVirtualChannel { control_channel_id, announcement } => {
                            let encoded = active_stage
                                .get_svc_processor::<DrdynvcClient>()
                                .and_then(|dvc| dvc.get_dvc_by_channel_id::<UrbdrcControlClient>(control_channel_id))
                                .and_then(|chan| chan.processor().add_virtual_channel().ok())
                                .and_then(|msg| encode_dvc_messages(control_channel_id, vec![msg], ChannelFlags::empty()).ok());
                            if let Some(svc_msgs) = encoded {
                                if let Ok(bytes) = active_stage.encode_dvc_messages(svc_msgs) {
                                    if framed_write.write_all(&bytes).await.is_ok() {
                                        announcement.sent();
                                    }
                                }
                            }
                        }
                        UrbdrcEventKind::CloseChannel { channel_id } => {
                            if let Some(dvc) = active_stage.get_svc_processor_mut::<DrdynvcClient>() {
                                if let Some(svc_msgs) = dvc.close_channel(channel_id) {
                                    if let Ok(bytes) = active_stage.encode_dvc_messages(vec![svc_msgs]) {
                                        let _ = framed_write.write_all(&bytes).await;
                                    }
                                }
                            }
                        }
                    }
                }
                #[cfg(target_os = "android")]
                let _ = usb_ev;
            }
        }
    }
}

/// Запуск RDP во внешнем клиенте (Windows App на macOS, mstsc на Windows, xfreerdp/remmina на Linux)
pub fn launch_external_rdp(profile: &Profile) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let _ = profile;
        Err("Внешний RDP-клиент не поддерживается на Android".to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
    let rdp_path = write_temp_rdp_file(profile)?;
    let path_str = rdp_path.to_string_lossy().to_string();

    #[cfg(target_os = "macos")]
    {
        if Command::new("open")
            .args(["-a", "Windows App", &path_str])
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        Command::new("open")
            .arg(&path_str)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Не удалось открыть .rdp файл: {e}"))
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("mstsc")
            .arg(&path_str)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Не удалось запустить mstsc.exe: {e}"))
    }

    #[cfg(target_os = "linux")]
    {
        for bin in ["xfreerdp3", "xfreerdp"] {
            if Command::new("which")
                .arg(bin)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
            {
                let mut args = vec![
                    format!("/v:{}:{}", profile.host, profile.port),
                    format!("/u:{}", profile.username),
                    "/dynamic-resolution".to_string(),
                ];
                if !profile.rdp_domain.trim().is_empty() {
                    args.push(format!("/d:{}", profile.rdp_domain.trim()));
                }
                let mut password_for_stdin: Option<String> = None;
                if let Some(pw) = &profile.session_password {
                    if !pw.is_empty() {
                        args.push("/from-stdin".to_string());
                        password_for_stdin = Some(pw.clone());
                    }
                }
                if profile.rdp_clipboard {
                    args.push("+clipboard".to_string());
                }
                if profile.rdp_ignore_cert {
                    args.push("/cert:ignore".to_string());
                }
                for folder in &profile.rdp_shared_folders {
                    args.push(format!("/drive:{},{}", folder.name, folder.path));
                }
                let mut cmd = Command::new(bin);
                cmd.args(&args);
                if password_for_stdin.is_some() {
                    cmd.stdin(std::process::Stdio::piped());
                }
                let mut child = cmd
                    .spawn()
                    .map_err(|e| format!("Ошибка запуска {bin}: {e}"))?;
                if let (Some(pw), Some(mut stdin)) = (password_for_stdin, child.stdin.take()) {
                    use std::io::Write;
                    let _ = writeln!(stdin, "{pw}");
                }
                return Ok(());
            }
        }
        if Command::new("which")
            .arg("remmina")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Command::new("remmina")
                .args(["-c", &path_str])
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Ошибка запуска remmina: {e}"));
        }
        Err("Не найден внешний RDP-клиент (установите xfreerdp или remmina)".to_string())
    }
    }
}

#[cfg(not(target_os = "android"))]
fn write_temp_rdp_file(profile: &Profile) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir();
    let safe_id: String = profile
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let path = dir.join(format!("remote_shell_{safe_id}.rdp"));

    let full_user = if profile.rdp_domain.trim().is_empty() {
        profile.username.clone()
    } else {
        format!("{}\\{}", profile.rdp_domain.trim(), profile.username)
    };

    let mut content = format!(
        "full address:s:{}:{}\n\
         username:s:{}\n\
         prompt for credentials:i:1\n\
         redirectclipboard:i:{}\n\
         audiomode:i:0\n\
         smart sizing:i:1\n\
         dynamic resolution:i:1\n",
        profile.host,
        profile.port,
        full_user,
        if profile.rdp_clipboard { 1 } else { 0 }
    );

    if profile.rdp_ignore_cert {
        content.push_str("authentication level:i:0\n");
    }
    if !profile.rdp_shared_folders.is_empty() || profile.rdp_redirect_devices {
        content.push_str("drivestoredirect:s:*\n");
    }

    std::fs::write(&path, content).map_err(|e| format!("Ошибка записи .rdp файла: {e}"))?;
// === START: [2026-11-30] Ограничение прав временного .rdp файла (0600) ===
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
// === END: [2026-11-30] Ограничение прав временного .rdp файла (0600) ===
    Ok(path)
}
// === END: [2026-11-30] Аргументы run_rdp_loop, отмена зависшего подключения, TLS strict, RDPDR-защита и пауза скрытых вкладок ===

// === START: [2026-11-30] Unit-тесты геометрии/DPI RDP и конвертации буфера обмена DIB ===
#[cfg(test)]
mod tests {
    use super::*;

    fn assert_aspect_preserved(lw: f32, lh: f32, g: RdpTargetGeometry) {
        let src_aspect = lw / lh;
        let dst_aspect = f32::from(g.width) / f32::from(g.height);
        let rel_diff = (src_aspect - dst_aspect).abs() / src_aspect;
        assert!(
            rel_diff < 0.01,
            "aspect mismatch for {lw}x{lh} -> {}x{} ({src_aspect:.4} vs {dst_aspect:.4})",
            g.width,
            g.height
        );
        assert_eq!(g.width % 2, 0, "width must be even");
    }

    #[test]
    fn rdp_geometry_adapts_to_macbook_ultrawide_4k_and_portrait() {
        // MacBook Retina 1512x900 @ 2.0 (Balanced)
        let mb = compute_rdp_target_geometry(1512.0, 900.0, 2.0, RdpQuality::Balanced);
        assert_eq!((mb.width, mb.height, mb.scale_pct), (3024, 1800, 200));
        assert_aspect_preserved(1512.0, 900.0, mb);

        // 34" Scaled HiDPI 3155x1190 @ 2.0 (Balanced) -> 4096x1545 @ 125%
        let uw_bal = compute_rdp_target_geometry(3155.0, 1190.0, 2.0, RdpQuality::Balanced);
        assert_eq!(uw_bal.width, 4096);
        assert_eq!(uw_bal.scale_pct, 125);
        assert_aspect_preserved(3155.0, 1190.0, uw_bal);

        // 34" Scaled HiDPI (Low) -> 2560x966 @ 100%
        let uw_low = compute_rdp_target_geometry(3155.0, 1190.0, 2.0, RdpQuality::Low);
        assert_eq!(uw_low.width, 2560);
        assert_eq!(uw_low.scale_pct, 100);
        assert_aspect_preserved(3155.0, 1190.0, uw_low);

        // 34" Scaled HiDPI (Ultra) -> 6310x2380 @ 200%
        let uw_ultra = compute_rdp_target_geometry(3155.0, 1190.0, 2.0, RdpQuality::Ultra);
        assert_eq!((uw_ultra.width, uw_ultra.height, uw_ultra.scale_pct), (6310, 2380, 200));
        assert_aspect_preserved(3155.0, 1190.0, uw_ultra);

        // 34" 1x 3430x1300 @ 1.0 (Balanced) -> 3430x1300 @ 100%
        let uw_1x = compute_rdp_target_geometry(3430.0, 1300.0, 1.0, RdpQuality::Balanced);
        assert_eq!((uw_1x.width, uw_1x.height, uw_1x.scale_pct), (3430, 1300, 100));
        assert_aspect_preserved(3430.0, 1300.0, uw_1x);

        // 4K 1920x1080 @ 2.0 (Balanced) -> 3840x2160 @ 200%
        let k4 = compute_rdp_target_geometry(1920.0, 1080.0, 2.0, RdpQuality::Balanced);
        assert_eq!((k4.width, k4.height, k4.scale_pct), (3840, 2160, 200));
        assert_aspect_preserved(1920.0, 1080.0, k4);

        // 49" Ultrawide 5120x1440 @ 1.0 (Balanced) -> 4096x1152 @ 100%
        let uw49 = compute_rdp_target_geometry(5120.0, 1440.0, 1.0, RdpQuality::Balanced);
        assert_eq!((uw49.width, uw49.height, uw49.scale_pct), (4096, 1152, 100));
        assert_aspect_preserved(5120.0, 1440.0, uw49);

        // Портретный 4K 1080x1920 @ 2.0 (Balanced) -> 2160x3840 @ 200%
        let port = compute_rdp_target_geometry(1080.0, 1920.0, 2.0, RdpQuality::Balanced);
        assert_eq!((port.width, port.height, port.scale_pct), (2160, 3840, 200));
        assert_aspect_preserved(1080.0, 1920.0, port);
    }

    #[test]
    fn dib_roundtrip_rgba() {
        let rgba = vec![
            10, 20, 30, 255, // (0,0)
            40, 50, 60, 255, // (1,0)
            70, 80, 90, 255, // (0,1)
            100, 110, 120, 255, // (1,1)
        ];
        let dib = encode_rgba_to_dib(2, 2, &rgba).expect("encode dib");
        let (w, h, decoded) = decode_dib_to_rgba(&dib).expect("decode dib");
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, rgba);
    }
}
// === END: [2026-11-30] Unit-тесты геометрии/DPI RDP и конвертации буфера обмена DIB ===
// === END: [2026-11-27] Модуль RDP-подключений (встроенный IronRDP + внешний клиент macOS/Windows/Linux) ===
