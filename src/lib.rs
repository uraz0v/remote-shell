// === START: [2026-12-08] Общая библиотека Remote Shell (com.remoteshell.app) с модулями autocomplete и sync ===
pub mod app;
pub mod autocomplete;
pub mod ppk;
pub mod profile;
// === START: [2026-12-19] Модуль SSH-пробросов портов ===
pub mod port_forward;
// === END: [2026-12-19] Модуль SSH-пробросов портов ===
pub mod rdp;
pub mod session;
pub mod sync;
pub mod terminal;
#[cfg(target_os = "windows")]
pub mod win_pty;

use app::SshApp;
#[cfg(not(target_os = "android"))]
use eframe::egui::{IconData, Pos2, Vec2};
#[cfg(target_os = "android")]
use eframe::egui::IconData;
#[cfg(not(target_os = "android"))]
use profile::ProfileStore;
use std::sync::Arc;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn urazov_request_notification_auth();
    fn urazov_set_dock_icon_rgba(rgba: *const u8, width: i32, height: i32);
    fn urazov_register_wake_observer();
}

fn sdf_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - hw + r;
    let dy = (py - cy).abs() - hh + r;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}

fn sdf_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (pax, pay) = (px - ax, py - ay);
    let (bax, bay) = (bx - ax, by - ay);
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-9 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sample_icon_pixel(u: f32, v: f32) -> (f32, f32, f32, f32) {
    let d_outer = sdf_rounded_box(u, v, 0.5, 0.5, 0.44, 0.44, 0.19);
    if d_outer > 0.02 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let alpha = 1.0 - smoothstep(-0.008, 0.008, d_outer);

    let mut r = 9.0 + (1.0 - v) * 13.0;
    let mut g = 15.0 + (1.0 - v) * 21.0;
    let mut b = 28.0 + (1.0 - v) * 34.0;

    if v < 0.27 {
        let t_bar = 1.0 - smoothstep(0.255, 0.27, v);
        r = r * (1.0 - t_bar) + 24.0 * t_bar;
        g = g * (1.0 - t_bar) + 34.0 * t_bar;
        b = b * (1.0 - t_bar) + 52.0 * t_bar;
    }

    let d_div = (v - 0.27).abs();
    if d_div < 0.008 {
        let t_div = (1.0 - smoothstep(0.0, 0.008, d_div)) * 0.45;
        r = r * (1.0 - t_div) + 56.0 * t_div;
        g = g * (1.0 - t_div) + 189.0 * t_div;
        b = b * (1.0 - t_div) + 248.0 * t_div;
    }

    let dots = [
        (0.22f32, 0.175f32, 239.0f32, 68.0f32, 68.0f32),
        (0.295, 0.175, 245.0, 158.0, 11.0),
        (0.37, 0.175, 34.0, 197.0, 94.0),
    ];
    for (dx, dy, dr, dg, db) in dots {
        let dd = (u - dx).hypot(v - dy) - 0.023;
        if dd < 0.008 {
            let t_dot = 1.0 - smoothstep(-0.006, 0.006, dd);
            r = r * (1.0 - t_dot) + dr * t_dot;
            g = g * (1.0 - t_dot) + dg * t_dot;
            b = b * (1.0 - t_dot) + db * t_dot;
        }
    }

    if d_outer > -0.026 {
        let t_rim = smoothstep(-0.026, -0.012, d_outer) * 0.65;
        r = r * (1.0 - t_rim) + 56.0 * t_rim;
        g = g * (1.0 - t_rim) + 189.0 * t_rim;
        b = b * (1.0 - t_rim) + 248.0 * t_rim;
    }

    let d_chev = sdf_segment(u, v, 0.22, 0.46, 0.39, 0.59)
        .min(sdf_segment(u, v, 0.39, 0.59, 0.22, 0.72))
        - 0.036;
    if d_chev < 0.01 {
        let t_c = 1.0 - smoothstep(-0.006, 0.006, d_chev);
        r = r * (1.0 - t_c) + 56.0 * t_c;
        g = g * (1.0 - t_c) + 189.0 * t_c;
        b = b * (1.0 - t_c) + 248.0 * t_c;
    }

    let d_cur = sdf_rounded_box(u, v, 0.55, 0.72, 0.095, 0.034, 0.012);
    if d_cur < 0.045 {
        let glow = (-d_cur.max(0.0) * 42.0).exp() * 0.35;
        r = (r + 74.0 * glow).min(255.0);
        g = (g + 222.0 * glow).min(255.0);
        b = (b + 128.0 * glow).min(255.0);
    }
    if d_cur < 0.01 {
        let t_cur = 1.0 - smoothstep(-0.006, 0.006, d_cur);
        r = r * (1.0 - t_cur) + 74.0 * t_cur;
        g = g * (1.0 - t_cur) + 222.0 * t_cur;
        b = b * (1.0 - t_cur) + 128.0 * t_cur;
    }

    let (nx, ny) = (0.76f32, 0.44f32);
    let dist_node = (u - nx).hypot(v - ny);
    let d_node = dist_node - 0.040;
    if d_node < 0.05 {
        let glow_n = (-d_node.max(0.0) * 40.0).exp() * 0.40;
        r = (r + 74.0 * glow_n).min(255.0);
        g = (g + 222.0 * glow_n).min(255.0);
        b = (b + 128.0 * glow_n).min(255.0);
    }
    if d_node < 0.01 {
        let t_n = 1.0 - smoothstep(-0.006, 0.006, d_node);
        r = r * (1.0 - t_n) + 74.0 * t_n;
        g = g * (1.0 - t_n) + 222.0 * t_n;
        b = b * (1.0 - t_n) + 128.0 * t_n;
    }
    if u >= nx - 0.04 && v <= ny + 0.04 {
        for (rad, cr, cg, cb) in [
            (0.105f32, 34.0f32, 211.0f32, 238.0f32),
            (0.175, 56.0, 189.0, 248.0),
        ] {
            let d_arc = (dist_node - rad).abs() - 0.016;
            if d_arc < 0.01 {
                let t_a = 1.0 - smoothstep(-0.006, 0.006, d_arc);
                r = r * (1.0 - t_a) + cr * t_a;
                g = g * (1.0 - t_a) + cg * t_a;
                b = b * (1.0 - t_a) + cb * t_a;
            }
        }
    }

    (r, g, b, alpha)
}

