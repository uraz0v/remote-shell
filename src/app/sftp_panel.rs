// === START: [2026-11-30] Модуль боковой SFTP-панели с кешированием ширины (выделен из app.rs) ===
use super::SshApp;
use crate::session::RemoteFileEntry;
use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, FontId, Key, RichText, Sense};

impl SshApp {
    pub(super) fn render_sftp_panel(&mut self, ui: &mut egui::Ui) {
        if self.profile_store.sftp_view_mode == crate::profile::SftpViewMode::DualPane {
            return;
        }
        let ctx = ui.ctx();
        let Some(tab) = self.tabs.get_mut(self.active_tab_index) else {
            return;
        };
        let Some(session) = tab.active_session_mut() else {
            return;
        };
        if !session.sftp_open {
            return;
        }

        let mut navigate_to: Option<String> = None;
        let mut download_items: Vec<(String, String, bool)> = Vec::new();
        let mut trigger_upload_files = false;
        let mut trigger_upload_folder = false;

        let (cwd, files, loading, status, progress) = {
            let st = session.sftp_state.lock().unwrap();
            (
                st.cwd.clone(),
                std::sync::Arc::clone(&st.files),
                st.loading,
                st.status.clone(),
                st.progress.clone(),
            )
        };

        if !loading && !files.is_empty() {
            let sig = (cwd.clone(), files.len());
            if sig != self.sftp_last_sig {
                self.sftp_last_sig = sig;
                self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
            }
        }

        let cols_cfg = &self.profile_store.sftp_columns;
        let ui_font_bits = self.profile_store.ui_font_size.to_bits();
        let width_sig = (
            cwd.clone(),
            files.len(),
            ui_font_bits,
            cols_cfg.show_size,
            cols_cfg.show_modified,
            cols_cfg.show_permissions,
        );
        if width_sig != self.sftp_cached_width_sig || self.sftp_cached_width <= 0.0 {
            let ui_font = FontId::proportional(self.profile_store.ui_font_size);
            let (max_name_px, fixed_cols_px) = ctx.fonts_mut(|f| {
                let name_w = files
                    .iter()
                    .filter(|e| e.name != "." && e.name != "..")
                    .map(|e| {
                        let (icon, _) = file_icon_and_color(e);
                        let txt = format!("{}  {}", icon, e.name);
                        f.layout_no_wrap(txt, ui_font.clone(), Color32::WHITE)
                            .size()
                            .x
                    })
                    .fold(60.0f32, f32::max);
                let size_w = if cols_cfg.show_size {
                    f.layout_no_wrap("999.99 MB".to_string(), ui_font.clone(), Color32::WHITE)
                        .size()
                        .x
                } else {
                    0.0
                };
                let date_w = if cols_cfg.show_modified {
                    f.layout_no_wrap(
                        "2026-11-27 05:58".to_string(),
                        ui_font.clone(),
                        Color32::WHITE,
                    )
                    .size()
                    .x
                } else {
                    0.0
                };
                let perm_w = if cols_cfg.show_permissions {
                    f.layout_no_wrap("drwxrwxrwx".to_string(), ui_font.clone(), Color32::WHITE)
                        .size()
                        .x
                } else {
                    0.0
                };
                (name_w, 48.0 + size_w + date_w + perm_w + 32.0 + 34.0)
            });
            let screen_w = ctx.content_rect().width();
            let max_allowed = (screen_w * 0.65).clamp(460.0, 860.0);
            self.sftp_cached_width = (max_name_px + fixed_cols_px).clamp(420.0, max_allowed);
            self.sftp_cached_width_sig = width_sig;
        }
        let ideal_width = self.sftp_cached_width;

        let panel_id = format!("session_sftp_drawer_{}", self.sftp_panel_gen);
        egui::Panel::right(panel_id)
            .resizable(true)
            .default_size(ideal_width)
            .min_size(380.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SFTP").color(Color32::from_rgb(59, 130, 246)).strong());
                    ui.label(RichText::new(&cwd).monospace().color(Color32::WHITE));
                    if loading {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("⇄ Far")
                            .on_hover_text("Переключиться в двухпанельный режим (Локально ⇄ Сервер)")
                            .clicked()
                        {
                            self.profile_store.sftp_view_mode =
                                crate::profile::SftpViewMode::DualPane;
                            let _ = self.profile_store.save();
                        }
                        if ui
                            .small_button("🎯 CWD")
                            .on_hover_text("Перейти в текущий каталог терминала")
                            .clicked()
                        {
                            session.open_sftp_at_terminal_cwd();
                        }
                    });
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("⬆ Вверх").clicked() {
                        let parent = std::path::Path::new(&cwd)
                            .parent()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| "/".to_string());
                        self.sftp_selected.clear();
                        navigate_to = Some(parent);
                    }
                    if ui.button("🔄").on_hover_text("Обновить").clicked() {
                        navigate_to = Some(cwd.clone());
                    }
                    if ui.button("➕ Папка").on_hover_text("Создать каталог на сервере").clicked() {
                        self.show_sftp_mkdir = true;
                        self.sftp_mkdir_name.clear();
                    }
                    if render_columns_menu(ui, &mut self.profile_store.sftp_columns) {
                        self.sftp_cached_width = 0.0;
                        self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
                        let _ = self.profile_store.save();
                    }
                    if ui
                        .button(
                            RichText::new("⬆ Файлы")
                                .color(Color32::from_rgb(74, 222, 128)),
                        )
                        .on_hover_text("Загрузить файлы (Finder)")
                        .clicked()
                    {
                        trigger_upload_files = true;
                    }
                    if ui
                        .button(
                            RichText::new("⬆ Папку")
                                .color(Color32::from_rgb(74, 222, 128)),
                        )
                        .on_hover_text("Загрузить папку (Finder)")
                        .clicked()
                    {
                        trigger_upload_folder = true;
                    }

