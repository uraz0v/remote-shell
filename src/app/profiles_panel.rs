// === START: [2026-12-18] Левая боковая панель профилей с деревом папок (mRemoteNG-style) ===
use super::SshApp;
use crate::profile::{normalize_folder_path, search_profiles_hierarchical, Profile, ProtocolKind};
use crate::terminal::ThemePalette;
use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderModalMode {
    Create { parent: String },
    Rename { old_path: String },
}

enum SidebarAction {
    Connect(Profile),
    SplitRight(Profile),
    SplitDown(Profile),
    Edit(Profile),
    Duplicate(Profile),
    MoveToFolder(String, String),
    DeleteProfile(String),
    NewProfileInFolder(String),
    NewSubfolder(String),
    ConnectAllInFolder(String),
    ConnectAllInFolderSplit(String),
    RenameFolder(String),
    DeleteFolderKeepProfiles(String),
    DeleteFolderWithProfiles(String),
}

#[derive(Default)]
struct FolderTreeNode {
    full_path: String,
    name: String,
    children: BTreeMap<String, FolderTreeNode>,
    profiles: Vec<Profile>,
}

fn build_folder_tree(folders: &[String], profiles: &[Profile]) -> FolderTreeNode {
    let mut root = FolderTreeNode::default();
    for raw_folder in folders {
        let norm = normalize_folder_path(raw_folder);
        if norm.is_empty() {
            continue;
        }
        let mut cur = &mut root;
        let mut acc = String::new();
        for seg in norm.split('/') {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            cur = cur
                .children
                .entry(seg.to_string())
                .or_insert_with(|| FolderTreeNode {
                    full_path: acc.clone(),
                    name: seg.to_string(),
                    ..Default::default()
                });
        }
    }
    for prof in profiles {
        let norm = normalize_folder_path(&prof.folder_path);
        if norm.is_empty() {
            root.profiles.push(prof.clone());
            continue;
        }
        let mut cur = &mut root;
        let mut acc = String::new();
        for seg in norm.split('/') {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            cur = cur
                .children
                .entry(seg.to_string())
                .or_insert_with(|| FolderTreeNode {
                    full_path: acc.clone(),
                    name: seg.to_string(),
                    ..Default::default()
                });
        }
        cur.profiles.push(prof.clone());
    }
    sort_tree_profiles(&mut root);
    root
}

fn sort_tree_profiles(node: &mut FolderTreeNode) {
    node.profiles.sort_by_key(|a| a.name.to_lowercase());
    for child in node.children.values_mut() {
        sort_tree_profiles(child);
    }
}