pub fn create_app_icon() -> IconData {
    let size = 128usize;
    let mut rgba = vec![0u8; size * size * 4];
    let ss = 2usize;
    let inv_ss2 = 1.0 / ((ss * ss) as f32);

    for y in 0..size {
        for x in 0..size {
            let (mut sr, mut sg, mut sb, mut sa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (x as f32 + (sx as f32 + 0.5) / ss as f32) / size as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / ss as f32) / size as f32;
                    let (r, g, b, a) = sample_icon_pixel(u, v);
                    sr += r * a;
                    sg += g * a;
                    sb += b * a;
                    sa += a;
                }
            }
            sa *= inv_ss2;
            let idx = (y * size + x) * 4;
            if sa > 1e-4 {
                rgba[idx] = ((sr * inv_ss2) / sa).clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = ((sg * inv_ss2) / sa).clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = ((sb * inv_ss2) / sa).clamp(0.0, 255.0) as u8;
            }
            rgba[idx + 3] = (sa * 255.0).clamp(0.0, 255.0) as u8;
        }
    }

    IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> Result<(), eframe::Error> {
    // === START: [2026-12-18] Включение PerMonitorV2 DPI до создания любых HWND на Windows ===
    #[cfg(target_os = "windows")]
    win_rdp_gfx::enable_per_monitor_dpi_v2();
    // === END: [2026-12-18] Включение PerMonitorV2 DPI до создания любых HWND на Windows ===
    let store = ProfileStore::load();
    let ws = store.window_state.sanitized();
    let icon = create_app_icon();

    #[cfg(target_os = "macos")]
    unsafe {
        urazov_set_dock_icon_rgba(icon.rgba.as_ptr(), icon.width as i32, icon.height as i32);
        urazov_request_notification_auth();
        urazov_register_wake_observer();
    }

// === START: [2026-12-04] Восстановление fullscreen/maximized/размера и отключение встроенного persist_window ===
    // === START: [2026-12-18] Не передавать position/inner_size поверх maximized/fullscreen на Windows ===
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_min_inner_size(Vec2::new(600.0, 400.0))
        .with_icon(Arc::new(icon))
        .with_title("Remote Shell");
    if !(cfg!(target_os = "windows") && (ws.fullscreen || ws.maximized)) {
        viewport = viewport
            .with_position(Pos2::new(ws.x, ws.y))
            .with_inner_size(Vec2::new(ws.width, ws.height));
    }
    // === END: [2026-12-18] Не передавать position/inner_size поверх maximized/fullscreen на Windows ===
    if ws.fullscreen {
        viewport = viewport.with_fullscreen(true);
    } else {
        viewport = viewport.with_maximized(ws.maximized);
    }

    #[cfg(target_os = "macos")]
    let native_options = {
        let mut create_new =
            eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
        create_new.instance_descriptor.backends = eframe::wgpu::Backends::METAL;
        create_new.power_preference = eframe::wgpu::PowerPreference::LowPower;
        create_new.device_descriptor = Arc::new(|_adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("remote-shell-metal"),
            required_features: eframe::wgpu::Features::default(),
            required_limits: eframe::wgpu::Limits {
                max_texture_dimension_2d: 8192,
                ..eframe::wgpu::Limits::default()
            },
            memory_hints: eframe::wgpu::MemoryHints::MemoryUsage,
            experimental_features: eframe::wgpu::ExperimentalFeatures::default(),
            trace: eframe::wgpu::Trace::default(),
        });

        eframe::NativeOptions {
            viewport,
            persist_window: false,
            wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
                surface: eframe::egui_wgpu::SurfaceConfig {
                    present_mode: eframe::wgpu::PresentMode::AutoVsync,
                    desired_maximum_frame_latency: Some(1),
                },
                wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(create_new),
                ..Default::default()
            },
            ..Default::default()
        }
    };

    // === START: [2026-12-15] Гибридный выбор wgpu (DX12) / glow (OpenGL для RDP и WARP) + авто-рестарт glow при реконнекте RDP ===
    #[cfg(target_os = "windows")]
    let use_glow = windows_should_use_glow();
    #[cfg(target_os = "windows")]
    let native_options = {
        if use_glow {
            eframe::NativeOptions {
                viewport,
                persist_window: false,
                renderer: eframe::Renderer::Glow,
                ..Default::default()
            }
        } else {
            let mut create_new =
                eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
            create_new.instance_descriptor.backends =
                eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN;
            create_new.power_preference = eframe::wgpu::PowerPreference::HighPerformance;
            create_new.device_descriptor = Arc::new(|adapter| {
                let max_tex = adapter.limits().max_texture_dimension_2d.min(8192);
                eframe::wgpu::DeviceDescriptor {
                    label: Some("remote-shell-dx12"),
                    required_features: eframe::wgpu::Features::default(),
                    required_limits: eframe::wgpu::Limits {
                        max_texture_dimension_2d: max_tex,
                        ..eframe::wgpu::Limits::default()
                    },
                    memory_hints: eframe::wgpu::MemoryHints::MemoryUsage,
                    experimental_features: eframe::wgpu::ExperimentalFeatures::default(),
                    trace: eframe::wgpu::Trace::default(),
                }
            });

            eframe::NativeOptions {
                viewport,
                persist_window: false,
                renderer: eframe::Renderer::Wgpu,
                wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
                    surface: eframe::egui_wgpu::SurfaceConfig {
                        present_mode: eframe::wgpu::PresentMode::AutoVsync,
                        desired_maximum_frame_latency: Some(1),
                    },
                    wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(create_new),
                    on_surface_status: Arc::new(|status| match status {
                        eframe::wgpu::CurrentSurfaceTexture::Outdated => {
                            eframe::egui_wgpu::SurfaceErrorAction::Reconfigure
                        }
                        eframe::wgpu::CurrentSurfaceTexture::Lost
                        | eframe::wgpu::CurrentSurfaceTexture::Validation => {
                            eframe::egui_wgpu::SurfaceErrorAction::RecreateSurface
                        }
                        _ => eframe::egui_wgpu::SurfaceErrorAction::SkipFrame,
                    }),
                },
                ..Default::default()
            }
        }
    };
    // === END: [2026-12-15] Гибридный выбор wgpu (DX12) / glow (OpenGL для RDP и WARP) + авто-рестарт glow при реконнекте RDP ===

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let native_options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
// === END: [2026-12-04] Восстановление fullscreen/maximized/размера и отключение встроенного persist_window ===

    eframe::run_native(
        "Remote Shell",
        native_options,
        Box::new(move |cc| {
            // === START: [2026-12-18] Запуск WTS watcher после создания главного окна и DPI-контекста winit ===
            #[cfg(target_os = "windows")]
            if use_glow {
                start_windows_rdp_session_watcher();
            }
            // === END: [2026-12-18] Запуск WTS watcher после создания главного окна и DPI-контекста winit ===
            Ok(Box::new(SshApp::new(cc)))
        }),
    )
}