                    let selected_count = self.sftp_selected.len();
                    let dl_btn_text = if selected_count > 0 {
                        format!("⬇ Скачать выбранное ({})", selected_count)
                    } else {
                        "⬇ Скачать выбранное".to_string()
                    };
                    let dl_btn = egui::Button::new(
                        RichText::new(dl_btn_text).color(if selected_count > 0 {
                            Color32::from_rgb(96, 165, 250)
                        } else {
                            Color32::from_rgb(120, 130, 145)
                        }),
                    );
                    if ui.add_enabled(selected_count > 0, dl_btn).clicked() {
                        for f in files.iter() {
                            if self.sftp_selected.contains(&f.name) {
                                let remote = join_remote_path(&cwd, &f.name);
                                download_items.push((remote, f.name.clone(), f.is_dir));
                            }
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Фильтр:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sftp_filter)
                            .desired_width(180.0)
                            .hint_text("поиск файла..."),
                    );
                    if !self.sftp_filter.is_empty() && ui.small_button("×").clicked() {
                        self.sftp_filter.clear();
                    }
                    if let Some(st_msg) = status {
                        ui.label(
                            RichText::new(st_msg).color(Color32::from_rgb(250, 204, 21)),
                        );
                    }
                });

                if progress.active {
                    let frac = if progress.total_bytes > 0 {
                        (progress.done_bytes as f32 / progress.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let text = format!(
                        "{}  {:.1}%  ({} / {})  {:.2} MB/s",
                        progress.label,
                        frac * 100.0,
                        format_size(progress.done_bytes),
                        format_size(progress.total_bytes),
                        progress.speed_mb_s
                    );
                    ui.add(egui::ProgressBar::new(frac).text(text).animate(true));
                }

                if self.show_sftp_mkdir {
                    ui.horizontal(|ui| {
                        ui.label("Имя папки:");
                        let ed = ui.add(
                            egui::TextEdit::singleline(&mut self.sftp_mkdir_name)
                                .desired_width(160.0),
                        );
                        ed.request_focus();
                        if ui.button("Создать").clicked()
                            || (ui.input(|i| i.key_pressed(Key::Enter))
                                && !self.sftp_mkdir_name.trim().is_empty())
                        {
                            let target = join_remote_path(&cwd, self.sftp_mkdir_name.trim());
                            session.request_sftp_mkdir(&target);
                            self.show_sftp_mkdir = false;
                        }
                        if ui.button("Отмена").clicked()
                            || ui.input(super::hotkeys::escape_pressed)
                        {
                            self.show_sftp_mkdir = false;
                        }
                    });
                }

                ui.separator();

                let filter_q = self.sftp_filter.trim().to_lowercase();
                let mut sorted_files: Vec<RemoteFileEntry> = files
                    .iter()
                    .filter(|f| {
                        f.name != "."
                            && f.name != ".."
                            && (filter_q.is_empty() || f.name.to_lowercase().contains(&filter_q))
                    })
                    .cloned()
                    .collect();
                sort_remote_entries(&mut sorted_files, &self.profile_store.sftp_columns);
                let cols_cfg = self.profile_store.sftp_columns.clone();
                let num_cols = 2
                    + usize::from(cols_cfg.show_size)
                    + usize::from(cols_cfg.show_modified)
                    + usize::from(cols_cfg.show_permissions);
                let mut cols_changed = false;

                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("sftp_files_grid")
                        .num_columns(num_cols)
                        .min_col_width(18.0)
                        .spacing([8.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            cols_changed |= render_sftp_grid_headers(
                                ui,
                                &mut self.profile_store.sftp_columns,
                                true,
                            );

                            for f in sorted_files.iter() {

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let mut checked = self.sftp_selected.contains(&f.name);
                                    if ui.add(egui::Checkbox::without_text(&mut checked)).changed() {
                                        if checked {
                                            self.sftp_selected.insert(f.name.clone());
                                        } else {
                                            self.sftp_selected.remove(&f.name);
                                        }
                                    }
                                    let dl_tip = if f.is_dir {
                                        "Скачать папку (рекурсивно)"
                                    } else {
                                        "Скачать файл"
                                    };
                                    if ui.small_button("⬇").on_hover_text(dl_tip).clicked() {
                                        download_items.push((
                                            join_remote_path(&cwd, &f.name),
                                            f.name.clone(),
                                            f.is_dir,
                                        ));
                                    }
                                });

                                let (icon, name_color) = file_icon_and_color(f);
                                let label_text = format!("{}  {}", icon, f.name);
                                let item_resp = ui.add(
                                    egui::Label::new(RichText::new(label_text).color(name_color))
                                        .sense(Sense::click()),
                                );
                                if item_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if item_resp.clicked() && f.is_dir {
                                    self.sftp_selected.clear();
                                    navigate_to = Some(join_remote_path(&cwd, &f.name));
                                }

                                if cols_cfg.show_size {
                                    let size_str = if f.is_dir {
                                        "—".to_string()
                                    } else {
                                        format_size(f.size)
                                    };
                                    ui.label(
                                        RichText::new(size_str)
                                            .color(Color32::from_rgb(185, 195, 210)),
                                    );
                                }
                                if cols_cfg.show_modified {
                                    ui.label(
                                        RichText::new(format_mtime(f.mtime))
                                            .color(Color32::from_rgb(160, 170, 185)),
                                    );
                                }
                                if cols_cfg.show_permissions {
                                    ui.label(
                                        RichText::new(format_perm(f.perm, f.is_dir, f.is_symlink))
                                            .monospace()
                                            .color(Color32::from_rgb(140, 150, 165)),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
                if cols_changed {
                    let _ = self.profile_store.save();
                }

                #[cfg(not(target_os = "android"))]
                {
                    if trigger_upload_files {
                        if let Some(paths) = rfd::FileDialog::new().pick_files() {
                            session.request_sftp_upload_items(paths, cwd.clone());
                        }
                    }
                    if trigger_upload_folder {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            session.request_sftp_upload_items(vec![folder], cwd.clone());
                        }
                    }
                }
                #[cfg(target_os = "android")]
                {
                    if trigger_upload_files {
                        crate::android_open_sftp_files_picker();
                    }
                    if trigger_upload_folder {
                        crate::android_open_sftp_folder_picker();
                    }
                }
            });

        if let Some(path) = navigate_to {
            session.request_sftp_list(&path);
        }
        if !download_items.is_empty() {
            #[cfg(target_os = "android")]
            {
                let target_dir = crate::android_downloads_dir();
                let _ = std::fs::create_dir_all(&target_dir);
                session.request_sftp_download_items(download_items, target_dir);
                self.sftp_selected.clear();
            }
            #[cfg(not(target_os = "android"))]
            {
            let dl_dir = dirs::download_dir().or_else(dirs::home_dir);
            if download_items.len() == 1 && !download_items[0].2 {
                let (remote, name, _) = &download_items[0];
                let mut dlg = rfd::FileDialog::new().set_file_name(name);
                if let Some(dir) = &dl_dir {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(dest) = dlg.save_file() {
                    if let Some(parent) = dest.parent() {
                        let dest_name = dest
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| name.clone());
                        session.request_sftp_download_items(
                            vec![(remote.clone(), dest_name, false)],
                            parent.to_path_buf(),
                        );
                    }
                }
            } else {
                let mut dlg = rfd::FileDialog::new();
                if let Some(dir) = &dl_dir {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(target_dir) = dlg.pick_folder() {
                    session.request_sftp_download_items(download_items, target_dir);
                    self.sftp_selected.clear();
                }
            }
            }
        }
    }
}

fn join_remote_path(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{}{}", base, name)
    } else {
        format!("{}/{}", base, name)
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn format_mtime(mtime: Option<u64>) -> String {
    match mtime {
        Some(ts) => {
            if let Some(dt) = DateTime::from_timestamp(ts as i64, 0) {
                let local: DateTime<Local> = dt.with_timezone(&Local);
                local.format("%Y-%m-%d %H:%M").to_string()
            } else {
                "—".to_string()
            }
        }
        None => "—".to_string(),
    }
}

fn format_perm(perm: Option<u32>, is_dir: bool, is_symlink: bool) -> String {
    let Some(m) = perm else {
        return "---------".to_string();
    };
    let kind = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let bits = [
        (0o400, 'r'), (0o200, 'w'), (0o100, 'x'),
        (0o040, 'r'), (0o020, 'w'), (0o010, 'x'),
        (0o004, 'r'), (0o002, 'w'), (0o001, 'x'),
    ];
    let mut s = String::with_capacity(10);
    s.push(kind);
    for (mask, ch) in bits {
        s.push(if (m & mask) != 0 { ch } else { '-' });
    }
    s
}

fn file_icon_and_color(entry: &RemoteFileEntry) -> (&'static str, Color32) {
    classify_file_visual(&entry.name, entry.is_dir, entry.is_symlink, entry.perm)
}

// === START: [2026-12-19] Единая классификация и раскраска файлов для одно- и двухпанельного SFTP ===
pub(super) fn classify_file_visual(
    name: &str,
    is_dir: bool,
    is_symlink: bool,
    perm: Option<u32>,
) -> (&'static str, Color32) {
    if is_symlink {
        return ("🔗", Color32::from_rgb(250, 204, 21));
    }
    if is_dir {
        return ("📁", Color32::from_rgb(96, 165, 250));
    }
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "sh" | "bash" | "zsh" | "py" | "rs" | "go" | "js" | "ts" | "rb" | "pl" => {
            ("📜", Color32::from_rgb(74, 222, 128))
        }
        "conf" | "cfg" | "ini" | "yaml" | "yml" | "json" | "toml" | "xml" => {
            ("⚙", Color32::from_rgb(56, 189, 248))
        }
        "log" | "txt" | "md" | "csv" => ("📝", Color32::from_rgb(203, 213, 225)),
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" | "tgz" => {
            ("📦", Color32::from_rgb(251, 146, 60))
        }
        "pem" | "crt" | "cer" | "key" | "p12" | "pfx" | "pub" => {
            ("🔑", Color32::from_rgb(244, 114, 182))
        }
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" => {
            ("🖼", Color32::from_rgb(192, 132, 252))
        }
        "iso" | "dmg" | "exe" | "bin" | "deb" | "rpm" => {
            ("💿", Color32::from_rgb(248, 113, 113))
        }
        _ => {
            if (perm.unwrap_or(0) & 0o111) != 0 {
                ("📜", Color32::from_rgb(74, 222, 128))
            } else {
                ("📄", Color32::from_rgb(241, 245, 249))
            }
        }
    }
}

