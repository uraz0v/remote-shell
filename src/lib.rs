// === START: [2026-12-01] Общая библиотека Urazov SSH с точками входа для Desktop и Android (NativeActivity) ===
pub mod app;
pub mod ppk;
pub mod profile;
pub mod rdp;
pub mod session;
pub mod terminal;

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

    let mut r = 12.0 + (1.0 - v) * 14.0;
    let mut g = 18.0 + (1.0 - v) * 20.0;
    let mut b = 30.0 + (1.0 - v) * 32.0;

    if v < 0.27 {
        let t_bar = 1.0 - smoothstep(0.255, 0.27, v);
        r = r * (1.0 - t_bar) + 30.0 * t_bar;
        g = g * (1.0 - t_bar) + 41.0 * t_bar;
        b = b * (1.0 - t_bar) + 59.0 * t_bar;
    }

    let d_div = (v - 0.27).abs();
    if d_div < 0.008 {
        let t_div = (1.0 - smoothstep(0.0, 0.008, d_div)) * 0.4;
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
        let dd = (u - dx).hypot(v - dy) - 0.024;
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

    let d_chev = sdf_segment(u, v, 0.18, 0.46, 0.29, 0.56)
        .min(sdf_segment(u, v, 0.29, 0.56, 0.18, 0.66))
        - 0.030;
    if d_chev < 0.01 {
        let t_c = 1.0 - smoothstep(-0.006, 0.006, d_chev);
        r = r * (1.0 - t_c) + 56.0 * t_c;
        g = g * (1.0 - t_c) + 189.0 * t_c;
        b = b * (1.0 - t_c) + 248.0 * t_c;
    }

    let (cx, top_y, arc_cy, radius, thickness) = (0.53f32, 0.42f32, 0.62f32, 0.125f32, 0.042f32);
    let d_left = sdf_segment(u, v, cx - radius, top_y, cx - radius, arc_cy) - thickness;
    let d_right = sdf_segment(u, v, cx + radius, top_y, cx + radius, arc_cy) - thickness;
    let d_arc = if v >= arc_cy {
        ((u - cx).hypot(v - arc_cy) - radius).abs() - thickness
    } else {
        1.0
    };
    let d_u = d_left.min(d_right).min(d_arc);
    if d_u < 0.01 {
        let t_u = 1.0 - smoothstep(-0.006, 0.006, d_u);
        r = r * (1.0 - t_u) + 244.0 * t_u;
        g = g * (1.0 - t_u) + 248.0 * t_u;
        b = b * (1.0 - t_u) + 255.0 * t_u;
    }

    let d_cur = sdf_rounded_box(u, v, 0.79, 0.73, 0.065, 0.032, 0.012);
    if d_cur < 0.04 {
        let glow = (-d_cur.max(0.0) * 45.0).exp() * 0.35;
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
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_position(Pos2::new(ws.x, ws.y))
        .with_inner_size(Vec2::new(ws.width, ws.height))
        .with_min_inner_size(Vec2::new(600.0, 400.0))
        .with_icon(Arc::new(icon))
        .with_title("Urazov SSH");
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
            label: Some("urazov-ssh-metal"),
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

    #[cfg(not(target_os = "macos"))]
    let native_options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
// === END: [2026-12-04] Восстановление fullscreen/maximized/размера и отключение встроенного persist_window ===

    eframe::run_native(
        "Urazov SSH",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    )
}

// === START: [2026-12-01] JNI-мост с MainActivity (статус-бар, SAF пикер ключей, буфер обмена, Esc) ===
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> =
    std::sync::OnceLock::new();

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
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnSpecialKey<'caller>(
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
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnLayoutChanged<'caller>(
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

#[cfg(target_os = "android")]
fn wake_android_ui() {
    if let Some(app) = ANDROID_APP.get() {
        app.create_waker().wake();
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnKeyFilePicked<'caller>(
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
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnEscapeKey<'caller>(
    _unowned_env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
) {
    ANDROID_ESCAPE_QUEUED.store(true, std::sync::atomic::Ordering::SeqCst);
    wake_android_ui();
}

// === START: [2026-12-01] JNI-колбэки и методы для IME экранной клавиатуры, SFTP-загрузки, уведомлений ===
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnImeCommitText<'caller>(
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
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnImeBackspace<'caller>(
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
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnSftpUploadPicked<'caller>(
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

// === START: [2026-12-04] Получение высоты экранной клавиатуры Android (IME bottom inset) и флага Extra Keys ===
#[cfg(target_os = "android")]
static ANDROID_IME_BOTTOM_PX: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(0);

#[cfg(target_os = "android")]
static ANDROID_SHOW_EXTRA_KEYS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnImeInsetsChanged<'caller>(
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
pub extern "system" fn Java_com_urazov_sshclient_MainActivity_nativeOnAppStopped<'caller>(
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
    std::path::PathBuf::from("/sdcard/Download/UrazovSSH")
}
// === END: [2026-12-01] JNI-колбэки и методы для SFTP-загрузки, уведомлений, клавиатуры и Alt_R/Ctrl_R ===

#[cfg(target_os = "android")]
fn with_android_activity<T>(
    f: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    let app = ANDROID_APP.get()?;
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

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
// === START: [2026-12-01] Сохранение AndroidApp и установка статус-бара через MainActivity ===
    let _ = ANDROID_APP.set(app.clone());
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
        label: Some("urazov-ssh-android"),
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
        "Urazov SSH",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    );
}
// === END: [2026-12-01] Общая библиотека Urazov SSH с точками входа для Desktop и Android (NativeActivity) ===