// === START: [2026-12-01] JNI-мост с MainActivity (статус-бар, SAF пикер ключей, буфер обмена, Esc) ===
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::RwLock<Option<winit::platform::android::activity::AndroidApp>> =
    std::sync::RwLock::new(None);

#[cfg(target_os = "android")]
static ANDROID_PENDING_KEY_PATH: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(target_os = "android")]
static ANDROID_ESCAPE_QUEUED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
static ANDROID_ESCAPE_FRAME: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

// === START: [2026-12-01] Очередь SFTP-загрузок и событий IME экранной клавиатуры Android ===
#[cfg(target_os = "android")]
static ANDROID_PENDING_SFTP_UPLOADS: std::sync::Mutex<Vec<std::path::PathBuf>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "android")]
#[derive(Debug, Clone)]
pub enum AndroidImeEvent {
    CommitText(String),
    Backspace(usize),
}

#[cfg(target_os = "android")]
static ANDROID_IME_EVENTS: std::sync::Mutex<Vec<AndroidImeEvent>> =
    std::sync::Mutex::new(Vec::new());
// === END: [2026-12-01] Очередь SFTP-загрузок и событий IME экранной клавиатуры Android ===

// === START: [2026-12-04] Очередь спецклавиш Android (Home/End/PageUp/PageDown и др. из JNI) ===
#[cfg(target_os = "android")]
#[derive(Debug, Clone, Copy)]
pub struct AndroidSpecialKeyEvent {
    pub key_code: i32,
    pub shift: bool,
}

#[cfg(target_os = "android")]
static ANDROID_SPECIAL_KEYS: std::sync::Mutex<Vec<AndroidSpecialKeyEvent>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnSpecialKey<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    key_code: jni::sys::jint,
    shift: jni::sys::jboolean,
) {
    if let Ok(mut guard) = ANDROID_SPECIAL_KEYS.lock() {
        guard.push(AndroidSpecialKeyEvent { key_code, shift });
    }
    wake_android_ui();
}

#[cfg(target_os = "android")]
pub fn take_android_special_keys() -> Vec<AndroidSpecialKeyEvent> {
    ANDROID_SPECIAL_KEYS
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}
// === END: [2026-12-04] Очередь спецклавиш Android (Home/End/PageUp/PageDown и др. из JNI) ===

// === START: [2026-12-04] Синхронизация системной раскладки Android (EN/RU) через JNI ===
#[cfg(target_os = "android")]
static ANDROID_PENDING_LAYOUT: std::sync::atomic::AtomicI8 =
    std::sync::atomic::AtomicI8::new(-1);

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnLayoutChanged<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    is_ru: jni::sys::jboolean,
) {
    ANDROID_PENDING_LAYOUT.store(if is_ru { 1 } else { 0 }, std::sync::atomic::Ordering::Release);
    wake_android_ui();
}

#[cfg(target_os = "android")]
pub fn take_android_layout_change() -> Option<bool> {
    match ANDROID_PENDING_LAYOUT.swap(-1, std::sync::atomic::Ordering::AcqRel) {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}
// === END: [2026-12-04] Синхронизация системной раскладки Android (EN/RU) через JNI ===

// === START: [2026-12-18] Пробуждение egui UI на Android через request_repaint ===
#[cfg(target_os = "android")]
static ANDROID_EGUI_CTX: std::sync::RwLock<Option<egui::Context>> = std::sync::RwLock::new(None);

#[cfg(target_os = "android")]
pub fn set_android_egui_ctx(ctx: &egui::Context) {
    if let Ok(mut guard) = ANDROID_EGUI_CTX.write() {
        *guard = Some(ctx.clone());
    }
}

#[cfg(target_os = "android")]
fn wake_android_ui() {
    if let Ok(guard) = ANDROID_EGUI_CTX.read() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint();
        }
    }
    let app_opt = ANDROID_APP.read().ok().and_then(|g| g.clone());
    if let Some(app) = app_opt {
        app.create_waker().wake();
    }
}
// === END: [2026-12-18] Пробуждение egui UI на Android через request_repaint ===

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnKeyFilePicked<'caller>(
    mut unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    path: jni::objects::JString<'caller>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let s = path.try_to_string(env)?;
        if !s.is_empty() {
            if let Ok(mut guard) = ANDROID_PENDING_KEY_PATH.lock() {
                *guard = Some(s);
            }
            wake_android_ui();
        }
        Ok(())
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnEscapeKey<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
) {
    ANDROID_ESCAPE_QUEUED.store(true, std::sync::atomic::Ordering::SeqCst);
    wake_android_ui();
}