pub(super) fn compute_name_column_budget(
    avail_w: f32,
    check_w: f32,
    cols: &crate::profile::SftpColumnsConfig,
    allow_permissions: bool,
) -> f32 {
    let mut meta_w = 0.0f32;
    let mut col_count = 2usize;
    if cols.show_size {
        meta_w += 74.0;
        col_count += 1;
    }
    if cols.show_modified {
        meta_w += 116.0;
        col_count += 1;
    }
    if allow_permissions && cols.show_permissions {
        meta_w += 84.0;
        col_count += 1;
    }
    let spacings = (col_count.saturating_sub(1) as f32) * 8.0 + 12.0;
    (avail_w - check_w - meta_w - spacings).max(72.0)
}
// === END: [2026-12-19] Единая классификация и раскраска файлов для одно- и двухпанельного SFTP ===
// === END: [2026-11-30] Модуль боковой SFTP-панели с кешированием ширины (выделен из app.rs) ===

// === START: [2026-12-18] Двухпанельный файловый менеджер Far/TC (Локально <-> SFTP) ===
#[derive(Debug, Clone)]
pub struct LocalFileEntry {
    pub name: String,
    pub path: std::path::PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub perm: Option<u32>,
    pub size: u64,
    pub mtime: Option<i64>,
}

#[derive(Debug, Clone)]
pub enum SftpModalAction {
    Mkdir {
        remote: bool,
        name: String,
    },
    Rename {
        remote: bool,
        old_name: String,
        new_name: String,
    },
    ConfirmDelete {
        remote: bool,
        items: Vec<(String, bool)>,
    },
}

#[derive(Default)]
pub struct LocalSftpPaneState {
    pub initialized: bool,
    pub cwd: std::path::PathBuf,
    pub path_input: String,
    pub entries: Vec<LocalFileEntry>,
    pub selected: std::collections::HashSet<String>,
    pub cursor_idx: usize,
    pub filter: String,
    pub status: Option<String>,
    pub last_seen_remote_seq: u64,
    pub active_is_remote: bool,
    pub remote_cursor_idx: usize,
    pub remote_path_input: String,
    pub last_synced_remote_cwd: String,
    pub mobile_show_remote: bool,
    pub modal: Option<SftpModalAction>,
}

pub fn resolve_initial_local_dir(saved: &str) -> std::path::PathBuf {
    let trimmed = saved.trim();
    if !trimmed.is_empty() {
        let p = std::path::PathBuf::from(trimmed);
        if p.is_dir() {
            return p;
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let p = std::path::PathBuf::from(home);
        if p.is_dir() {
            return p;
        }
    }
    #[cfg(target_os = "android")]
    {
        let p = crate::profile::app_data_dir();
        if p.is_dir() {
            return p;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"))
}

pub fn read_local_dir_entries(dir: &std::path::Path) -> Result<Vec<LocalFileEntry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("Ошибка чтения {}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = std::fs::symlink_metadata(&path).ok();
        let is_symlink = meta.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false);
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or_else(|| path.is_dir());
        #[cfg(unix)]
        let perm = {
            use std::os::unix::fs::MetadataExt;
            meta.as_ref().map(|m| m.mode())
        };
        #[cfg(not(unix))]
        let perm = None;
        let size = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        out.push(LocalFileEntry {
            name,
            path,
            is_dir,
            is_symlink,
            perm,
            size,
            mtime,
        });
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

// === START: [2026-12-18] Единые функции настройки столбцов и сортировки SFTP ===
pub(super) fn render_columns_menu(
    ui: &mut egui::Ui,
    cols: &mut crate::profile::SftpColumnsConfig,
) -> bool {
    let mut changed = false;
    ui.menu_button("⚙ Столбцы", |ui| {
        changed |= ui.checkbox(&mut cols.show_size, "Размер").changed();
        changed |= ui
            .checkbox(&mut cols.show_modified, "Дата изменения")
            .changed();
        changed |= ui
            .checkbox(&mut cols.show_permissions, "Права доступа")
            .changed();
    });
    changed
}

pub(super) fn render_sortable_header(
    ui: &mut egui::Ui,
    label: &str,
    field: crate::profile::SftpSortField,
    cols: &mut crate::profile::SftpColumnsConfig,
) -> bool {
    let active = cols.sort_field == field;
    let arrow = if active {
        if cols.sort_ascending { " ▲" } else { " ▼" }
    } else {
        ""
    };
    let text = if active {
        RichText::new(format!("{label}{arrow}"))
            .strong()
            .color(Color32::from_rgb(96, 165, 250))
    } else {
        RichText::new(label)
            .strong()
            .color(Color32::from_rgb(160, 170, 185))
    };
    if ui.add(egui::Button::selectable(false, text)).clicked() {
        if active {
            cols.sort_ascending = !cols.sort_ascending;
        } else {
            cols.sort_field = field;
            cols.sort_ascending = true;
        }
        return true;
    }
    false
}

pub(super) fn render_sftp_grid_headers(
    ui: &mut egui::Ui,
    cols: &mut crate::profile::SftpColumnsConfig,
    allow_permissions: bool,
) -> bool {
    let mut changed = false;
    ui.label("");
    changed |= render_sortable_header(ui, "Имя", crate::profile::SftpSortField::Name, cols);
    if cols.show_size {
        changed |= render_sortable_header(ui, "Размер", crate::profile::SftpSortField::Size, cols);
    }
    if cols.show_modified {
        changed |= render_sortable_header(
            ui,
            "Изменён",
            crate::profile::SftpSortField::Modified,
            cols,
        );
    }
    if allow_permissions && cols.show_permissions {
        changed |= render_sortable_header(
            ui,
            "Права",
            crate::profile::SftpSortField::Permissions,
            cols,
        );
    }
    ui.end_row();
    changed
}

pub(super) fn sort_remote_entries(
    entries: &mut [RemoteFileEntry],
    cols: &crate::profile::SftpColumnsConfig,
) {
    use crate::profile::SftpSortField;
    entries.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let ord = match cols.sort_field {
                SftpSortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SftpSortField::Size => a.size.cmp(&b.size),
                SftpSortField::Modified => a.mtime.cmp(&b.mtime),
                SftpSortField::Permissions => a.perm.cmp(&b.perm),
            };
            let directed = if cols.sort_ascending { ord } else { ord.reverse() };
            directed.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        })
    });
}