fn render_profile_row(
    ui: &mut egui::Ui,
    prof: &Profile,
    selected_id: &mut Option<String>,
    all_folders: &[String],
    is_touch: bool,
    actions: &mut Vec<SidebarAction>,
) {
    let is_sel = selected_id.as_deref() == Some(prof.id.as_str());
    let (icon, icon_col) = if prof.protocol == ProtocolKind::Rdp {
        (super::ui_kit::UiIcon::RdpMonitor, Color32::from_rgb(96, 165, 250))
    } else {
        (super::ui_kit::UiIcon::SshTerminal, Color32::from_rgb(52, 211, 153))
    };
    let text_col = if is_sel {
        Color32::WHITE
    } else {
        Color32::from_rgb(203, 213, 225)
    };
    let row_sense = if is_touch {
        Sense::click()
    } else {
        Sense::click_and_drag()
    };
    let resp = super::ui_kit::icon_label_button(
        ui,
        icon,
        icon_col,
        &prof.name,
        is_sel,
        text_col,
        row_sense,
    )
    .on_hover_text(format!("{}@{}:{}", prof.username, prof.host, prof.port));

    if !is_touch {
        resp.dnd_set_drag_payload(prof.id.clone());
    }

    if resp.clicked() {
        *selected_id = Some(prof.id.clone());
    }
    if resp.double_clicked() {
        actions.push(SidebarAction::Connect(prof.clone()));
    }
    resp.context_menu(|ui| {
        if ui.button("▶ Подключиться (новая вкладка)").clicked() {
            actions.push(SidebarAction::Connect(prof.clone()));
            ui.close();
        }
        if ui.button("▸ Разделить вправо").clicked() {
            actions.push(SidebarAction::SplitRight(prof.clone()));
            ui.close();
        }
        if ui.button("⊟ Разделить вниз").clicked() {
            actions.push(SidebarAction::SplitDown(prof.clone()));
            ui.close();
        }
        ui.separator();
        if ui.button("✏ Редактировать").clicked() {
            actions.push(SidebarAction::Edit(prof.clone()));
            ui.close();
        }
        if ui.button("📋 Дублировать").clicked() {
            actions.push(SidebarAction::Duplicate(prof.clone()));
            ui.close();
        }
        ui.menu_button("📁 Переместить в папку", |ui| {
            if ui
                .selectable_label(prof.folder_path.is_empty(), "(Корень)")
                .clicked()
            {
                actions.push(SidebarAction::MoveToFolder(prof.id.clone(), String::new()));
                ui.close();
            }
            for f in all_folders {
                if ui.selectable_label(prof.folder_path == *f, f).clicked() {
                    actions.push(SidebarAction::MoveToFolder(prof.id.clone(), f.clone()));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui
            .button(RichText::new("🗑 Удалить").color(Color32::from_rgb(248, 113, 113)))
            .clicked()
        {
            actions.push(SidebarAction::DeleteProfile(prof.id.clone()));
            ui.close();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_folder_node(
    ui: &mut egui::Ui,
    node: &FolderTreeNode,
    collapsed_set: &mut HashSet<String>,
    collapse_changed: &mut bool,
    force_expand: bool,
    selected_id: &mut Option<String>,
    all_folders: &[String],
    is_touch: bool,
    actions: &mut Vec<SidebarAction>,
) {
    for child in node.children.values() {
        let is_collapsed = !force_expand && collapsed_set.contains(&child.full_path);
        let arrow = if is_collapsed { "▸" } else { "▾" };
        let folder_icon = if is_collapsed { "📁" } else { "📂" };
        let resp = ui.add(
            egui::Button::selectable(
                false,
                RichText::new(format!("{arrow} {folder_icon} {}", child.name))
                    .color(Color32::from_rgb(250, 204, 21)),
            )
            .sense(Sense::click()),
        );

        if let Some(dragged_prof_id) = resp.dnd_release_payload::<String>() {
            actions.push(SidebarAction::MoveToFolder(
                (*dragged_prof_id).clone(),
                child.full_path.clone(),
            ));
        }

        if resp.clicked() && !force_expand {
            if is_collapsed {
                collapsed_set.remove(&child.full_path);
            } else {
                collapsed_set.insert(child.full_path.clone());
            }
            *collapse_changed = true;
        }

        resp.context_menu(|ui| {
            if ui.button("➕ Новый профиль здесь").clicked() {
                actions.push(SidebarAction::NewProfileInFolder(child.full_path.clone()));
                ui.close();
            }
            if ui.button("📁+ Новая подпапка").clicked() {
                actions.push(SidebarAction::NewSubfolder(child.full_path.clone()));
                ui.close();
            }
            if ui.button("⊞ Подключиться ко всем (сплит во вкладке)").clicked() {
                actions.push(SidebarAction::ConnectAllInFolderSplit(
                    child.full_path.clone(),
                ));
                ui.close();
            }
            if ui.button("▶ Открыть все в отдельных вкладках").clicked() {
                actions.push(SidebarAction::ConnectAllInFolder(child.full_path.clone()));
                ui.close();
            }
            ui.separator();
            if ui.button("✏ Переименовать папку").clicked() {
                actions.push(SidebarAction::RenameFolder(child.full_path.clone()));
                ui.close();
            }
            if ui.button("🗑 Удалить папку (профили вверх)").clicked() {
                actions.push(SidebarAction::DeleteFolderKeepProfiles(
                    child.full_path.clone(),
                ));
                ui.close();
            }
            if ui
                .button(
                    RichText::new("🗑 Удалить папку с профилями")
                        .color(Color32::from_rgb(248, 113, 113)),
                )
                .clicked()
            {
                actions.push(SidebarAction::DeleteFolderWithProfiles(
                    child.full_path.clone(),
                ));
                ui.close();
            }
        });

        if !is_collapsed {
            ui.indent(egui::Id::unique(("prof_folder_indent", &child.full_path)), |ui| {
                render_folder_node(
                    ui,
                    child,
                    collapsed_set,
                    collapse_changed,
                    force_expand,
                    selected_id,
                    all_folders,
                    is_touch,
                    actions,
                );
            });
        }
    }

    for prof in &node.profiles {
        render_profile_row(ui, prof, selected_id, all_folders, is_touch, actions);
    }
}

impl SshApp {
    pub(super) fn render_profiles_sidebar(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        if !self.profile_store.profiles_sidebar_open {
            return;
        }
        let ctx = ui.ctx().clone();
        let screen_w = ctx.content_rect().width();
        let max_w = if screen_w < 620.0 {
            (screen_w * 0.78).clamp(200.0, 320.0)
        } else {
            460.0
        };
        let default_w = self.profile_store.profiles_sidebar_width.clamp(190.0, max_w);

        let mut actions: Vec<SidebarAction> = Vec::new();
        let mut collapse_changed = false;
        let mut close_sidebar = false;
        let mut expand_all = false;
        let mut collapse_all = false;

        let panel_resp = egui::Panel::left("profiles_tree_sidebar")
            .resizable(true)
            .default_size(default_w)
            .min_size(180.0)
            .max_size(max_w)
            .frame(
                egui::Frame::NONE
                    .fill(palette.ui_bar_bg)
                    .inner_margin(egui::Margin {
                        left: 8,
                        right: 0,
                        top: 6,
                        bottom: 6,
                    })
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(32, 36, 46))),
            )
            .show(ui, |ui| {
                let is_touch = cfg!(target_os = "android") || ui.input(|i| i.any_touches());
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 0,
                        right: 8,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn_sz = Vec2::splat(26.0);
                        if super::ui_kit::toolbar_icon_button(
                            ui,
                            super::ui_kit::UiIcon::Close,
                            btn_sz,
                            false,
                            "Скрыть панель",
                        )
                        .clicked()
                        {
                            close_sidebar = true;
                        }
                        if super::ui_kit::toolbar_icon_button(
                            ui,
                            super::ui_kit::UiIcon::CollapseAll,
                            btn_sz,
                            false,
                            "Свернуть все папки",
                        )
                        .clicked()
                        {
                            collapse_all = true;
                        }
                        if super::ui_kit::toolbar_icon_button(
                            ui,
                            super::ui_kit::UiIcon::ExpandAll,
                            btn_sz,
                            false,
                            "Развернуть все папки",
                        )
                        .clicked()
                        {
                            expand_all = true;
                        }
                        if super::ui_kit::toolbar_icon_button(
                            ui,
                            super::ui_kit::UiIcon::FolderPlus,
                            btn_sz,
                            false,
                            "Новая папка",
                        )
                        .clicked()
                        {
                            actions.push(SidebarAction::NewSubfolder(String::new()));
                        }
                        if super::ui_kit::toolbar_icon_button(
                            ui,
                            super::ui_kit::UiIcon::Plus,
                            btn_sz,
                            false,
                            "Новый профиль",
                        )
                        .clicked()
                        {
                            let target_folder = self
                                .selected_sidebar_profile_id
                                .as_deref()
                                .and_then(|id| self.profile_store.profiles.iter().find(|p| p.id == id))
                                .map(|p| p.folder_path.clone())
                                .unwrap_or_default();
                            actions.push(SidebarAction::NewProfileInFolder(target_folder));
                        }
                            });
                        });

                        ui.add_space(4.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.profiles_sidebar_filter)
                                .desired_width(f32::INFINITY)
                                .hint_text("🔍 Фильтр (папка / имя / хост)…"),
                        );
                        ui.separator();
                    });

                let query = self.profiles_sidebar_filter.trim().to_string();
                let filtered_profiles: Vec<Profile> = if query.is_empty() {
                    self.profile_store.profiles.clone()
                } else {
                    search_profiles_hierarchical(&self.profile_store.profiles, &query)
                        .into_iter()
                        .map(|(p, _)| p.clone())
                        .collect()
                };
                let all_folders = self.profile_store.all_folder_paths();
                let tree = if query.is_empty() {
                    build_folder_tree(&all_folders, &filtered_profiles)
                } else {
                    build_folder_tree(&[], &filtered_profiles)
                };
                let mut collapsed_set: HashSet<String> = self
                    .profile_store
                    .collapsed_profile_folders
                    .iter()
                    .cloned()
                    .collect();

                // Нижняя секция «Конфигурация» закреплена через Panel::bottom до ScrollArea, чтобы не уходить за экран на Android
                if let Some(sel_id) = self.selected_sidebar_profile_id.as_deref() {
                    if let Some(prof) = self
                        .profile_store
                        .profiles
                        .iter()
                        .find(|p| p.id == sel_id)
                        .cloned()
                    {
                        egui::Panel::bottom("profiles_selected_inspector")
                            .frame(
                                egui::Frame::NONE
                                    .fill(palette.ui_bar_bg)
                                    .inner_margin(egui::Margin {
                                        left: 0,
                                        right: 8,
                                        top: 4,
                                        bottom: 2,
                                    }),
                            )
                            .show(ui, |ui| {
                                ui.separator();
                                egui::Frame::NONE
                                    .fill(Color32::from_rgb(20, 24, 33))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.label(
                                            RichText::new(&prof.name).strong().color(Color32::WHITE),
                                        );
                                        if !prof.folder_path.is_empty() {
                                            ui.label(
                                                RichText::new(format!(
                                                    "📁 {}",
                                                    prof.folder_path.replace('/', " › ")
                                                ))
                                                .small()
                                                .color(Color32::from_rgb(148, 163, 184)),
                                            );
                                        }
                                        ui.label(
                                            RichText::new(format!(
                                                "{}@{}:{}",
                                                prof.username, prof.host, prof.port
                                            ))
                                            .monospace()
                                            .small()
                                            .color(Color32::from_rgb(125, 211, 252)),
                                        );
                                        ui.add_space(4.0);
                                        let gap = ui.spacing().item_spacing.x;
                                        let btn_w = ((ui.available_width() - gap) * 0.5).max(52.0);
                                        ui.horizontal_wrapped(|ui| {
                                            if ui
                                                .add_sized(
                                                    Vec2::new(btn_w, 26.0),
                                                    egui::Button::new("▶ Подкл."),
                                                )
                                                .clicked()
                                            {
                                                actions.push(SidebarAction::Connect(prof.clone()));
                                            }
                                            if ui
                                                .add_sized(
                                                    Vec2::new(btn_w, 26.0),
                                                    egui::Button::new("✏ Изм."),
                                                )
                                                .clicked()
                                            {
                                                actions.push(SidebarAction::Edit(prof.clone()));
                                            }
                                        });
                                    });
                            });
                    }
                }

                egui::ScrollArea::vertical()
                    .id_salt("profiles_sidebar_tree_scroll")
                    .auto_shrink([false, false])
                    .max_height(ui.available_height().max(80.0))
                    .show(ui, |ui| {
// === START: [2026-12-19] Отдельная векторная иконка UiIcon::TreeRoot для «Корня» ===
                        let root_drop = super::ui_kit::icon_label_button(
                            ui,
                            super::ui_kit::UiIcon::TreeRoot,
                            Color32::from_rgb(125, 211, 252),
                            "Корень",
                            false,
                            Color32::from_rgb(148, 163, 184),
                            Sense::click(),
                        )
                        .on_hover_text("Перетащите профиль сюда, чтобы переместить в корень");
// === END: [2026-12-19] Отдельная векторная иконка UiIcon::TreeRoot для «Корня» ===
                        if let Some(dragged_prof_id) = root_drop.dnd_release_payload::<String>() {
                            actions.push(SidebarAction::MoveToFolder(
                                (*dragged_prof_id).clone(),
                                String::new(),
                            ));
                        }
                        render_folder_node(
                            ui,
                            &tree,
                            &mut collapsed_set,
                            &mut collapse_changed,
                            !query.is_empty(),
                            &mut self.selected_sidebar_profile_id,
                            &all_folders,
                            is_touch,
                            &mut actions,
                        );
                    });

                if collapse_changed {
                    self.profile_store.collapsed_profile_folders =
                        collapsed_set.into_iter().collect();
                    let _ = self.profile_store.save();
                }
            });

        let new_w = panel_resp.response.rect.width();
        if (new_w - self.profile_store.profiles_sidebar_width).abs() > 2.0 {
            self.profile_store.profiles_sidebar_width = new_w;
        }

        if close_sidebar {
            self.profile_store.profiles_sidebar_open = false;
            let _ = self.profile_store.save();
        }
        if expand_all {
            self.profile_store.collapsed_profile_folders.clear();
            let _ = self.profile_store.save();
        }
        if collapse_all {
            self.profile_store.collapsed_profile_folders = self.profile_store.all_folder_paths();
            let _ = self.profile_store.save();
        }

        for act in actions {
            match act {
                SidebarAction::Connect(p) => {
                    self.pending_split = None;
                    self.connect_with_profile(p);
                }
                SidebarAction::SplitRight(p) => {
                    self.pending_split = Some(true);
                    self.connect_with_profile(p);
                }
                SidebarAction::SplitDown(p) => {
                    self.pending_split = Some(false);
                    self.connect_with_profile(p);
                }
                SidebarAction::Edit(p) => {
                    self.open_profile_editor(p);
                }
                SidebarAction::Duplicate(mut p) => {
                    p.id = format!("prof_{}", chrono::Local::now().timestamp_millis());
                    p.name = format!("{} (копия)", p.name);
                    self.profile_store.upsert_profile(p);
                }
                SidebarAction::MoveToFolder(prof_id, folder) => {
                    if let Some(mut p) = self
                        .profile_store
                        .profiles
                        .iter()
                        .find(|x| x.id == prof_id)
                        .cloned()
                    {
                        p.folder_path = normalize_folder_path(&folder);
                        self.profile_store.upsert_profile(p);
                    }
                }
                SidebarAction::DeleteProfile(id) => {
                    self.profile_store.delete_profile(&id);
                    if self.selected_sidebar_profile_id.as_deref() == Some(id.as_str()) {
                        self.selected_sidebar_profile_id = None;
                    }
                }
                SidebarAction::NewProfileInFolder(folder) => {
                    let mut p = Profile::new_cisco("Новый сервер", "", &self.profile_store.default_username);
                    p.folder_path = normalize_folder_path(&folder);
                    self.open_profile_editor(p);
                }
                SidebarAction::NewSubfolder(parent) => {
                    self.folder_modal_mode = Some(FolderModalMode::Create { parent: parent.clone() });
                    self.folder_modal_input = if parent.is_empty() {
                        String::new()
                    } else {
                        format!("{parent}/")
                    };
                }
                SidebarAction::ConnectAllInFolder(folder) => {
                    let prefix = format!("{folder}/");
                    let list: Vec<Profile> = self
                        .profile_store
                        .profiles
                        .iter()
                        .filter(|p| p.folder_path == folder || p.folder_path.starts_with(&prefix))
                        .cloned()
                        .collect();
                    for p in list {
                        self.pending_split = None;
                        self.connect_with_profile(p);
                    }
                }
                SidebarAction::ConnectAllInFolderSplit(folder) => {
                    let prefix = format!("{folder}/");
                    let list: Vec<Profile> = self
                        .profile_store
                        .profiles
                        .iter()
                        .filter(|p| p.folder_path == folder || p.folder_path.starts_with(&prefix))
                        .cloned()
                        .collect();
                    let tab_title = folder
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Сплит")
                        .to_string();
                    self.connect_profiles_in_split_tab(&tab_title, list);
                }
                SidebarAction::RenameFolder(old_path) => {
                    self.folder_modal_mode = Some(FolderModalMode::Rename {
                        old_path: old_path.clone(),
                    });
                    self.folder_modal_input = old_path;
                }
                SidebarAction::DeleteFolderKeepProfiles(path) => {
                    self.profile_store.delete_folder(&path, false);
                }
                SidebarAction::DeleteFolderWithProfiles(path) => {
                    self.profile_store.delete_folder(&path, true);
                }
            }
        }
    }

    pub(super) fn render_folder_modal(&mut self, ctx: &egui::Context) {
        let Some(mode) = self.folder_modal_mode.clone() else {
            return;
        };
        let title = match &mode {
            FolderModalMode::Create { .. } => "📁 Новая папка профилей",
            FolderModalMode::Rename { .. } => "✏ Переименовать папку",
        };
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(280.0);
                ui.label("Путь папки (можно через / для вложенности):");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.folder_modal_input)
                        .desired_width(260.0)
                        .hint_text("Клиент/Продукт"),
                );
                resp.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Сохранить").clicked() {
                        submit = true;
                    }
                    if ui.button("Отмена").clicked() {
                        cancel = true;
                    }
                });
            });

        if submit {
            let norm = normalize_folder_path(&self.folder_modal_input);
            if !norm.is_empty() {
                match mode {
                    FolderModalMode::Create { .. } => {
                        self.profile_store.create_folder(&norm);
                    }
                    FolderModalMode::Rename { old_path } => {
                        self.profile_store.rename_folder(&old_path, &norm);
                    }
                }
            }
            self.folder_modal_mode = None;
        } else if !open || cancel {
            self.folder_modal_mode = None;
        }
    }
}
// === END: [2026-12-18] Левая боковая панель профилей с деревом папок (mRemoteNG-style) ===