// === START: [2026-12-01] JNI-колбэки и методы для IME экранной клавиатуры, SFTP-загрузки, уведомлений ===
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnImeCommitText<'caller>(
    mut unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    text: jni::objects::JString<'caller>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let s = text.try_to_string(env)?;
        if !s.is_empty() {
            if let Ok(mut guard) = ANDROID_IME_EVENTS.lock() {
                guard.push(AndroidImeEvent::CommitText(s));
            }
            wake_android_ui();
        }
        Ok(())
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnImeBackspace<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    count: jni::sys::jint,
) {
    if count > 0 {
        if let Ok(mut guard) = ANDROID_IME_EVENTS.lock() {
            guard.push(AndroidImeEvent::Backspace(count as usize));
        }
        wake_android_ui();
    }
}

#[cfg(target_os = "android")]
pub fn take_android_ime_events() -> Vec<AndroidImeEvent> {
    ANDROID_IME_EVENTS
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnSftpUploadPicked<'caller>(
    mut unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    paths: jni::objects::JObjectArray<'caller, jni::objects::JString<'caller>>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let len = paths.len(env)?;
        let mut collected = Vec::with_capacity(len);
        for i in 0..len {
            let elem = paths.get_element(env, i)?;
            let s = elem.try_to_string(env)?;
            if !s.is_empty() {
                collected.push(std::path::PathBuf::from(s));
            }
        }
        if !collected.is_empty() {
            if let Ok(mut guard) = ANDROID_PENDING_SFTP_UPLOADS.lock() {
                guard.extend(collected);
            }
            wake_android_ui();
        }
        Ok(())
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

#[cfg(target_os = "android")]
pub fn android_open_sftp_files_picker() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("openSftpFilesPicker"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn android_open_sftp_folder_picker() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("openSftpFolderPicker"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn take_android_sftp_uploads() -> Vec<std::path::PathBuf> {
    ANDROID_PENDING_SFTP_UPLOADS
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

#[cfg(target_os = "android")]
pub fn android_toggle_soft_keyboard() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("toggleSoftKeyboard"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}

// === START: [2026-12-18] Явное открытие и скрытие экранной клавиатуры на Android ===
#[cfg(target_os = "android")]
pub fn android_show_soft_keyboard() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("showSoftKeyboard"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn android_hide_soft_keyboard() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("hideSoftKeyboard"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}
// === END: [2026-12-18] Явное открытие и скрытие экранной клавиатуры на Android ===

// === START: [2026-12-18] JNI-мост для каталога и установки APK-обновлений на Android ===
#[cfg(target_os = "android")]
pub fn android_apk_update_dir() -> Option<std::path::PathBuf> {
    use jni::{jni_sig, jni_str, objects::JString};
    let mut out: Option<std::path::PathBuf> = None;
    let _ = with_android_activity(|env, activity| {
        let val = env.call_method(
            activity,
            jni_str!("getCacheUpdateDirPath"),
            jni_sig!(() -> JString),
            &[],
        )?;
        let obj = val.l()?;
        if !obj.is_null() {
            let jstr = unsafe { JString::from_raw(env, obj.into_raw()) };
            if let Ok(s) = jstr.try_to_string(env) {
                if !s.is_empty() {
                    out = Some(std::path::PathBuf::from(s));
                }
            }
        }
        Ok(())
    });
    out
}

#[cfg(target_os = "android")]
pub fn android_install_apk(path: &str) -> Result<String, String> {
    use jni::{jni_sig, jni_str, objects::{JString, JValue}};
    let mut res: Result<String, String> = Err("Android Activity недоступна".to_string());
    let jni_ok = with_android_activity(|env, activity| {
        let jpath = env.new_string(path)?;
        let val = env.call_method(
            activity,
            jni_str!("installApk"),
            jni_sig!((JString) -> JString),
            &[JValue::Object(&jpath)],
        )?;
        let obj = val.l()?;
        if !obj.is_null() {
            let jstr = unsafe { JString::from_raw(env, obj.into_raw()) };
            if let Ok(s) = jstr.try_to_string(env) {
                if let Some(err) = s.strip_prefix("ERR:") {
                    res = Err(err.to_string());
                } else {
                    res = Ok(s);
                }
            }
        }
        Ok(())
    });
    if jni_ok.is_none() {
        return Err("Ошибка вызова JNI Activity".to_string());
    }
    res
}
// === END: [2026-12-18] JNI-мост для каталога и установки APK-обновлений на Android ===

// === START: [2026-12-04] Получение высоты экранной клавиатуры Android (IME bottom inset) и флага Extra Keys ===
#[cfg(target_os = "android")]
static ANDROID_IME_BOTTOM_PX: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(0);

#[cfg(target_os = "android")]
static ANDROID_SHOW_EXTRA_KEYS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnImeInsetsChanged<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    bottom_px: jni::sys::jint,
    show_extra_keys: jni::sys::jboolean,
) {
    ANDROID_IME_BOTTOM_PX.store(bottom_px.max(0), std::sync::atomic::Ordering::Release);
    ANDROID_SHOW_EXTRA_KEYS.store(show_extra_keys, std::sync::atomic::Ordering::Release);
    wake_android_ui();
}

#[cfg(target_os = "android")]
pub fn android_ime_bottom_inset_px() -> i32 {
    ANDROID_IME_BOTTOM_PX.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(target_os = "android")]
pub fn android_show_extra_keys() -> bool {
    ANDROID_SHOW_EXTRA_KEYS.load(std::sync::atomic::Ordering::Acquire)
}
// === END: [2026-12-04] Получение высоты экранной клавиатуры Android (IME bottom inset) и флага Extra Keys ===

// === START: [2026-12-04] Сохранение вкладок и истории при сворачивании приложения Android (onStop) ===
#[cfg(target_os = "android")]
static ANDROID_SAVE_TABS_REQ: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnAppStopped<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
) {
    ANDROID_SAVE_TABS_REQ.store(true, std::sync::atomic::Ordering::Release);
    wake_android_ui();
}

#[cfg(target_os = "android")]
pub fn take_android_save_tabs_req() -> bool {
    ANDROID_SAVE_TABS_REQ.swap(false, std::sync::atomic::Ordering::AcqRel)
}
// === END: [2026-12-04] Сохранение вкладок и истории при сворачивании приложения Android (onStop) ===

#[cfg(target_os = "android")]
pub fn android_show_notification(title: &str, body: &str) {
    use jni::{
        jni_sig, jni_str,
        objects::{JString, JValue},
    };
    let _ = with_android_activity(|env, activity| {
        let jtitle = JString::from_str(env, title)?;
        let jbody = JString::from_str(env, body)?;
        env.call_method(
            activity,
            jni_str!("showNotification"),
            jni_sig!((title: JString, body: JString) -> ()),
            &[JValue::Object(&jtitle), JValue::Object(&jbody)],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn android_downloads_dir() -> std::path::PathBuf {
    use jni::{jni_sig, jni_str, objects::JString};
    if let Some(Some(path)) = with_android_activity(|env, activity| {
        let obj = env
            .call_method(
                activity,
                jni_str!("getDownloadsDirPath"),
                jni_sig!(() -> JString),
                &[],
            )?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let jstr = env.cast_local::<JString>(obj)?;
        let s = jstr.try_to_string(env)?;
        if s.is_empty() {
            Ok(None)
        } else {
            Ok(Some(std::path::PathBuf::from(s)))
        }
    }) {
        return path;
    }
    std::path::PathBuf::from("/sdcard/Download/RemoteShell")
}
// === END: [2026-12-01] JNI-колбэки и методы для SFTP-загрузки, уведомлений, клавиатуры и Alt_R/Ctrl_R ===

#[cfg(target_os = "android")]
fn with_android_activity<T>(
    f: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    let app = ANDROID_APP.read().ok().and_then(|g| g.clone())?;
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let raw_activity = app.activity_as_ptr() as jni::sys::jobject;
    vm.attach_current_thread(|env| -> jni::errors::Result<Option<T>> {
        let activity = unsafe {
            env.as_cast_raw::<jni::refs::Global<jni::objects::JObject>>(&raw_activity)?
        };
        match f(env, activity.as_ref()) {
            Ok(val) => Ok(Some(val)),
            Err(_) => {
                let _ = env.exception_clear();
                Ok(None)
            }
        }
    })
    .ok()
    .flatten()
}

#[cfg(target_os = "android")]
pub fn apply_android_status_bar(hide: bool) {
    use jni::{jni_sig, jni_str, objects::JValue};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("setHideStatusBar"),
            jni_sig!((hide: bool) -> ()),
            &[JValue::Bool(hide)],
        )?;
        Ok(())
    });
    wake_android_ui();
}

#[cfg(target_os = "android")]
pub fn android_top_inset_px() -> i32 {
    use jni::{jni_sig, jni_str};
    if let Some(h) = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("getStatusBarHeightPx"),
            jni_sig!(() -> i32),
            &[],
        )?
        .i()
    }) {
        if h > 0 {
            return h;
        }
    }
    0
}

#[cfg(target_os = "android")]
pub fn android_open_key_file_picker() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("openKeyFilePicker"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn take_android_picked_key_path() -> Option<String> {
    ANDROID_PENDING_KEY_PATH
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}

#[cfg(target_os = "android")]
pub fn android_clipboard_get() -> Option<String> {
    use jni::{jni_sig, jni_str, objects::JString};
    with_android_activity(|env, activity| {
        let obj = env
            .call_method(
                activity,
                jni_str!("getClipboardText"),
                jni_sig!(() -> JString),
                &[],
            )?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let jstr = env.cast_local::<JString>(obj)?;
        let s = jstr.try_to_string(env)?;
        if s.is_empty() {
            Ok(None)
        } else {
            Ok(Some(s))
        }
    })
    .flatten()
}

#[cfg(target_os = "android")]
pub fn android_clipboard_set(text: &str) {
    use jni::{
        jni_sig, jni_str,
        objects::{JString, JValue},
    };
    let _ = with_android_activity(|env, activity| {
        let jtext = JString::from_str(env, text)?;
        env.call_method(
            activity,
            jni_str!("setClipboardText"),
            jni_sig!((text: JString) -> ()),
            &[JValue::Object(&jtext)],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn latch_android_escape_frame() {
    let queued = ANDROID_ESCAPE_QUEUED.swap(false, std::sync::atomic::Ordering::SeqCst);
    ANDROID_ESCAPE_FRAME.store(queued, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(target_os = "android")]
pub fn android_escape_this_frame() -> bool {
    ANDROID_ESCAPE_FRAME.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(target_os = "android")]
pub fn consume_android_escape_frame() {
    ANDROID_ESCAPE_FRAME.store(false, std::sync::atomic::Ordering::SeqCst);
}
// === END: [2026-12-01] JNI-мост с MainActivity (статус-бар, SAF пикер ключей, буфер обмена, Esc) ===

// === START: [2026-12-08] JNI-мост для выбора/создания/чтения/записи/шаринга .rshell файла синхронизации ===
// === START: [2026-12-09] JNI-мост SAF с флагом writable и детальной диагностикой записи ===
#[cfg(target_os = "android")]
static ANDROID_PENDING_SYNC_URI: std::sync::Mutex<Option<(String, String, bool)>> =
    std::sync::Mutex::new(None);

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_remoteshell_app_MainActivity_nativeOnSyncUriPicked<'caller>(
    mut unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    uri_str: jni::objects::JString<'caller>,
    display_name: jni::objects::JString<'caller>,
    writable: jni::sys::jboolean,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let u = uri_str.try_to_string(env)?;
        let n = display_name.try_to_string(env)?;
        let is_writable = writable;
        if !u.is_empty() {
            if let Ok(mut guard) = ANDROID_PENDING_SYNC_URI.lock() {
                *guard = Some((u, n, is_writable));
            }
            wake_android_ui();
        }
        Ok(())
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

#[cfg(target_os = "android")]
pub fn take_android_sync_uri_picked() -> Option<(String, String, bool)> {
    ANDROID_PENDING_SYNC_URI
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}
// === END: [2026-12-09] JNI-мост SAF с флагом writable и детальной диагностикой записи ===

#[cfg(target_os = "android")]
pub fn android_open_sync_file_picker() {
    use jni::{jni_sig, jni_str};
    let _ = with_android_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("openSyncFilePicker"),
            jni_sig!(() -> ()),
            &[],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn android_create_sync_file_picker(suggested_name: &str) {
    use jni::{
        jni_sig, jni_str,
        objects::{JString, JValue},
    };
    let _ = with_android_activity(|env, activity| {
        let jname = JString::from_str(env, suggested_name)?;
        env.call_method(
            activity,
            jni_str!("createSyncFilePicker"),
            jni_sig!((name: JString) -> ()),
            &[JValue::Object(&jname)],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn android_read_sync_uri_bytes(uri: &str) -> Option<Vec<u8>> {
    use jni::{
        jni_sig, jni_str,
        objects::{JByteArray, JString, JValue},
    };
    with_android_activity(|env, activity| {
        let juri = JString::from_str(env, uri)?;
        let obj = env
            .call_method(
                activity,
                jni_str!("readSyncUriBytes"),
                jni_sig!((uri: JString) -> byte[]),
                &[JValue::Object(&juri)],
            )?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let arr = env.cast_local::<JByteArray>(obj)?;
        let bytes = env.convert_byte_array(&arr)?;
        Ok(Some(bytes))
    })
    .flatten()
}

// === START: [2026-12-09] Детальный результат записи в SAF URI ===
#[cfg(target_os = "android")]
pub fn android_write_sync_uri_bytes(uri: &str, data: &[u8]) -> Result<(), String> {
    use jni::{
        jni_sig, jni_str,
        objects::{JString, JValue},
    };
    match with_android_activity(|env, activity| {
        let juri = JString::from_str(env, uri)?;
        let jbytes = env.byte_array_from_slice(data)?;
        let res_obj = env
            .call_method(
                activity,
                jni_str!("writeSyncUriBytes"),
                jni_sig!((uri: JString, data: byte[]) -> JString),
                &[JValue::Object(&juri), JValue::Object(&jbytes)],
            )?
            .l()?;
        let res_jstr = env.cast_local::<JString>(res_obj)?;
        let res_str = res_jstr.try_to_string(env)?;
        Ok(res_str)
    }) {
        Some(res) if res == "ok" => Ok(()),
        Some(err) => Err(err),
        None => Err("Не удалось вызвать Android Activity для записи SAF".to_string()),
    }
}
// === END: [2026-12-09] Детальный результат записи в SAF URI ===

#[cfg(target_os = "android")]
pub fn android_share_sync_file(path: &str) {
    use jni::{
        jni_sig, jni_str,
        objects::{JString, JValue},
    };
    let _ = with_android_activity(|env, activity| {
        let jpath = JString::from_str(env, path)?;
        env.call_method(
            activity,
            jni_str!("shareSyncFile"),
            jni_sig!((path: JString) -> ()),
            &[JValue::Object(&jpath)],
        )?;
        Ok(())
    });
}
// === END: [2026-12-08] JNI-мост для выбора/создания/чтения/записи/шаринга .rshell файла синхронизации ===

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    if let Ok(mut guard) = ANDROID_APP.write() {
        *guard = Some(app.clone());
    }
    if let Some(dir) = app.internal_data_path() {
        profile::set_app_data_dir(dir);
    }
    let hide_status_bar = profile::ProfileStore::load().android_hide_status_bar;
    apply_android_status_bar(hide_status_bar);
// === END: [2026-12-01] Сохранение AndroidApp и установка статус-бара через MainActivity ===
    let mut create_new = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    create_new.instance_descriptor.backends =
        eframe::wgpu::Backends::VULKAN | eframe::wgpu::Backends::GL;
    create_new.power_preference = eframe::wgpu::PowerPreference::LowPower;
    create_new.device_descriptor = Arc::new(|_adapter| eframe::wgpu::DeviceDescriptor {
        label: Some("remote-shell-android"),
        required_features: eframe::wgpu::Features::default(),
        required_limits: eframe::wgpu::Limits::downlevel_webgl2_defaults()
            .using_resolution(eframe::wgpu::Limits::default()),
        memory_hints: eframe::wgpu::MemoryHints::MemoryUsage,
        experimental_features: eframe::wgpu::ExperimentalFeatures::default(),
        trace: eframe::wgpu::Trace::default(),
    });
    let native_options = eframe::NativeOptions {
        android_app: Some(app),
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            surface: eframe::egui_wgpu::SurfaceConfig {
                present_mode: eframe::wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: Some(1),
            },
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(create_new),
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Remote Shell",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    );
    if let Ok(mut guard) = ANDROID_EGUI_CTX.write() {
        *guard = None;
    }
    if let Ok(mut guard) = ANDROID_APP.write() {
        *guard = None;
    }
}
// === END: [2026-12-01] Общая библиотека Urazov SSH с точками входа для Desktop и Android (NativeActivity) ===


// === START: [2026-12-15] Кроссплатформенная проверка аппаратного wgpu-адаптера без InstanceDescriptor::default() (wgpu 30) ===
#[cfg(any(target_os = "windows", all(test, target_os = "macos")))]
fn has_hardware_wgpu_adapter(backends: eframe::wgpu::Backends) -> bool {
    let mut desc = eframe::wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    let instance = eframe::wgpu::Instance::new(desc);
    tokio::runtime::Builder::new_current_thread()
        .build()
        .map(|rt| {
            let adapters = rt.block_on(instance.enumerate_adapters(backends));
            adapters
                .iter()
                .any(|a| !matches!(a.get_info().device_type, eframe::wgpu::DeviceType::Cpu))
        })
        .unwrap_or(false)
}
// === END: [2026-12-15] Кроссплатформенная проверка аппаратного wgpu-адаптера без InstanceDescriptor::default() (wgpu 30) ===

// === START: [2026-12-18] Расчёт перекрытия клиентской области заголовком окна (Windows RDP / WGL) ===
#[cfg(any(target_os = "windows", test))]
pub(crate) fn compute_caption_overlap_px(title_bar_bottom_y: i32, client_top_y: i32) -> i32 {
    let diff = title_bar_bottom_y.saturating_sub(client_top_y);
    if diff > 0 && diff <= 64 {
        diff
    } else {
        0
    }
}
// === END: [2026-12-18] Расчёт перекрытия клиентской области заголовком окна (Windows RDP / WGL) ===

// === START: [2026-12-15] Выбор рендерера Windows (glow в RDP/WARP, wgpu на аппаратном GPU) и watcher WM_WTSSESSION_CHANGE ===
#[cfg(target_os = "windows")]
mod win_rdp_gfx {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub static WINDOWS_GL_NEEDS_RESTART: AtomicBool = AtomicBool::new(false);
    pub static WINDOWS_GL_RESTARTING: AtomicBool = AtomicBool::new(false);
    static WINDOWS_WATCHER_STARTED: AtomicBool = AtomicBool::new(false);
    static WAS_DISCONNECTED: AtomicBool = AtomicBool::new(false);

    #[repr(C)]
    struct WNDCLASSW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: *mut c_void,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct MSG {
        hwnd: *mut c_void,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    // === START: [2026-12-18] Win32 структуры для расчёта перекрытия заголовка ===
    #[repr(C)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct TITLEBARINFO {
        cb_size: u32,
        rc_title_bar: RECT,
        rgstate: [u32; 6],
    }
    // === END: [2026-12-18] Win32 структуры для расчёта перекрытия заголовка ===

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
        fn GetCurrentProcessId() -> u32;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetActiveWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(h_wnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
        fn GetWindowLongW(h_wnd: *mut c_void, n_index: i32) -> i32;
        fn GetTitleBarInfo(h_wnd: *mut c_void, pti: *mut TITLEBARINFO) -> i32;
        fn ClientToScreen(h_wnd: *mut c_void, lp_point: *mut POINT) -> i32;
        fn SetProcessDPIAware() -> i32;
        fn RegisterClassW(lp_wnd_class: *const WNDCLASSW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: *mut c_void,
            h_menu: *mut c_void,
            h_instance: *mut c_void,
            lp_param: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(h_wnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn GetMessageW(lp_msg: *mut MSG, h_wnd: *mut c_void, w_min: u32, w_max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const MSG) -> i32;
        fn DispatchMessageW(lp_msg: *const MSG) -> isize;
    }

    #[link(name = "wtsapi32")]
    extern "system" {
        fn WTSRegisterSessionNotification(h_wnd: *mut c_void, dw_flags: u32) -> i32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        if msg == 0x02B1 {
            // WM_WTSSESSION_CHANGE
            if wparam == 0x2 || wparam == 0x4 {
                // WTS_CONSOLE_DISCONNECT / WTS_REMOTE_DISCONNECT
                WAS_DISCONNECTED.store(true, Ordering::Release);
            } else if (wparam == 0x1 || wparam == 0x3)
                && WAS_DISCONNECTED.swap(false, Ordering::AcqRel)
            {
                // WTS_CONSOLE_CONNECT / WTS_REMOTE_CONNECT
                WINDOWS_GL_NEEDS_RESTART.store(true, Ordering::Release);
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    if !WINDOWS_GL_RESTARTING.load(Ordering::Acquire) {
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).spawn();
                        }
                        std::process::exit(0);
                    }
                });
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    // === START: [2026-12-18] Включение PerMonitorV2 DPI и расчёт перекрытия заголовка окна ===
    pub fn enable_per_monitor_dpi_v2() {
        unsafe {
            let user32_name = to_wide_null("user32.dll");
            let user32 = GetModuleHandleW(user32_name.as_ptr());
            if !user32.is_null() {
                let proc = GetProcAddress(user32, b"SetProcessDpiAwarenessContext\0".as_ptr());
                if !proc.is_null() {
                    let set_ctx: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(proc);
                    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 (-4), fallback PER_MONITOR_AWARE (-3)
                    if set_ctx(-4isize) != 0 || set_ctx(-3isize) != 0 {
                        return;
                    }
                }
            }
            let _ = SetProcessDPIAware();
        }
    }

    pub fn non_client_caption_overlap_px() -> i32 {
        unsafe {
            let cur_pid = GetCurrentProcessId();
            let mut hwnd = GetActiveWindow();
            let mut pid = 0u32;
            if hwnd.is_null()
                || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || pid != cur_pid
            {
                hwnd = GetForegroundWindow();
                pid = 0;
                if hwnd.is_null()
                    || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                    || pid != cur_pid
                {
                    return 0;
                }
            }
            const GWL_STYLE: i32 = -16;
            const WS_CAPTION: i32 = 0x00C0_0000;
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            if (style & WS_CAPTION) != WS_CAPTION {
                return 0;
            }
            let mut tbi: TITLEBARINFO = std::mem::zeroed();
            tbi.cb_size = std::mem::size_of::<TITLEBARINFO>() as u32;
            if GetTitleBarInfo(hwnd, &mut tbi) == 0 {
                return 0;
            }
            const STATE_SYSTEM_INVISIBLE: u32 = 0x0000_8000;
            const STATE_SYSTEM_OFFSCREEN: u32 = 0x0001_0000;
            if (tbi.rgstate[0] & (STATE_SYSTEM_INVISIBLE | STATE_SYSTEM_OFFSCREEN)) != 0 {
                return 0;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if ClientToScreen(hwnd, &mut pt) == 0 {
                return 0;
            }
            super::compute_caption_overlap_px(tbi.rc_title_bar.bottom, pt.y)
        }
    }
    // === END: [2026-12-18] Включение PerMonitorV2 DPI и расчёт перекрытия заголовка окна ===

    pub fn should_use_glow() -> bool {
        if let Ok(v) = std::env::var("REMOTE_SHELL_RENDERER") {
            let low = v.trim().to_ascii_lowercase();
            if low == "glow" {
                return true;
            }
            if low == "wgpu" {
                return false;
            }
        }
        if unsafe { GetSystemMetrics(0x1000 /* SM_REMOTESESSION */) } != 0 {
            return true;
        }
        // === START: [2026-12-15] Использование общего хелпера has_hardware_wgpu_adapter (wgpu 30) ===
        !super::has_hardware_wgpu_adapter(
            eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN,
        )
        // === END: [2026-12-15] Использование общего хелпера has_hardware_wgpu_adapter (wgpu 30) ===
    }

    pub fn start_watcher() {
        if WINDOWS_WATCHER_STARTED.swap(true, Ordering::AcqRel) {
            return;
        }
        std::thread::spawn(|| unsafe {
            let h_inst = GetModuleHandleW(ptr::null());
            let cls = to_wide_null("RemoteShellWtsWatcher");
            let wc = WNDCLASSW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: h_inst,
                h_icon: ptr::null_mut(),
                h_cursor: ptr::null_mut(),
                hbr_background: ptr::null_mut(),
                lpsz_menu_name: ptr::null(),
                lpsz_class_name: cls.as_ptr(),
            };
            RegisterClassW(&wc);
            let title = to_wide_null("RemoteShellWtsWatcher");
            let hwnd = CreateWindowExW(
                0,
                cls.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                h_inst,
                ptr::null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            let _ = WTSRegisterSessionNotification(hwnd, 0 /* NOTIFY_FOR_THIS_SESSION */);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }
}

#[cfg(target_os = "windows")]
fn windows_should_use_glow() -> bool {
    win_rdp_gfx::should_use_glow()
}

#[cfg(target_os = "windows")]
fn start_windows_rdp_session_watcher() {
    win_rdp_gfx::start_watcher();
}

#[cfg(target_os = "windows")]
pub fn take_windows_gl_restart_req() -> bool {
    win_rdp_gfx::WINDOWS_GL_NEEDS_RESTART.swap(false, std::sync::atomic::Ordering::AcqRel)
}

#[cfg(target_os = "windows")]
pub fn mark_windows_gl_restarting() {
    win_rdp_gfx::WINDOWS_GL_RESTARTING.store(true, std::sync::atomic::Ordering::Release);
}

// === START: [2026-12-18] Включение PerMonitorV2 DPI и диагностика перекрытия заголовка окна на Windows ===
#[cfg(target_os = "windows")]
pub fn windows_caption_overlap_px() -> i32 {
    win_rdp_gfx::non_client_caption_overlap_px()
}
// === END: [2026-12-18] Включение PerMonitorV2 DPI и диагностика перекрытия заголовка окна на Windows ===
// === END: [2026-12-15] Выбор рендерера Windows (glow в RDP/WARP, wgpu на аппаратном GPU) и watcher WM_WTSSESSION_CHANGE ===

// === START: [2026-12-15] Тест компиляции и вызова has_hardware_wgpu_adapter на macOS (Metal) ===
#[cfg(all(test, target_os = "macos"))]
mod wgpu_probe_tests {
    #[test]
    fn metal_wgpu_adapter_probe_runs_cleanly() {
        let _ = super::has_hardware_wgpu_adapter(eframe::wgpu::Backends::METAL);
    }
}
// === END: [2026-12-15] Тест компиляции и вызова has_hardware_wgpu_adapter на macOS (Metal) ===

// === START: [2026-12-18] Тест расчёта перекрытия заголовка окна (Windows RDP / WGL) ===
#[cfg(test)]
mod caption_overlap_tests {
    #[test]
    fn compute_caption_overlap_px_handles_normal_overlap_and_outliers() {
        assert_eq!(super::compute_caption_overlap_px(32, 32), 0);
        assert_eq!(super::compute_caption_overlap_px(30, 40), 0);
        assert_eq!(super::compute_caption_overlap_px(40, 32), 8);
        assert_eq!(super::compute_caption_overlap_px(100, 36), 64);
        assert_eq!(super::compute_caption_overlap_px(120, 30), 0);
    }
}
// === END: [2026-12-18] Тест расчёта перекрытия заголовка окна (Windows RDP / WGL) ===