pub(super) fn sort_local_entries(
    entries: &mut [LocalFileEntry],
    cols: &crate::profile::SftpColumnsConfig,
) {
    use crate::profile::SftpSortField;
    entries.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let ord = match cols.sort_field {
                SftpSortField::Name | SftpSortField::Permissions => {
                    a.name.to_lowercase().cmp(&b.name.to_lowercase())
                }
                SftpSortField::Size => a.size.cmp(&b.size),
                SftpSortField::Modified => a.mtime.cmp(&b.mtime),
            };
            let directed = if cols.sort_ascending { ord } else { ord.reverse() };
            directed.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        })
    });
}
// === END: [2026-12-18] Единые функции настройки столбцов и сортировки SFTP ===

impl LocalSftpPaneState {
    pub fn ensure_initialized(&mut self, saved_dir: &str) {
        if self.initialized {
            return;
        }
        self.cwd = resolve_initial_local_dir(saved_dir);
        self.path_input = self.cwd.to_string_lossy().to_string();
        self.active_is_remote = true;
        self.mobile_show_remote = true;
        self.refresh();
        self.initialized = true;
    }

    pub fn refresh(&mut self) {
        match read_local_dir_entries(&self.cwd) {
            Ok(list) => {
                self.entries = list;
                self.status = Some(format!("Локально: {} эл.", self.entries.len()));
            }
            Err(e) => {
                self.status = Some(e);
            }
        }
    }

    pub fn navigate_to(&mut self, dir: std::path::PathBuf) -> Option<String> {
        if !dir.is_dir() {
            self.status = Some(format!("Каталог не найден: {}", dir.display()));
            return None;
        }
        self.cwd = dir;
        self.path_input = self.cwd.to_string_lossy().to_string();
        self.selected.clear();
        self.cursor_idx = 0;
        self.refresh();
        Some(self.path_input.clone())
    }
}

impl SshApp {
    pub(super) fn is_dual_pane_sftp_active(&self) -> bool {
        if self.profile_store.sftp_view_mode != crate::profile::SftpViewMode::DualPane {
            return false;
        }
        self.tabs
            .get(self.active_tab_index)
            .and_then(|t| t.active_session())
            .map(|s| s.is_ssh() && s.sftp_open)
            .unwrap_or(false)
    }

    pub(super) fn render_dual_pane_sftp(
        &mut self,
        ui: &mut egui::Ui,
        palette: &crate::terminal::ThemePalette,
    ) {
        self.sftp_local_pane
            .ensure_initialized(&self.profile_store.last_local_file_dir);

        let Some(tab) = self.tabs.get_mut(self.active_tab_index) else {
            return;
        };
        let Some(session) = tab.active_session_mut() else {
            return;
        };
        if !session.sftp_open {
            return;
        }

        let (remote_cwd, remote_files, remote_loading, remote_status, progress, ops_seq) = {
            let st = session.sftp_state.lock().unwrap();
            (
                st.cwd.clone(),
                std::sync::Arc::clone(&st.files),
                st.loading,
                st.status.clone(),
                st.progress.clone(),
                st.completed_ops_seq,
            )
        };

        if ops_seq != self.sftp_local_pane.last_seen_remote_seq {
            self.sftp_local_pane.last_seen_remote_seq = ops_seq;
            self.sftp_local_pane.refresh();
        }
        if remote_cwd != self.sftp_local_pane.last_synced_remote_cwd {
            self.sftp_local_pane.last_synced_remote_cwd = remote_cwd.clone();
            self.sftp_local_pane.remote_path_input = remote_cwd.clone();
            self.sftp_local_pane.remote_cursor_idx = 0;
            self.sftp_selected.clear();
        }

        let mut local_nav_to: Option<std::path::PathBuf> = None;
        let mut remote_nav_to: Option<String> = None;
        let mut do_sync_cwd = false;
        let mut do_close = false;
        let mut do_switch_drawer = false;
        let mut do_copy_f5 = false;
        let mut do_rename_f6 = false;
        let mut do_mkdir_f7 = false;
        let mut do_delete_f8 = false;

        // Верхняя шапка двухпанельного менеджера
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("📂 Файловый менеджер (Локально ⇄ SFTP)")
                    .strong()
                    .color(Color32::from_rgb(96, 165, 250)),
            );
            if remote_loading {
                ui.spinner();
            }
            if let Some(st_msg) = &remote_status {
                ui.label(
                    RichText::new(st_msg)
                        .small()
                        .color(Color32::from_rgb(250, 204, 21)),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("× Закрыть (Esc)").clicked() {
                    do_close = true;
                }
                if ui
                    .button("⇥ Боковая панель")
                    .on_hover_text("Переключиться в компактную боковую панель")
                    .clicked()
                {
                    do_switch_drawer = true;
                }
                if ui
                    .button("🎯 В каталог терминала")
                    .on_hover_text("Синхронизировать правую панель с CWD терминала")
                    .clicked()
                {
                    do_sync_cwd = true;
                }
                if render_columns_menu(ui, &mut self.profile_store.sftp_columns) {
                    let _ = self.profile_store.save();
                }
            });
        });

        if progress.active {
            let frac = if progress.total_bytes > 0 {
                (progress.done_bytes as f32 / progress.total_bytes as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let text = format!(
                "{}  {:.1}%  ({} / {})  {:.2} MB/s",
                progress.label,
                frac * 100.0,
                format_size(progress.done_bytes),
                format_size(progress.total_bytes),
                progress.speed_mb_s
            );
            ui.add(egui::ProgressBar::new(frac).text(text).animate(true));
        }

        ui.separator();

        // Отфильтрованные списки для навигации и отображения
        let local_q = self.sftp_local_pane.filter.trim().to_lowercase();
        let mut local_visible: Vec<LocalFileEntry> = self
            .sftp_local_pane
            .entries
            .iter()
            .filter(|e| local_q.is_empty() || e.name.to_lowercase().contains(&local_q))
            .cloned()
            .collect();
        sort_local_entries(&mut local_visible, &self.profile_store.sftp_columns);

        let remote_q = self.sftp_filter.trim().to_lowercase();
        let mut remote_visible: Vec<RemoteFileEntry> = remote_files
            .iter()
            .filter(|e| {
                e.name != "."
                    && e.name != ".."
                    && (remote_q.is_empty() || e.name.to_lowercase().contains(&remote_q))
            })
            .cloned()
            .collect();
        sort_remote_entries(&mut remote_visible, &self.profile_store.sftp_columns);

        // Удерживаем фокус Tab внутри SFTP-менеджера (если пользователь не редактирует путь/фильтр)
        let sftp_focus_id = egui::Id::unique("sftp_dual_pane_focus");
        let text_focused = ui.ctx().text_edit_focused();
        if self.sftp_local_pane.modal.is_none() && !text_focused {
            ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
        }
        if self.sftp_local_pane.modal.is_none() && !text_focused {
            ui.input(|i| {
                if i.key_pressed(Key::Tab) {
                    self.sftp_local_pane.active_is_remote = !self.sftp_local_pane.active_is_remote;
                    self.sftp_local_pane.mobile_show_remote =
                        self.sftp_local_pane.active_is_remote;
                }
                if i.key_pressed(Key::Escape) || i.key_pressed(Key::F10) {
                    do_close = true;
                }
                if i.key_pressed(Key::F5) {
                    do_copy_f5 = true;
                }
                if i.key_pressed(Key::F6) {
                    do_rename_f6 = true;
                }
                if i.key_pressed(Key::F7) {
                    do_mkdir_f7 = true;
                }
                if i.key_pressed(Key::F8) || i.key_pressed(Key::Delete) {
                    do_delete_f8 = true;
                }
                let is_rem = self.sftp_local_pane.active_is_remote;
                let total = if is_rem {
                    remote_visible.len() + 1
                } else {
                    local_visible.len() + 1
                };
                if total > 0 {
                    let cur = if is_rem {
                        &mut self.sftp_local_pane.remote_cursor_idx
                    } else {
                        &mut self.sftp_local_pane.cursor_idx
                    };
                    if *cur >= total {
                        *cur = total - 1;
                    }
                    if i.key_pressed(Key::ArrowDown) {
                        *cur = (*cur + 1).min(total - 1);
                    }
                    if i.key_pressed(Key::ArrowUp) {
                        *cur = cur.saturating_sub(1);
                    }
                    if i.key_pressed(Key::Space) || i.key_pressed(Key::Insert) {
                        let idx = *cur;
                        if idx > 0 {
                            if is_rem {
                                if let Some(entry) = remote_visible.get(idx - 1) {
                                    if !self.sftp_selected.remove(&entry.name) {
                                        self.sftp_selected.insert(entry.name.clone());
                                    }
                                }
                            } else if let Some(entry) = local_visible.get(idx - 1) {
                                if !self.sftp_local_pane.selected.remove(&entry.name) {
                                    self.sftp_local_pane.selected.insert(entry.name.clone());
                                }
                            }
                        }
                        if idx + 1 < total {
                            *cur = idx + 1;
                        }
                    }
                    if i.key_pressed(Key::Backspace) {
                        if is_rem {
                            let parent = std::path::Path::new(&remote_cwd)
                                .parent()
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_else(|| "/".to_string());
                            remote_nav_to = Some(parent);
                        } else if let Some(parent) = self.sftp_local_pane.cwd.parent() {
                            local_nav_to = Some(parent.to_path_buf());
                        }
                    }
                    if i.key_pressed(Key::Enter) {
                        let idx = *cur;
                        if idx == 0 {
                            if is_rem {
                                let parent = std::path::Path::new(&remote_cwd)
                                    .parent()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "/".to_string());
                                remote_nav_to = Some(parent);
                            } else if let Some(parent) = self.sftp_local_pane.cwd.parent() {
                                local_nav_to = Some(parent.to_path_buf());
                            }
                        } else if is_rem {
                            if let Some(entry) = remote_visible.get(idx - 1) {
                                if entry.is_dir {
                                    remote_nav_to = Some(join_remote_path(&remote_cwd, &entry.name));
                                }
                            }
                        } else if let Some(entry) = local_visible.get(idx - 1) {
                            if entry.is_dir {
                                local_nav_to = Some(entry.path.clone());
                            }
                        }
                    }
                }
            });
        }

        let compact = ui.available_width() < 620.0;
        let pane_h = (ui.available_height() - 44.0).max(160.0);

        if compact {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(
                        !self.sftp_local_pane.mobile_show_remote,
                        "📱 Локально",
                    )
                    .clicked()
                {
                    self.sftp_local_pane.mobile_show_remote = false;
                    self.sftp_local_pane.active_is_remote = false;
                }
                if ui
                    .selectable_label(self.sftp_local_pane.mobile_show_remote, "🌐 Сервер")
                    .clicked()
                {
                    self.sftp_local_pane.mobile_show_remote = true;
                    self.sftp_local_pane.active_is_remote = true;
                }
            });
        }

        let mut cols_cfg = self.profile_store.sftp_columns.clone();
        let mut cols_dirty = false;
        let render_local = |ui: &mut egui::Ui,
                            pane: &mut LocalSftpPaneState,
                            cols_cfg: &mut crate::profile::SftpColumnsConfig,
                            cols_dirty: &mut bool,
                            local_nav_to: &mut Option<std::path::PathBuf>| {
            let active = !pane.active_is_remote;
            let border = if active {
                Color32::from_rgb(59, 130, 246)
            } else {
                Color32::from_rgb(42, 48, 62)
            };
            egui::Frame::NONE
                .fill(palette.bg)
                .stroke(egui::Stroke::new(1.5, border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_height(pane_h - 12.0);
                    ui.label(
                        RichText::new("💻 Локально")
                            .strong()
                            .color(Color32::from_rgb(130, 225, 165)),
                    );
                    let addr = super::ui_kit::compact_address_bar(
                        ui,
                        "dual_sftp_local_path",
                        &mut pane.path_input,
                    );
                    if addr.go_up {
                        pane.active_is_remote = false;
                        if let Some(p) = pane.cwd.parent() {
                            *local_nav_to = Some(p.to_path_buf());
                        }
                    }
                    if addr.refresh {
                        pane.active_is_remote = false;
                        pane.refresh();
                    }
                    if let Some(p) = addr.submitted_path {
                        pane.active_is_remote = false;
                        *local_nav_to = Some(std::path::PathBuf::from(p));
                        ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut pane.filter)
                            .desired_width(f32::INFINITY)
                            .hint_text("🔍 Фильтр локально…"),
                    );
                    ui.separator();
                    let list_h = (pane_h - 110.0).max(90.0);
                    let mut cols_changed_local = false;
                    let local_num_cols = 2
                        + usize::from(cols_cfg.show_size)
                        + usize::from(cols_cfg.show_modified);
                    let mut local_cols_mut = cols_cfg.clone();
                    let name_col_w = compute_name_column_budget(
                        ui.available_width(),
                        24.0,
                        cols_cfg,
                        false,
                    );
                    egui::ScrollArea::both()
                        .id_salt("dual_sftp_local_scroll")
                        .max_height(list_h)
                        .show(ui, |ui| {
                            egui::Grid::new("dual_sftp_local_grid")
                                .num_columns(local_num_cols)
                                .min_col_width(18.0)
                                .spacing([8.0, 3.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    cols_changed_local |=
                                        render_sftp_grid_headers(ui, &mut local_cols_mut, false);
                                    ui.label("");
                                    let is_cur_up = active && pane.cursor_idx == 0;
                                    let up_resp = ui.add_sized(
                                        eframe::egui::Vec2::new(name_col_w, 20.0),
                                        egui::Button::selectable(is_cur_up, "📁 ..").truncate(),
                                    );
                                    if up_resp.clicked() {
                                        pane.active_is_remote = false;
                                        pane.cursor_idx = 0;
                                        ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                                    }
                                    if up_resp.double_clicked() {
                                        pane.active_is_remote = false;
                                        if let Some(p) = pane.cwd.parent() {
                                            *local_nav_to = Some(p.to_path_buf());
                                        }
                                    }
                                    if cols_cfg.show_size {
                                        ui.label("");
                                    }
                                    if cols_cfg.show_modified {
                                        ui.label("");
                                    }
                                    ui.end_row();
                                    for (idx, entry) in local_visible.iter().enumerate() {
                                        let row_idx = idx + 1;
                                        let is_cur = active && pane.cursor_idx == row_idx;
                                        let mut checked = pane.selected.contains(&entry.name);
                                        if ui.checkbox(&mut checked, "").changed() {
                                            pane.active_is_remote = false;
                                            if checked {
                                                pane.selected.insert(entry.name.clone());
                                            } else {
                                                pane.selected.remove(&entry.name);
                                            }
                                            ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                                        }
                                        let (icon, name_color) = classify_file_visual(
                                            &entry.name,
                                            entry.is_dir,
                                            entry.is_symlink,
                                            entry.perm,
                                        );
                                        let resp = ui
                                            .allocate_ui_with_layout(
                                                eframe::egui::Vec2::new(name_col_w, 20.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.set_max_width(name_col_w);
                                                    ui.add(
                                                        egui::Button::selectable(
                                                            is_cur,
                                                            RichText::new(format!(
                                                                "{icon} {}",
                                                                entry.name
                                                            ))
                                                            .color(name_color),
                                                        )
                                                        .truncate(),
                                                    )
                                                },
                                            )
                                            .inner
                                            .on_hover_text(&entry.name);
                                        if resp.clicked() {
                                            pane.active_is_remote = false;
                                            pane.cursor_idx = row_idx;
                                            ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                                        }
                                        if resp.double_clicked() && entry.is_dir {
                                            *local_nav_to = Some(entry.path.clone());
                                        }
                                        if cols_cfg.show_size {
                                            ui.label(
                                                RichText::new(if entry.is_dir {
                                                    "—".to_string()
                                                } else {
                                                    format_size(entry.size)
                                                })
                                                .color(Color32::from_rgb(185, 195, 210)),
                                            );
                                        }
                                        if cols_cfg.show_modified {
                                            ui.label(
                                                RichText::new(format_mtime(
                                                    entry.mtime.map(|t| t.max(0) as u64),
                                                ))
                                                .color(Color32::from_rgb(160, 170, 185)),
                                            );
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                    if cols_changed_local {
                        *cols_cfg = local_cols_mut;
                        *cols_dirty = true;
                    }
                });
        };

        let render_remote = |ui: &mut egui::Ui,
                             pane: &mut LocalSftpPaneState,
                             sftp_selected: &mut std::collections::HashSet<String>,
                             sftp_filter: &mut String,
                             cols_cfg_mut: &mut crate::profile::SftpColumnsConfig,
                             cols_dirty: &mut bool,
                             remote_nav_to: &mut Option<String>| {
            let cols_cfg = cols_cfg_mut.clone();
            let active = pane.active_is_remote;
            let border = if active {
                Color32::from_rgb(59, 130, 246)
            } else {
                Color32::from_rgb(42, 48, 62)
            };
            egui::Frame::NONE
                .fill(palette.bg)
                .stroke(egui::Stroke::new(1.5, border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_height(pane_h - 12.0);
                    ui.label(
                        RichText::new("🌐 Сервер (SFTP)")
                            .strong()
                            .color(Color32::from_rgb(96, 165, 250)),
                    );
                    let addr = super::ui_kit::compact_address_bar(
                        ui,
                        "dual_sftp_remote_path",
                        &mut pane.remote_path_input,
                    );
                    if addr.go_up {
                        pane.active_is_remote = true;
                        let parent = std::path::Path::new(&remote_cwd)
                            .parent()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| "/".to_string());
                        *remote_nav_to = Some(parent);
                    }
                    if addr.refresh {
                        pane.active_is_remote = true;
                        *remote_nav_to = Some(remote_cwd.clone());
                    }
                    if let Some(p) = addr.submitted_path {
                        pane.active_is_remote = true;
                        *remote_nav_to = Some(p);
                        ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                    }
                    ui.add(
                        egui::TextEdit::singleline(sftp_filter)
                            .desired_width(f32::INFINITY)
                            .hint_text("🔍 Фильтр на сервере…"),
                    );
                    ui.separator();
                    let list_h = (pane_h - 110.0).max(90.0);
                    let mut cols_changed_remote = false;
                    let remote_num_cols = 2
                        + usize::from(cols_cfg.show_size)
                        + usize::from(cols_cfg.show_modified)
                        + usize::from(cols_cfg.show_permissions);
                    let mut remote_cols_mut = cols_cfg.clone();
                    let name_col_w = compute_name_column_budget(
                        ui.available_width(),
                        24.0,
                        &cols_cfg,
                        true,
                    );
                    egui::ScrollArea::both()
                        .id_salt("dual_sftp_remote_scroll")
                        .max_height(list_h)
                        .show(ui, |ui| {
                            egui::Grid::new("dual_sftp_remote_grid")
                                .num_columns(remote_num_cols)
                                .min_col_width(18.0)
                                .spacing([8.0, 3.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    cols_changed_remote |=
                                        render_sftp_grid_headers(ui, &mut remote_cols_mut, true);
                                    ui.label("");
                                    let is_cur_up = active && pane.remote_cursor_idx == 0;
                                    let up_resp = ui.add_sized(
                                        eframe::egui::Vec2::new(name_col_w, 20.0),
                                        egui::Button::selectable(is_cur_up, "📁 ..").truncate(),
                                    );
                                    if up_resp.clicked() {
                                        pane.active_is_remote = true;
                                        pane.remote_cursor_idx = 0;
                                        ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                                    }
                                    if up_resp.double_clicked() {
                                        pane.active_is_remote = true;
                                        let parent = std::path::Path::new(&remote_cwd)
                                            .parent()
                                            .map(|p| p.to_string_lossy().to_string())
                                            .unwrap_or_else(|| "/".to_string());
                                        *remote_nav_to = Some(parent);
                                    }
                                    if cols_cfg.show_size {
                                        ui.label("");
                                    }
                                    if cols_cfg.show_modified {
                                        ui.label("");
                                    }
                                    if cols_cfg.show_permissions {
                                        ui.label("");
                                    }
                                    ui.end_row();
                                    for (idx, entry) in remote_visible.iter().enumerate() {
                                        let row_idx = idx + 1;
                                        let is_cur = active && pane.remote_cursor_idx == row_idx;
                                        let mut checked = sftp_selected.contains(&entry.name);
                                        if ui.checkbox(&mut checked, "").changed() {
                                            pane.active_is_remote = true;
                                            if checked {
                                                sftp_selected.insert(entry.name.clone());
                                            } else {
                                                sftp_selected.remove(&entry.name);
                                            }
                                            ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                                        }
                                        let (icon, name_color) = file_icon_and_color(entry);
                                        let resp = ui
                                            .allocate_ui_with_layout(
                                                eframe::egui::Vec2::new(name_col_w, 20.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.set_max_width(name_col_w);
                                                    ui.add(
                                                        egui::Button::selectable(
                                                            is_cur,
                                                            RichText::new(format!(
                                                                "{icon} {}",
                                                                entry.name
                                                            ))
                                                            .color(name_color),
                                                        )
                                                        .truncate(),
                                                    )
                                                },
                                            )
                                            .inner
                                            .on_hover_text(&entry.name);
                                        if resp.clicked() {
                                            pane.active_is_remote = true;
                                            pane.remote_cursor_idx = row_idx;
                                            ui.ctx().memory_mut(|m| super::lock_terminal_focus(m, sftp_focus_id));
                                        }
                                        if resp.double_clicked() && entry.is_dir {
                                            *remote_nav_to =
                                                Some(join_remote_path(&remote_cwd, &entry.name));
                                        }
                                        if cols_cfg.show_size {
                                            ui.label(
                                                RichText::new(if entry.is_dir {
                                                    "—".to_string()
                                                } else {
                                                    format_size(entry.size)
                                                })
                                                .color(Color32::from_rgb(185, 195, 210)),
                                            );
                                        }
                                        if cols_cfg.show_modified {
                                            ui.label(
                                                RichText::new(format_mtime(entry.mtime))
                                                    .color(Color32::from_rgb(160, 170, 185)),
                                            );
                                        }
                                        if cols_cfg.show_permissions {
                                            ui.label(
                                                RichText::new(format_perm(
                                                    entry.perm,
                                                    entry.is_dir,
                                                    entry.is_symlink,
                                                ))
                                                .monospace()
                                                .color(Color32::from_rgb(140, 150, 165)),
                                            );
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                    if cols_changed_remote {
                        *cols_cfg_mut = remote_cols_mut;
                        *cols_dirty = true;
                    }
                });
        };

        if compact {
            if self.sftp_local_pane.mobile_show_remote {
                render_remote(
                    ui,
                    &mut self.sftp_local_pane,
                    &mut self.sftp_selected,
                    &mut self.sftp_filter,
                    &mut cols_cfg,
                    &mut cols_dirty,
                    &mut remote_nav_to,
                );
            } else {
                render_local(
                    ui,
                    &mut self.sftp_local_pane,
                    &mut cols_cfg,
                    &mut cols_dirty,
                    &mut local_nav_to,
                );
            }
        } else {
            ui.columns(2, |cols| {
                render_local(
                    &mut cols[0],
                    &mut self.sftp_local_pane,
                    &mut cols_cfg,
                    &mut cols_dirty,
                    &mut local_nav_to,
                );
                render_remote(
                    &mut cols[1],
                    &mut self.sftp_local_pane,
                    &mut self.sftp_selected,
                    &mut self.sftp_filter,
                    &mut cols_cfg,
                    &mut cols_dirty,
                    &mut remote_nav_to,
                );
            });
        }
        if cols_dirty {
            self.profile_store.sftp_columns = cols_cfg;
            let _ = self.profile_store.save();
        }

        // Нижняя функциональная панель Far / Total Commander
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Tab Панель").clicked() {
                self.sftp_local_pane.active_is_remote = !self.sftp_local_pane.active_is_remote;
                self.sftp_local_pane.mobile_show_remote = self.sftp_local_pane.active_is_remote;
            }
            let copy_lbl = if self.sftp_local_pane.active_is_remote {
                "F5 Скачать ←"
            } else {
                "F5 Загрузить →"
            };
            if ui.button(copy_lbl).clicked() {
                do_copy_f5 = true;
            }
            if ui.button("F6 Переим.").clicked() {
                do_rename_f6 = true;
            }
            if ui.button("F7 Каталог").clicked() {
                do_mkdir_f7 = true;
            }
            if ui.button("F8 Удалить").clicked() {
                do_delete_f8 = true;
            }
            if ui.button("Esc Выход").clicked() {
                do_close = true;
            }
        });

        // Выполнение отложенных действий
        if let Some(dir) = local_nav_to {
            if let Some(saved_str) = self.sftp_local_pane.navigate_to(dir) {
                self.profile_store.last_local_file_dir = saved_str;
                let _ = self.profile_store.save();
            }
        }
        if let Some(path) = remote_nav_to {
            self.sftp_selected.clear();
            session.request_sftp_list(&path);
        }
        if do_sync_cwd {
            session.open_sftp_at_terminal_cwd();
        }
        if do_copy_f5 {
            if self.sftp_local_pane.active_is_remote {
                let mut items = Vec::new();
                for f in &remote_visible {
                    if self.sftp_selected.contains(&f.name) {
                        items.push((join_remote_path(&remote_cwd, &f.name), f.name.clone(), f.is_dir));
                    }
                }
                if items.is_empty() && self.sftp_local_pane.remote_cursor_idx > 0 {
                    if let Some(f) = remote_visible.get(self.sftp_local_pane.remote_cursor_idx - 1) {
                        items.push((join_remote_path(&remote_cwd, &f.name), f.name.clone(), f.is_dir));
                    }
                }
                if !items.is_empty() {
                    session.request_sftp_download_items(items, self.sftp_local_pane.cwd.clone());
                }
            } else {
                let mut paths = Vec::new();
                for f in &local_visible {
                    if self.sftp_local_pane.selected.contains(&f.name) {
                        paths.push(f.path.clone());
                    }
                }
                if paths.is_empty() && self.sftp_local_pane.cursor_idx > 0 {
                    if let Some(f) = local_visible.get(self.sftp_local_pane.cursor_idx - 1) {
                        paths.push(f.path.clone());
                    }
                }
                if !paths.is_empty() {
                    session.request_sftp_upload_items(paths, remote_cwd.clone());
                }
            }
        }
        if do_mkdir_f7 {
            self.sftp_local_pane.modal = Some(SftpModalAction::Mkdir {
                remote: self.sftp_local_pane.active_is_remote,
                name: String::new(),
            });
        }
        if do_rename_f6 {
            let is_rem = self.sftp_local_pane.active_is_remote;
            let target_name = if is_rem {
                self.sftp_selected
                    .iter()
                    .next()
                    .cloned()
                    .or_else(|| {
                        self.sftp_local_pane
                            .remote_cursor_idx
                            .checked_sub(1)
                            .and_then(|i| remote_visible.get(i))
                            .map(|e| e.name.clone())
                    })
            } else {
                self.sftp_local_pane
                    .selected
                    .iter()
                    .next()
                    .cloned()
                    .or_else(|| {
                        self.sftp_local_pane
                            .cursor_idx
                            .checked_sub(1)
                            .and_then(|i| local_visible.get(i))
                            .map(|e| e.name.clone())
                    })
            };
            if let Some(old_name) = target_name {
                self.sftp_local_pane.modal = Some(SftpModalAction::Rename {
                    remote: is_rem,
                    new_name: old_name.clone(),
                    old_name,
                });
            }
        }
        if do_delete_f8 {
            let is_rem = self.sftp_local_pane.active_is_remote;
            let mut items: Vec<(String, bool)> = Vec::new();
            if is_rem {
                for f in &remote_visible {
                    if self.sftp_selected.contains(&f.name) {
                        items.push((f.name.clone(), f.is_dir));
                    }
                }
                if items.is_empty() && self.sftp_local_pane.remote_cursor_idx > 0 {
                    if let Some(f) = remote_visible.get(self.sftp_local_pane.remote_cursor_idx - 1) {
                        items.push((f.name.clone(), f.is_dir));
                    }
                }
            } else {
                for f in &local_visible {
                    if self.sftp_local_pane.selected.contains(&f.name) {
                        items.push((f.name.clone(), f.is_dir));
                    }
                }
                if items.is_empty() && self.sftp_local_pane.cursor_idx > 0 {
                    if let Some(f) = local_visible.get(self.sftp_local_pane.cursor_idx - 1) {
                        items.push((f.name.clone(), f.is_dir));
                    }
                }
            }
            if !items.is_empty() {
                self.sftp_local_pane.modal = Some(SftpModalAction::ConfirmDelete {
                    remote: is_rem,
                    items,
                });
            }
        }
        if do_switch_drawer {
            self.profile_store.sftp_view_mode = crate::profile::SftpViewMode::SideDrawer;
            let _ = self.profile_store.save();
        }
        if do_close {
            session.sftp_open = false;
        }

        // Модальные окна Mkdir / Rename / ConfirmDelete
        if let Some(mut modal) = self.sftp_local_pane.modal.take() {
            let mut keep = true;
            let mut apply = false;
            let ctx = ui.ctx();
            match &mut modal {
                SftpModalAction::Mkdir { name, .. } => {
                    egui::Window::new("📁 Создать каталог")
                        .collapsible(false)
                        .resizable(false)
                        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                        .show(ctx, |ui| {
                            let ed = ui.add(
                                egui::TextEdit::singleline(name)
                                    .desired_width(240.0)
                                    .hint_text("Имя каталога"),
                            );
                            ed.request_focus();
                            if ui.input(|i| i.key_pressed(Key::Enter)) && !name.trim().is_empty() {
                                apply = true;
                                keep = false;
                            }
                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                keep = false;
                            }
                            ui.horizontal(|ui| {
                                if ui.button("Создать").clicked() && !name.trim().is_empty() {
                                    apply = true;
                                    keep = false;
                                }
                                if ui.button("Отмена").clicked() {
                                    keep = false;
                                }
                            });
                        });
                }
                SftpModalAction::Rename { old_name, new_name, .. } => {
                    egui::Window::new(format!("✏ Переименовать «{old_name}»"))
                        .collapsible(false)
                        .resizable(false)
                        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                        .show(ctx, |ui| {
                            let ed = ui.add(
                                egui::TextEdit::singleline(new_name).desired_width(240.0),
                            );
                            ed.request_focus();
                            if ui.input(|i| i.key_pressed(Key::Enter))
                                && !new_name.trim().is_empty()
                            {
                                apply = true;
                                keep = false;
                            }
                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                keep = false;
                            }
                            ui.horizontal(|ui| {
                                if ui.button("Сохранить").clicked() && !new_name.trim().is_empty() {
                                    apply = true;
                                    keep = false;
                                }
                                if ui.button("Отмена").clicked() {
                                    keep = false;
                                }
                            });
                        });
                }
                SftpModalAction::ConfirmDelete { items, .. } => {
                    egui::Window::new("🗑 Подтверждение удаления")
                        .collapsible(false)
                        .resizable(false)
                        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                        .show(ctx, |ui| {
                            ui.label(format!("Удалить выбранные элементы ({} шт.)?", items.len()));
                            if ui.input(|i| i.key_pressed(Key::Enter)) {
                                apply = true;
                                keep = false;
                            }
                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                keep = false;
                            }
                            ui.horizontal(|ui| {
                                if ui
                                    .button(
                                        RichText::new("Удалить")
                                            .color(Color32::from_rgb(248, 113, 113)),
                                    )
                                    .clicked()
                                {
                                    apply = true;
                                    keep = false;
                                }
                                if ui.button("Отмена").clicked() {
                                    keep = false;
                                }
                            });
                        });
                }
            }
            if apply {
                match &modal {
                    SftpModalAction::Mkdir { remote, name } => {
                        let clean = name.trim();
                        if *remote {
                            session.request_sftp_mkdir(&join_remote_path(&remote_cwd, clean));
                        } else {
                            let _ = std::fs::create_dir_all(self.sftp_local_pane.cwd.join(clean));
                            self.sftp_local_pane.refresh();
                        }
                    }
                    SftpModalAction::Rename {
                        remote,
                        old_name,
                        new_name,
                    } => {
                        let clean = new_name.trim();
                        if *remote {
                            let from = std::path::PathBuf::from(join_remote_path(&remote_cwd, old_name));
                            let to = std::path::PathBuf::from(join_remote_path(&remote_cwd, clean));
                            session.request_sftp_rename(from, to);
                        } else {
                            let from = self.sftp_local_pane.cwd.join(old_name);
                            let to = self.sftp_local_pane.cwd.join(clean);
                            let _ = std::fs::rename(from, to);
                            self.sftp_local_pane.refresh();
                        }
                    }
                    SftpModalAction::ConfirmDelete { remote, items } => {
                        if *remote {
                            let req_items: Vec<(std::path::PathBuf, bool)> = items
                                .iter()
                                .map(|(n, is_dir)| {
                                    (
                                        std::path::PathBuf::from(join_remote_path(&remote_cwd, n)),
                                        *is_dir,
                                    )
                                })
                                .collect();
                            session.request_sftp_delete(req_items);
                            self.sftp_selected.clear();
                        } else {
                            for (n, is_dir) in items {
                                let p = self.sftp_local_pane.cwd.join(n);
                                if *is_dir {
                                    let _ = std::fs::remove_dir_all(p);
                                } else {
                                    let _ = std::fs::remove_file(p);
                                }
                            }
                            self.sftp_local_pane.selected.clear();
                            self.sftp_local_pane.refresh();
                        }
                    }
                }
            }
            if keep {
                self.sftp_local_pane.modal = Some(modal);
            }
        }
    }
}

#[cfg(test)]
mod dual_pane_tests {
    use super::*;

    #[test]
    fn resolve_initial_local_dir_prefers_existing_saved_dir_and_falls_back() {
        let tmp = std::env::temp_dir();
        assert_eq!(
            resolve_initial_local_dir(&tmp.to_string_lossy()),
            tmp
        );
        let missing = tmp.join("non_existent_remote_shell_dir_99999");
        assert_ne!(
            resolve_initial_local_dir(&missing.to_string_lossy()),
            missing
        );
    }

    #[test]
    fn local_pane_reads_creates_and_navigates_temp_dir() {
        let base = std::env::temp_dir().join(format!(
            "rshell_dual_pane_test_{}",
            chrono::Local::now().timestamp_millis()
        ));
        let _ = std::fs::create_dir_all(&base);
        let sub = base.join("sub_dir");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(base.join("a.txt"), b"hello").unwrap();

        let mut pane = LocalSftpPaneState::default();
        pane.ensure_initialized(&base.to_string_lossy());
        assert_eq!(pane.cwd, base);
        assert!(pane.entries.iter().any(|e| e.name == "sub_dir" && e.is_dir));
        assert!(pane.entries.iter().any(|e| e.name == "a.txt" && !e.is_dir));

        let saved = pane.navigate_to(sub.clone());
        assert_eq!(saved.as_deref(), Some(sub.to_string_lossy().as_ref()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sort_local_entries_respects_columns_and_keeps_dirs_first() {
        use crate::profile::{SftpColumnsConfig, SftpSortField};
        let mut list = vec![
            LocalFileEntry {
                name: "b.txt".into(),
                path: std::path::PathBuf::from("b.txt"),
                is_dir: false,
                is_symlink: false,
                perm: None,
                size: 100,
                mtime: Some(10),
            },
            LocalFileEntry {
                name: "a.txt".into(),
                path: std::path::PathBuf::from("a.txt"),
                is_dir: false,
                is_symlink: false,
                perm: None,
                size: 500,
                mtime: Some(5),
            },
            LocalFileEntry {
                name: "z_dir".into(),
                path: std::path::PathBuf::from("z_dir"),
                is_dir: true,
                is_symlink: false,
                perm: None,
                size: 0,
                mtime: Some(1),
            },
        ];
        let cols = SftpColumnsConfig {
            sort_field: SftpSortField::Size,
            sort_ascending: false,
            ..Default::default()
        };
        sort_local_entries(&mut list, &cols);
        assert_eq!(list[0].name, "z_dir");
        assert_eq!(list[1].name, "a.txt");
        assert_eq!(list[2].name, "b.txt");
    }

    #[test]
    fn compute_name_column_budget_expands_when_columns_hidden() {
        use crate::profile::SftpColumnsConfig;
        let all_on = SftpColumnsConfig {
            show_size: true,
            show_modified: true,
            show_permissions: true,
            ..Default::default()
        };
        let only_name = SftpColumnsConfig {
            show_size: false,
            show_modified: false,
            show_permissions: false,
            ..Default::default()
        };
        let w_all = compute_name_column_budget(500.0, 24.0, &all_on, true);
        let w_only = compute_name_column_budget(500.0, 24.0, &only_name, true);
        assert!(w_only > w_all + 200.0);
        assert!(w_all >= 72.0);
    }
}
// === END: [2026-12-18] Двухпанельный файловый менеджер Far/TC (Локально <-> SFTP) ===
