// === START: [2026-12-08] Сквозная синхронизация настроек (PBKDF2-HMAC-SHA256 + AES-256-GCM, SFTP, Облака/Шары/SAF, Diff & Merge) ===
use crate::autocomplete::{
    count_new_deleted_commands, count_new_sync_entries, export_all_entries,
    export_deleted_commands, merge_sync_deleted_commands, merge_sync_entries, CommandHistoryEntry,
};
use crate::profile::{
    app_data_dir, load_all_vault_entries, merge_vault_entries, ssh_keys_dir, AutocompleteMode,
    DefaultSshKeyMode, HighlightSettings, Profile, ProfileStore, SavedCredential, TerminalTheme,
    TimestampMode,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const SYNC_MAGIC: &[u8; 4] = b"RSH1";
const SYNC_VERSION: u8 = 1;
pub const SYNC_PBKDF2_ITERS: u32 = 600_000;
pub const MIN_MASTER_PASSWORD_LEN: usize = 8;

// === START: [2026-12-09] Поддержка GitHub Gist, auto_sync, защиты от перезаписи и проверки релизов ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SyncBackend {
    #[default]
    CloudOrFile,
    Sftp,
    GitHubGist,
}

impl SyncBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::CloudOrFile => "☁ Облако / Шара / Файл",
            Self::Sftp => "🌐 SSH / SFTP сервер",
            Self::GitHubGist => "🐙 GitHub Gist (приватный)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncConfig {
    pub backend: SyncBackend,
    pub linked_file_path: String,
    pub linked_file_label: String,
    pub linked_file_readonly: bool,
    pub auto_sync: bool,
    pub sftp_profile_id: Option<String>,
    pub sftp_host: String,
    pub sftp_port: u16,
    pub sftp_username: String,
    pub sftp_key_path: String,
    pub sftp_remote_path: String,
    pub gist_id: String,
    pub gist_filename: String,
    pub github_repo: String,
    pub include_secrets: bool,
    pub check_on_startup: bool,
    pub last_synced_at: Option<i64>,
    pub last_synced_hash: Option<String>,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            backend: SyncBackend::CloudOrFile,
            linked_file_path: String::new(),
            linked_file_label: String::new(),
            linked_file_readonly: false,
            auto_sync: false,
            sftp_profile_id: None,
            sftp_host: String::new(),
            sftp_port: 22,
            sftp_username: crate::profile::whoami(),
            sftp_key_path: String::new(),
            sftp_remote_path: ".config/remote-shell/sync.rshell".to_string(),
            gist_id: String::new(),
            gist_filename: "remote-shell-sync.rshell".to_string(),
            github_repo: "uraz0v/remote-shell".to_string(),
            include_secrets: true,
            check_on_startup: false,
            last_synced_at: None,
            last_synced_hash: None,
        }
    }
}
// === END: [2026-12-09] Поддержка GitHub Gist, auto_sync, защиты от перезаписи и проверки релизов ===

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncedAppSettings {
    pub theme: TerminalTheme,
    pub default_username: String,
    pub restore_tabs_on_startup: bool,
    pub notify_output_lines: usize,
    pub notify_min_duration_secs: u64,
    pub notify_idle_ms: u64,
    pub notify_prompt_exclude: String,
    pub notify_error_keywords: String,
    pub highlight_terminal_syntax: bool,
    pub highlight_settings: HighlightSettings,
    pub scrollback_lines: usize,
    pub timestamp_mode: TimestampMode,
    pub ssh_keepalive_secs: u32,
    pub ssh_auto_reconnect: bool,
    pub autocomplete_mode: AutocompleteMode,
    pub default_ssh_key_mode: DefaultSshKeyMode,
    pub default_ssh_key_name: Option<String>,
    pub default_rdp_credential_id: Option<String>,
// === START: [2026-12-18] Синхронизация настроек панели доп. клавиш Android ===
    #[serde(default = "crate::profile::default_extra_key_groups")]
    pub extra_key_groups: Vec<crate::profile::ExtraKeyGroup>,
    #[serde(default)]
    pub android_always_show_extra_keys: bool,
// === END: [2026-12-18] Синхронизация настроек панели доп. клавиш Android ===
// === START: [2026-12-18] Синхронизация списка папок профилей ===
    #[serde(default)]
    pub profile_folders: Vec<String>,
// === END: [2026-12-18] Синхронизация списка папок профилей ===
// === START: [2026-12-19] Синхронизация редактируемых пресетов SSH-пробросов портов ===
    #[serde(default = "crate::profile::default_port_forward_presets")]
    pub port_forward_presets: Vec<crate::profile::PortForwardRule>,
// === END: [2026-12-19] Синхронизация редактируемых пресетов SSH-пробросов портов ===
}

impl Default for SyncedAppSettings {
    fn default() -> Self {
        Self::from_store(&ProfileStore::default())
    }
}

impl SyncedAppSettings {
    pub fn from_store(store: &ProfileStore) -> Self {
        let default_ssh_key_name = if store.default_ssh_key_path.trim().is_empty() {
            None
        } else {
            Path::new(&store.default_ssh_key_path)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string())
        };
        Self {
            theme: store.theme,
            default_username: store.default_username.clone(),
            restore_tabs_on_startup: store.restore_tabs_on_startup,
            notify_output_lines: store.notify_output_lines,
            notify_min_duration_secs: store.notify_min_duration_secs,
            notify_idle_ms: store.notify_idle_ms,
            notify_prompt_exclude: store.notify_prompt_exclude.clone(),
            notify_error_keywords: store.notify_error_keywords.clone(),
            highlight_terminal_syntax: store.highlight_terminal_syntax,
            highlight_settings: store.highlight_settings.clone(),
            scrollback_lines: store.scrollback_lines,
            timestamp_mode: store.timestamp_mode,
            ssh_keepalive_secs: store.ssh_keepalive_secs,
            ssh_auto_reconnect: store.ssh_auto_reconnect,
            autocomplete_mode: store.autocomplete_mode,
            default_ssh_key_mode: store.default_ssh_key_mode,
            default_ssh_key_name,
            default_rdp_credential_id: store.default_rdp_credential_id.clone(),
// === START: [2026-12-18] Копирование настроек доп. клавиш в SyncedAppSettings ===
            extra_key_groups: store.extra_key_groups.clone(),
            android_always_show_extra_keys: store.android_always_show_extra_keys,
// === END: [2026-12-18] Копирование настроек доп. клавиш в SyncedAppSettings ===
            profile_folders: store.profile_folders.clone(),
// === START: [2026-12-19] Копирование пресетов SSH-пробросов в SyncedAppSettings ===
            port_forward_presets: store.port_forward_presets.clone(),
// === END: [2026-12-19] Копирование пресетов SSH-пробросов в SyncedAppSettings ===
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncedProfile {
    pub profile: Profile,
    #[serde(default)]
    pub portable_key_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncedSshKey {
    pub filename: String,
    pub pem: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncBundle {
    pub exported_at: i64,
    pub device_name: String,
    pub app_settings: SyncedAppSettings,
    pub profiles: Vec<SyncedProfile>,
    pub deleted_profiles: HashMap<String, i64>,
    pub saved_credentials: Vec<SavedCredential>,
    pub vault_entries: HashMap<String, String>,
    pub ssh_keys: Vec<SyncedSshKey>,
    pub command_history: Vec<CommandHistoryEntry>,
// === START: [2026-12-14] Синхронизация списка удалённых команд автодополнения ===
    #[serde(default)]
    pub deleted_commands: Vec<String>,
// === END: [2026-12-14] Синхронизация списка удалённых команд автодополнения ===
}

// === Криптография: PBKDF2-HMAC-SHA256 + AES-256-GCM ===

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_pad = [0u8; 64];
    if key.len() > 64 {
        let mut h = Sha256::new();
        h.update(key);
        let d = h.finalize();
        k_pad[..32].copy_from_slice(&d);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_pad[i];
        opad[i] ^= k_pad[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let outer_hash = outer.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&outer_hash);
    out
}

pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut block_input = Vec::with_capacity(salt.len() + 4);
    block_input.extend_from_slice(salt);
    block_input.extend_from_slice(&1u32.to_be_bytes());

    let mut u = hmac_sha256(password, &block_input);
    let mut t = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        for (ti, ui) in t.iter_mut().zip(u.iter()) {
            *ti ^= *ui;
        }
    }
    t
}

pub fn password_strength_label(pw: &str) -> (&'static str, bool) {
    let len = pw.chars().count();
    if len < MIN_MASTER_PASSWORD_LEN {
        ("Слишком короткий (мин. 8 символов)", false)
    } else if len < 12 {
        ("Средний (рекомендуется 12+ символов)", true)
    } else {
        ("Надёжный мастер-пароль", true)
    }
}

pub fn encrypt_sync_bundle(bundle: &SyncBundle, master_password: &str) -> Result<Vec<u8>, String> {
    use aes_gcm::{
        aead::{Aead, Generate},
        Aes256Gcm, KeyInit, Nonce,
    };
    if master_password.chars().count() < MIN_MASTER_PASSWORD_LEN {
        return Err(format!(
            "Мастер-пароль должен содержать минимум {MIN_MASTER_PASSWORD_LEN} символов"
        ));
    }
    let plain = serde_json::to_vec(bundle).map_err(|e| format!("Ошибка сериализации: {e}"))?;

    let salt_key = aes_gcm::aead::Key::<Aes256Gcm>::generate();
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&salt_key[..16]);

    let key = pbkdf2_hmac_sha256(master_password.as_bytes(), &salt, SYNC_PBKDF2_ITERS);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Ошибка шифра: {e}"))?;
    let nonce = Nonce::generate();
    let ct = cipher
        .encrypt(&nonce, plain.as_ref())
        .map_err(|_| "Ошибка шифрования пакета".to_string())?;

    let mut out = Vec::with_capacity(4 + 1 + 4 + 16 + 12 + ct.len());
    out.extend_from_slice(SYNC_MAGIC);
    out.push(SYNC_VERSION);
    out.extend_from_slice(&SYNC_PBKDF2_ITERS.to_be_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn decrypt_sync_bundle(data: &[u8], master_password: &str) -> Result<SyncBundle, String> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    if data.len() < 4 + 1 + 4 + 16 + 12 + 16 {
        return Err("Файл синхронизации повреждён или слишком мал".to_string());
    }
    if &data[0..4] != SYNC_MAGIC {
        return Err("Неверный формат файла (ожидался контейнер Remote Shell .rshell)".to_string());
    }
    if data[4] != SYNC_VERSION {
        return Err(format!("Неподдерживаемая версия формата: {}", data[4]));
    }
    let iters = u32::from_be_bytes([data[5], data[6], data[7], data[8]]).clamp(10_000, 5_000_000);
    let salt = &data[9..25];
    let nonce_arr: [u8; 12] = data[25..37]
        .try_into()
        .map_err(|_| "Повреждён nonce".to_string())?;
    let ct = &data[37..];

    let key = pbkdf2_hmac_sha256(master_password.as_bytes(), salt, iters);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Ошибка шифра: {e}"))?;
    let plain = cipher
        .decrypt(&Nonce::from(nonce_arr), ct)
        .map_err(|_| "Неверный мастер-пароль или файл повреждён".to_string())?;

    serde_json::from_slice(&plain).map_err(|e| format!("Ошибка разбора пакета: {e}"))
}

// === Сборка локального SyncBundle ===

pub fn build_local_bundle(store: &ProfileStore, include_secrets: bool) -> SyncBundle {
    let mut ssh_keys_map: HashMap<String, String> = HashMap::new();
    let mut profiles_out = Vec::with_capacity(store.profiles.len());

    for p in &store.profiles {
        let mut portable_key_name = None;
        if let crate::profile::AuthType::KeyFile(ref raw_path) = p.auth_type {
            let expanded = crate::profile::expand_tilde_path(raw_path);
            if let Some(fname) = expanded.file_name().and_then(|n| n.to_str()) {
                portable_key_name = Some(fname.to_string());
                if include_secrets && !ssh_keys_map.contains_key(fname) {
                    if let Ok(pem) = fs::read_to_string(&expanded) {
                        if pem.len() <= 65_536 {
                            ssh_keys_map.insert(fname.to_string(), pem);
                        }
                    }
                }
            }
        }
        profiles_out.push(SyncedProfile {
            profile: p.clone(),
            portable_key_name,
        });
    }

    if include_secrets {
        if let Ok(entries) = fs::read_dir(ssh_keys_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                        if fname.starts_with('.') || fname.to_ascii_lowercase().ends_with(".tmp") {
                            continue;
                        }
                        if !ssh_keys_map.contains_key(fname) {
                            if let Ok(pem) = fs::read_to_string(&path) {
                                if pem.len() <= 65_536 {
                                    ssh_keys_map.insert(fname.to_string(), pem);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let vault_entries = if include_secrets {
        load_all_vault_entries()
            .into_iter()
            .filter(|(k, _)| !crate::profile::is_internal_sync_vault_key(k))
            .collect()
    } else {
        HashMap::new()
    };

    let ssh_keys = ssh_keys_map
        .into_iter()
        .map(|(filename, pem)| SyncedSshKey { filename, pem })
        .collect();

    let device_name = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| {
            if cfg!(target_os = "android") {
                "Android".to_string()
            } else if cfg!(target_os = "macos") {
                "macOS".to_string()
            } else {
                "Desktop".to_string()
            }
        });

    SyncBundle {
        exported_at: chrono::Local::now().timestamp(),
        device_name,
        app_settings: SyncedAppSettings::from_store(store),
        profiles: profiles_out,
        deleted_profiles: store.deleted_profiles.clone(),
        saved_credentials: store.saved_credentials.clone(),
        vault_entries,
        ssh_keys,
        command_history: export_all_entries(),
        deleted_commands: export_deleted_commands(),
    }
}

// === Движок сравнения и интерактивного слияния (Diff & Merge) ===

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileMergeAction {
    TakeRemote,
    KeepLocal,
    Delete,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileDiffKind {
    NewRemote,
    NewLocal,
    Modified,
    DeletedRemote,
}

#[derive(Debug, Clone)]
pub struct ProfileDiffItem {
    pub kind: ProfileDiffKind,
    pub label: String,
    pub local: Option<Profile>,
    pub remote: Option<SyncedProfile>,
    pub changed_fields: Vec<String>,
    pub action: ProfileMergeAction,
}

#[derive(Debug, Clone)]
pub struct VaultDiffItem {
    pub key: String,
    pub is_new: bool,
    pub remote_val: String,
    pub take_remote: bool,
}

#[derive(Debug, Clone)]
pub struct SshKeyDiffItem {
    pub filename: String,
    pub is_new: bool,
    pub pem: String,
    pub take_remote: bool,
}

#[derive(Debug, Clone)]
pub struct SettingDiffItem {
    pub key: &'static str,
    pub label: &'static str,
    pub local_val: String,
    pub remote_val: String,
    pub take_remote: bool,
}

#[derive(Debug, Clone)]
pub struct SyncMergePlan {
    pub remote_device: String,
    pub remote_exported_at: i64,
    pub remote_bundle: SyncBundle,
    pub profile_diffs: Vec<ProfileDiffItem>,
    pub new_credentials: Vec<(SavedCredential, bool)>,
    pub vault_diffs: Vec<VaultDiffItem>,
    pub key_diffs: Vec<SshKeyDiffItem>,
    pub setting_diffs: Vec<SettingDiffItem>,
    pub new_commands_count: usize,
    // === START: [2026-12-14] Счётчик новых удалённых команд в плане слияния ===
    pub new_deleted_commands_count: usize,
    // === END: [2026-12-14] Счётчик новых удалённых команд в плане слияния ===
    pub merge_commands: bool,
    pub write_back_to_target: bool,
}

impl SyncMergePlan {
    pub fn is_empty(&self) -> bool {
        self.profile_diffs.is_empty()
            && self.new_credentials.is_empty()
            && self.vault_diffs.is_empty()
            && self.key_diffs.is_empty()
            && self.setting_diffs.is_empty()
            && self.new_commands_count == 0
            && self.new_deleted_commands_count == 0
    }

    // === START: [2026-12-09] Определение необходимости обратной записи после слияния ===
    pub fn needs_write_back(&self) -> bool {
        if !self.write_back_to_target {
            return false;
        }
        let has_local_profiles = self.profile_diffs.iter().any(|d| match d.kind {
            ProfileDiffKind::NewLocal => true,
            ProfileDiffKind::Modified | ProfileDiffKind::DeletedRemote => {
                d.action == ProfileMergeAction::KeepLocal
            }
            ProfileDiffKind::NewRemote => d.action != ProfileMergeAction::TakeRemote,
        });
        let local_deleted = export_deleted_commands();
        let has_new_local_deleted = local_deleted
            .iter()
            .any(|c| !self.remote_bundle.deleted_commands.contains(c));
        has_local_profiles
            || self.new_credentials.iter().any(|(_, take)| !*take)
            || self.vault_diffs.iter().any(|v| !v.take_remote)
            || self.key_diffs.iter().any(|k| !k.take_remote)
            || self.setting_diffs.iter().any(|s| !s.take_remote)
            || has_new_local_deleted
    }
    // === END: [2026-12-09] Определение необходимости обратной записи после слияния ===
}

fn auth_types_equivalent_portable(local: &crate::profile::AuthType, remote: &crate::profile::AuthType) -> bool {
    match (local, remote) {
        (crate::profile::AuthType::KeyFile(lp), crate::profile::AuthType::KeyFile(rp)) => {
            let ln = Path::new(lp).file_name().and_then(|n| n.to_str()).unwrap_or(lp);
            let rn = Path::new(rp).file_name().and_then(|n| n.to_str()).unwrap_or(rp);
            ln == rn
        }
        _ => local == remote,
    }
}

fn describe_profile_changes(local: &Profile, remote: &Profile) -> Vec<String> {
    let mut diffs = Vec::new();
    if local.name != remote.name {
        diffs.push(format!("Имя: «{}» → «{}»", local.name, remote.name));
    }
    if local.folder_path != remote.folder_path {
        diffs.push(format!("Папка: «{}» → «{}»", local.folder_path, remote.folder_path));
    }
    if local.host != remote.host {
        diffs.push(format!("Хост: {} → {}", local.host, remote.host));
    }
    if local.port != remote.port {
        diffs.push(format!("Порт: {} → {}", local.port, remote.port));
    }
    if local.username != remote.username {
        diffs.push(format!("Логин: {} → {}", local.username, remote.username));
    }
    if local.protocol != remote.protocol {
        diffs.push("Протокол изменён".to_string());
    }
    if !auth_types_equivalent_portable(&local.auth_type, &remote.auth_type) {
        diffs.push("Способ авторизации изменён".to_string());
    }
    if local.cisco_mode != remote.cisco_mode
        || local.term_type != remote.term_type
        || local.paste_line_delay_ms != remote.paste_line_delay_ms
        || local.hide_host_in_tab_title != remote.hide_host_in_tab_title
    {
        diffs.push("Параметры терминала/Cisco изменены".to_string());
    }
    if local.port_forwards != remote.port_forwards {
        diffs.push(format!(
            "SSH-туннели: {} -> {}",
            local.port_forwards.len(),
            remote.port_forwards.len()
        ));
    }
    if local.rdp_quality != remote.rdp_quality
        || local.rdp_stretch_to_fit != remote.rdp_stretch_to_fit
        || local.rdp_domain != remote.rdp_domain
        || local.rdp_sharp_text != remote.rdp_sharp_text
        || local.rdp_logical_scale != remote.rdp_logical_scale
        || local.rdp_open_external != remote.rdp_open_external
        || local.rdp_auto_resize != remote.rdp_auto_resize
        || local.rdp_width != remote.rdp_width
        || local.rdp_height != remote.rdp_height
        || local.rdp_clipboard != remote.rdp_clipboard
        || local.rdp_shared_folders != remote.rdp_shared_folders
        || local.rdp_redirect_devices != remote.rdp_redirect_devices
        || local.rdp_ignore_cert != remote.rdp_ignore_cert
        || local.rdp_credential_id != remote.rdp_credential_id
    {
        diffs.push("Параметры RDP изменены".to_string());
    }
    diffs
}

pub fn build_merge_plan(
    local_store: &ProfileStore,
    remote: SyncBundle,
    write_back_to_target: bool,
) -> SyncMergePlan {
    let mut profile_diffs = Vec::new();
    let mut matched_local_ids: HashSet<String> = HashSet::new();

    for sp in &remote.profiles {
        let rp = &sp.profile;
        let local_match = local_store
            .profiles
            .iter()
            .find(|lp| lp.id == rp.id)
            .or_else(|| {
                local_store.profiles.iter().find(|lp| {
                    lp.protocol == rp.protocol
                        && lp.host.eq_ignore_ascii_case(&rp.host)
                        && lp.port == rp.port
                        && lp.username == rp.username
                        && lp.name == rp.name
                })
            });

        if let Some(lp) = local_match {
            matched_local_ids.insert(lp.id.clone());
            let changes = describe_profile_changes(lp, rp);
            if !changes.is_empty() {
                let take_remote = rp.updated_at >= lp.updated_at;
                profile_diffs.push(ProfileDiffItem {
                    kind: ProfileDiffKind::Modified,
                    label: format!("{} ({})", lp.name, lp.host),
                    local: Some(lp.clone()),
                    remote: Some(sp.clone()),
                    changed_fields: changes,
                    action: if take_remote {
                        ProfileMergeAction::TakeRemote
                    } else {
                        ProfileMergeAction::KeepLocal
                    },
                });
            }
        } else {
            let deleted_locally = local_store
                .deleted_profiles
                .get(&rp.id)
                .is_some_and(|&del_ts| del_ts >= rp.updated_at);
            if !deleted_locally {
                profile_diffs.push(ProfileDiffItem {
                    kind: ProfileDiffKind::NewRemote,
                    label: format!("{} ({})", rp.name, rp.host),
                    local: None,
                    remote: Some(sp.clone()),
                    changed_fields: vec!["Новый профиль из пакета".to_string()],
                    action: ProfileMergeAction::TakeRemote,
                });
            }
        }
    }

    for lp in &local_store.profiles {
        if matched_local_ids.contains(&lp.id) {
            continue;
        }
        if let Some(&del_ts) = remote.deleted_profiles.get(&lp.id) {
            if del_ts >= lp.updated_at {
                profile_diffs.push(ProfileDiffItem {
                    kind: ProfileDiffKind::DeletedRemote,
                    label: format!("{} ({})", lp.name, lp.host),
                    local: Some(lp.clone()),
                    remote: None,
                    changed_fields: vec!["Удалён на другом устройстве".to_string()],
                    action: ProfileMergeAction::Delete,
                });
                continue;
            }
        }
        profile_diffs.push(ProfileDiffItem {
            kind: ProfileDiffKind::NewLocal,
            label: format!("{} ({})", lp.name, lp.host),
            local: Some(lp.clone()),
            remote: None,
            changed_fields: vec!["Есть только на этом устройстве".to_string()],
            action: ProfileMergeAction::KeepLocal,
        });
    }

    let local_cred_ids: HashSet<&str> = local_store
        .saved_credentials
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let new_credentials: Vec<(SavedCredential, bool)> = remote
        .saved_credentials
        .iter()
        .filter(|c| !local_cred_ids.contains(c.id.as_str()))
        .cloned()
        .map(|c| (c, true))
        .collect();

    let local_vault = load_all_vault_entries();
    let mut vault_diffs = Vec::new();
    for (k, rv) in &remote.vault_entries {
        if crate::profile::is_internal_sync_vault_key(k) || rv.is_empty() {
            continue;
        }
        match local_vault.get(k) {
            None => vault_diffs.push(VaultDiffItem {
                key: k.clone(),
                is_new: true,
                remote_val: rv.clone(),
                take_remote: true,
            }),
            Some(lv) if lv != rv => vault_diffs.push(VaultDiffItem {
                key: k.clone(),
                is_new: false,
                remote_val: rv.clone(),
                take_remote: true,
            }),
            _ => {}
        }
    }

    let keys_dir = ssh_keys_dir();
    let mut key_diffs = Vec::new();
    for sk in &remote.ssh_keys {
        let local_path = keys_dir.join(&sk.filename);
        let local_pem = fs::read_to_string(&local_path).ok();
        match local_pem {
            None => key_diffs.push(SshKeyDiffItem {
                filename: sk.filename.clone(),
                is_new: true,
                pem: sk.pem.clone(),
                take_remote: true,
            }),
            Some(lp) if lp.trim() != sk.pem.trim() => key_diffs.push(SshKeyDiffItem {
                filename: sk.filename.clone(),
                is_new: false,
                pem: sk.pem.clone(),
                take_remote: true,
            }),
            _ => {}
        }
    }

    let ls = SyncedAppSettings::from_store(local_store);
    let rs = &remote.app_settings;
    let mut setting_diffs = Vec::new();
    if ls.theme != rs.theme {
        setting_diffs.push(SettingDiffItem {
            key: "theme",
            label: "Цветовая тема",
            local_val: ls.theme.label().to_string(),
            remote_val: rs.theme.label().to_string(),
            take_remote: true,
        });
    }
    if ls.default_username != rs.default_username {
        setting_diffs.push(SettingDiffItem {
            key: "default_username",
            label: "Логин по умолчанию",
            local_val: ls.default_username.clone(),
            remote_val: rs.default_username.clone(),
            take_remote: true,
        });
    }
    if ls.autocomplete_mode != rs.autocomplete_mode {
        setting_diffs.push(SettingDiffItem {
            key: "autocomplete_mode",
            label: "Автодополнение команд",
            local_val: ls.autocomplete_mode.label().to_string(),
            remote_val: rs.autocomplete_mode.label().to_string(),
            take_remote: true,
        });
    }
    if ls.timestamp_mode != rs.timestamp_mode {
        setting_diffs.push(SettingDiffItem {
            key: "timestamp_mode",
            label: "Метки времени в терминале",
            local_val: ls.timestamp_mode.label().to_string(),
            remote_val: rs.timestamp_mode.label().to_string(),
            take_remote: true,
        });
    }
    if ls.scrollback_lines != rs.scrollback_lines {
        setting_diffs.push(SettingDiffItem {
            key: "scrollback_lines",
            label: "Глубина истории (scrollback)",
            local_val: ls.scrollback_lines.to_string(),
            remote_val: rs.scrollback_lines.to_string(),
            take_remote: true,
        });
    }
    if ls.ssh_keepalive_secs != rs.ssh_keepalive_secs || ls.ssh_auto_reconnect != rs.ssh_auto_reconnect {
        setting_diffs.push(SettingDiffItem {
            key: "ssh_keepalive",
            label: "SSH Keepalive / Авто-реконнект",
            local_val: format!("{}с / {}", ls.ssh_keepalive_secs, if ls.ssh_auto_reconnect { "вкл" } else { "выкл" }),
            remote_val: format!("{}с / {}", rs.ssh_keepalive_secs, if rs.ssh_auto_reconnect { "вкл" } else { "выкл" }),
            take_remote: true,
        });
    }
    if ls.highlight_settings != rs.highlight_settings || ls.highlight_terminal_syntax != rs.highlight_terminal_syntax {
        setting_diffs.push(SettingDiffItem {
            key: "highlight",
            label: "Семантическая подсветка",
            local_val: if ls.highlight_terminal_syntax { "Вкл" } else { "Выкл" }.to_string(),
            remote_val: if rs.highlight_terminal_syntax { "Вкл" } else { "Выкл" }.to_string(),
            take_remote: true,
        });
    }
// === START: [2026-12-19] Сравнение пресетов SSH-пробросов при построении плана слияния ===
    if ls.port_forward_presets != rs.port_forward_presets {
        setting_diffs.push(SettingDiffItem {
            key: "port_forward_presets",
            label: "Пресеты SSH-пробросов портов",
            local_val: format!("{} шт.", ls.port_forward_presets.len()),
            remote_val: format!("{} шт.", rs.port_forward_presets.len()),
            take_remote: true,
        });
    }
    if ls.restore_tabs_on_startup != rs.restore_tabs_on_startup {
        setting_diffs.push(SettingDiffItem {
            key: "restore_tabs_on_startup",
            label: "Восстановление вкладок при запуске",
            local_val: if ls.restore_tabs_on_startup { "Вкл" } else { "Выкл" }.to_string(),
            remote_val: if rs.restore_tabs_on_startup { "Вкл" } else { "Выкл" }.to_string(),
            take_remote: true,
        });
    }
    if ls.notify_output_lines != rs.notify_output_lines
        || ls.notify_min_duration_secs != rs.notify_min_duration_secs
        || ls.notify_idle_ms != rs.notify_idle_ms
        || ls.notify_prompt_exclude != rs.notify_prompt_exclude
        || ls.notify_error_keywords != rs.notify_error_keywords
    {
        setting_diffs.push(SettingDiffItem {
            key: "notify_settings",
            label: "Уведомления о командах",
            local_val: format!("{}с / {} стр.", ls.notify_min_duration_secs, ls.notify_output_lines),
            remote_val: format!("{}с / {} стр.", rs.notify_min_duration_secs, rs.notify_output_lines),
            take_remote: true,
        });
    }
    if ls.default_ssh_key_mode != rs.default_ssh_key_mode
        || ls.default_ssh_key_name != rs.default_ssh_key_name
    {
        setting_diffs.push(SettingDiffItem {
            key: "default_ssh_key",
            label: "SSH-ключ по умолчанию",
            local_val: ls.default_ssh_key_name.clone().unwrap_or_else(|| "Системный".to_string()),
            remote_val: rs.default_ssh_key_name.clone().unwrap_or_else(|| "Системный".to_string()),
            take_remote: true,
        });
    }
    if ls.default_rdp_credential_id != rs.default_rdp_credential_id {
        setting_diffs.push(SettingDiffItem {
            key: "default_rdp_credential_id",
            label: "Учётная запись RDP по умолчанию",
            local_val: ls.default_rdp_credential_id.clone().unwrap_or_else(|| "Нет".to_string()),
            remote_val: rs.default_rdp_credential_id.clone().unwrap_or_else(|| "Нет".to_string()),
            take_remote: true,
        });
    }
    if ls.extra_key_groups != rs.extra_key_groups
        || ls.android_always_show_extra_keys != rs.android_always_show_extra_keys
    {
        setting_diffs.push(SettingDiffItem {
            key: "extra_keys",
            label: "Панель клавиш Android",
            local_val: format!("{} групп", ls.extra_key_groups.len()),
            remote_val: format!("{} групп", rs.extra_key_groups.len()),
            take_remote: true,
        });
    }
    let ls_folders: std::collections::BTreeSet<String> = ls
        .profile_folders
        .iter()
        .map(|f| crate::profile::normalize_folder_path(f))
        .filter(|f| !f.is_empty())
        .collect();
    let rs_folders: std::collections::BTreeSet<String> = rs
        .profile_folders
        .iter()
        .map(|f| crate::profile::normalize_folder_path(f))
        .filter(|f| !f.is_empty())
        .collect();
    if ls_folders != rs_folders {
        setting_diffs.push(SettingDiffItem {
            key: "profile_folders",
            label: "Папки профилей",
            local_val: format!("{} шт.", ls_folders.len()),
            remote_val: format!("{} шт.", rs_folders.len()),
            take_remote: true,
        });
    }
// === END: [2026-12-19] Сравнение пресетов SSH-пробросов при построении плана слияния ===

    let new_commands_count = count_new_sync_entries(&remote.command_history);
    let new_deleted_commands_count = count_new_deleted_commands(&remote.deleted_commands);

    SyncMergePlan {
        remote_device: remote.device_name.clone(),
        remote_exported_at: remote.exported_at,
        remote_bundle: remote,
        profile_diffs,
        new_credentials,
        vault_diffs,
        key_diffs,
        setting_diffs,
        new_commands_count,
        new_deleted_commands_count,
        merge_commands: true,
        write_back_to_target,
    }
}

pub fn apply_merge_plan(store: &mut ProfileStore, plan: &SyncMergePlan) {
    let keys_dir = ssh_keys_dir();
    let _ = fs::create_dir_all(&keys_dir);

    for k in &plan.key_diffs {
        if k.take_remote {
            let _ = crate::profile::import_ssh_key_content(&k.filename, &k.pem);
        }
    }

    let mut vault_updates = HashMap::new();
    for v in &plan.vault_diffs {
        if v.take_remote {
            vault_updates.insert(v.key.clone(), v.remote_val.clone());
        }
    }
    if !vault_updates.is_empty() {
        merge_vault_entries(&vault_updates);
    }

    for (cred, take) in &plan.new_credentials {
        if *take && !store.saved_credentials.iter().any(|c| c.id == cred.id) {
            store.saved_credentials.push(cred.clone());
        }
    }

    for item in &plan.profile_diffs {
        match item.action {
            ProfileMergeAction::TakeRemote => {
                if let Some(sp) = &item.remote {
                    let mut p = sp.profile.clone();
                    if let Some(kname) = &sp.portable_key_name {
                        let local_k = keys_dir.join(kname);
                        if local_k.exists() {
                            p.auth_type = crate::profile::AuthType::KeyFile(
                                local_k.to_string_lossy().to_string(),
                            );
                        }
                    }
                    store.deleted_profiles.remove(&p.id);
                    let match_idx = store.profiles.iter().position(|x| x.id == p.id).or_else(|| {
                        item.local
                            .as_ref()
                            .and_then(|lp| store.profiles.iter().position(|x| x.id == lp.id))
                    });
                    if let Some(idx) = match_idx {
                        store.profiles[idx] = p;
                    } else {
                        store.profiles.push(p);
                    }
                }
            }
            ProfileMergeAction::Delete => {
                if let Some(lp) = &item.local {
                    store.profiles.retain(|x| x.id != lp.id);
                    store
                        .deleted_profiles
                        .insert(lp.id.clone(), chrono::Local::now().timestamp());
                }
            }
            ProfileMergeAction::KeepLocal | ProfileMergeAction::Skip => {}
        }
    }

    let rs = &plan.remote_bundle.app_settings;
    for sd in &plan.setting_diffs {
        if !sd.take_remote {
            continue;
        }
        match sd.key {
            "theme" => store.theme = rs.theme,
            "default_username" => store.default_username = rs.default_username.clone(),
            "autocomplete_mode" => store.autocomplete_mode = rs.autocomplete_mode,
            "timestamp_mode" => store.timestamp_mode = rs.timestamp_mode,
            "scrollback_lines" => {
                store.scrollback_lines = rs.scrollback_lines;
                crate::terminal::set_global_scrollback(store.scrollback_lines);
            }
            "ssh_keepalive" => {
                store.ssh_keepalive_secs = rs.ssh_keepalive_secs;
                store.ssh_auto_reconnect = rs.ssh_auto_reconnect;
                crate::session::set_global_ssh_keepalive_secs(store.ssh_keepalive_secs);
            }
            "highlight" => {
                store.highlight_terminal_syntax = rs.highlight_terminal_syntax;
                store.highlight_settings = rs.highlight_settings.clone();
            }
// === START: [2026-12-19] Применение синхронизированных пресетов SSH-пробросов ===
            "port_forward_presets" => {
                store.port_forward_presets = rs.port_forward_presets.clone();
            }
// === END: [2026-12-19] Применение синхронизированных пресетов SSH-пробросов ===
            "restore_tabs_on_startup" => {
                store.restore_tabs_on_startup = rs.restore_tabs_on_startup;
            }
            "notify_settings" => {
                store.notify_output_lines = rs.notify_output_lines;
                store.notify_min_duration_secs = rs.notify_min_duration_secs;
                store.notify_idle_ms = rs.notify_idle_ms;
                store.notify_prompt_exclude = rs.notify_prompt_exclude.clone();
                store.notify_error_keywords = rs.notify_error_keywords.clone();
            }
            "default_ssh_key" => {
                store.default_ssh_key_mode = rs.default_ssh_key_mode;
                if let Some(kname) = &rs.default_ssh_key_name {
                    let local_k = keys_dir.join(kname);
                    if local_k.exists() {
                        store.default_ssh_key_path = local_k.to_string_lossy().to_string();
                    }
                }
                crate::session::set_global_default_ssh_key(
                    store.default_ssh_key_mode,
                    store.default_ssh_key_path.clone(),
                );
            }
            "default_rdp_credential_id" => {
                store.default_rdp_credential_id = rs.default_rdp_credential_id.clone();
            }
            "extra_keys" => {
                store.extra_key_groups = rs.extra_key_groups.clone();
                store.android_always_show_extra_keys = rs.android_always_show_extra_keys;
            }
            "profile_folders" => {
                for f in &rs.profile_folders {
                    let norm = crate::profile::normalize_folder_path(f);
                    if !norm.is_empty() && !store.profile_folders.contains(&norm) {
                        store.profile_folders.push(norm);
                    }
                }
            }
            _ => {}
        }
    }

    // === START: [2026-12-14] Применение удалённых и новых команд автодополнения при слиянии ===
    if plan.merge_commands {
        if plan.new_deleted_commands_count > 0
            || count_new_deleted_commands(&plan.remote_bundle.deleted_commands) > 0
        {
            merge_sync_deleted_commands(&plan.remote_bundle.deleted_commands);
        }
        if plan.new_commands_count > 0 {
            merge_sync_entries(&plan.remote_bundle.command_history);
        }
    }
    // === END: [2026-12-14] Применение удалённых и новых команд автодополнения при слиянии ===

    store.sync_config.last_synced_at = Some(chrono::Local::now().timestamp());
    for f in &rs.profile_folders {
        let norm = crate::profile::normalize_folder_path(f);
        if !norm.is_empty() && !store.profile_folders.contains(&norm) {
            store.profile_folders.push(norm);
        }
    }
    let _ = store.save();
}

// === Облачные папки и сетевые шары на Десктопе ===

#[cfg(not(target_os = "android"))]
pub fn discover_cloud_and_share_dirs() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some(home) = dirs::home_dir() {
        let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
        if icloud.is_dir() {
            out.push(("☁ iCloud Drive".to_string(), icloud));
        }
        let cloud_storage = home.join("Library/CloudStorage");
        if let Ok(entries) = fs::read_dir(&cloud_storage) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        out.push((format!("☁ {name}"), p));
                    }
                }
            }
        }
        for folder in ["Yandex.Disk", "Dropbox", "OneDrive", "Nextcloud", "Google Drive"] {
            let p = home.join(folder);
            if p.is_dir() {
                out.push((format!("☁ {folder}"), p));
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(entries) = fs::read_dir("/Volumes") {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if name != "Macintosh HD" {
                        out.push((format!("🌐 Том / Шара: {name}"), p));
                    }
                }
            }
        }
    }
    // === START: [2026-12-09] Облачные папки и монтирования для Windows и Linux ===
    #[cfg(target_os = "windows")]
    {
        for env_key in ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"] {
            if let Ok(val) = std::env::var(env_key) {
                let p = PathBuf::from(val);
                if p.is_dir() {
                    out.push((format!("☁ {env_key}"), p));
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    for mount_root in ["/mnt", "/media", "/run/media"] {
        if let Ok(entries) = fs::read_dir(mount_root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        out.push((format!("🌐 Точка монтирования: {name}"), p));
                    }
                }
            }
        }
    }
    // === END: [2026-12-09] Облачные папки и монтирования для Windows и Linux ===
    out
}

// === SFTP-транспорт для синхронизации ===

fn build_sftp_sync_profile(cfg: &SyncConfig, store: &ProfileStore, sftp_password: Option<String>) -> Result<Profile, String> {
    if let Some(pid) = &cfg.sftp_profile_id {
        if let Some(mut p) = store.profiles.iter().find(|p| &p.id == pid).cloned() {
            if p.session_password.is_none() {
                p.session_password = crate::profile::load_vault_password(&crate::profile::vault_key_for_profile(&p));
            }
            return Ok(p);
        }
    }
    if cfg.sftp_host.trim().is_empty() {
        return Err("Укажите хост SFTP-сервера или выберите профиль".to_string());
    }
    let mut p = Profile {
        name: "Sync SFTP".to_string(),
        host: cfg.sftp_host.trim().to_string(),
        port: cfg.sftp_port.max(1),
        username: cfg.sftp_username.trim().to_string(),
        auth_type: if !cfg.sftp_key_path.trim().is_empty() {
            crate::profile::AuthType::KeyFile(cfg.sftp_key_path.trim().to_string())
        } else {
            crate::profile::AuthType::Default
        },
        ..Default::default()
    };
    p.session_password = sftp_password;
    Ok(p)
}

fn resolve_sftp_remote_path(sftp: &ssh2::Sftp, raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.starts_with('/') {
        return PathBuf::from(trimmed);
    }
    let rel = trimmed.strip_prefix("~/").unwrap_or(trimmed);
    if let Ok(home) = sftp.realpath(Path::new(".")) {
        home.join(rel)
    } else {
        PathBuf::from(rel)
    }
}

fn ensure_sftp_parent_dirs(sftp: &ssh2::Sftp, file_path: &Path) {
    if let Some(parent) = file_path.parent() {
        let mut cur = PathBuf::new();
        for comp in parent.components() {
            cur.push(comp);
            let _ = sftp.mkdir(&cur, 0o755);
        }
    }
}

pub fn sftp_download_sync_bytes(
    cfg: &SyncConfig,
    store: &ProfileStore,
    sftp_password: Option<String>,
) -> Result<Option<Vec<u8>>, String> {
    let prof = build_sftp_sync_profile(cfg, store, sftp_password)?;
    let sess = crate::session::establish_ssh_session(&prof)?;
    sess.set_timeout(15_000);
    let sftp = sess.sftp().map_err(|e| format!("Ошибка SFTP: {e}"))?;
    let rpath = resolve_sftp_remote_path(&sftp, &cfg.sftp_remote_path);
    match sftp.open(&rpath) {
        Ok(mut rf) => {
            let mut buf = Vec::new();
            rf.read_to_end(&mut buf)
                .map_err(|e| format!("Ошибка чтения файла с сервера: {e}"))?;
            Ok(Some(buf))
        }
        Err(e) => {
            if matches!(e.code(), ssh2::ErrorCode::SFTP(2)) {
                Ok(None)
            } else {
                Err(format!("Ошибка открытия файла на SFTP: {e}"))
            }
        }
    }
}

pub fn sftp_upload_sync_bytes(
    cfg: &SyncConfig,
    store: &ProfileStore,
    sftp_password: Option<String>,
    data: &[u8],
) -> Result<(), String> {
    let prof = build_sftp_sync_profile(cfg, store, sftp_password)?;
    let sess = crate::session::establish_ssh_session(&prof)?;
    sess.set_timeout(15_000);
    let sftp = sess.sftp().map_err(|e| format!("Ошибка SFTP: {e}"))?;
    let rpath = resolve_sftp_remote_path(&sftp, &cfg.sftp_remote_path);
    ensure_sftp_parent_dirs(&sftp, &rpath);
    let tmp_path = PathBuf::from(format!("{}.tmp", rpath.display()));
    let bak_path = PathBuf::from(format!("{}.bak1", rpath.display()));
    {
        let mut wf = sftp
            .create(&tmp_path)
            .map_err(|e| format!("Не удалось создать временный файл на сервере ({}): {e}", tmp_path.display()))?;
        wf.write_all(data)
            .map_err(|e| format!("Ошибка записи на сервер: {e}"))?;
        wf.flush()
            .map_err(|e| format!("Ошибка сброса буфера на сервер: {e}"))?;
    }
    if sftp.stat(&rpath).is_ok() {
        let _ = sftp.unlink(&bak_path);
        let _ = sftp.rename(&rpath, &bak_path, None);
    }
    sftp.rename(&tmp_path, &rpath, Some(ssh2::RenameFlags::OVERWRITE))
        .or_else(|_| {
            let _ = sftp.unlink(&rpath);
            sftp.rename(&tmp_path, &rpath, None)
        })
        .map_err(|e| {
            let _ = sftp.unlink(&tmp_path);
            format!("Не удалось атомарно заменить файл на сервере: {e}")
        })?;
    Ok(())
}

pub fn default_sync_export_path() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        app_data_dir().join("remote-shell-sync.rshell")
    }
    #[cfg(not(target_os = "android"))]
    {
        dirs::download_dir()
            .unwrap_or_else(app_data_dir)
            .join("remote-shell-sync.rshell")
    }
}

// === START: [2026-12-09] 4-уровневая защита авто-синхронизации, бэкапы, GitHub Gist и проверка релизов ===
pub fn bytes_sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// Уровень 1: шифрование + немедленная дешифровка в RAM для проверки целостности (один прогон PBKDF2).
pub fn encrypt_and_verify_bundle(bundle: &SyncBundle, master_password: &str) -> Result<Vec<u8>, String> {
    use aes_gcm::{
        aead::{Aead, Generate},
        Aes256Gcm, KeyInit, Nonce,
    };
    if master_password.chars().count() < MIN_MASTER_PASSWORD_LEN {
        return Err(format!(
            "Мастер-пароль должен содержать минимум {MIN_MASTER_PASSWORD_LEN} символов"
        ));
    }
    let plain = serde_json::to_vec(bundle).map_err(|e| format!("Ошибка сериализации: {e}"))?;
    let salt_key = aes_gcm::aead::Key::<Aes256Gcm>::generate();
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&salt_key[..16]);

    let key = pbkdf2_hmac_sha256(master_password.as_bytes(), &salt, SYNC_PBKDF2_ITERS);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Ошибка шифра: {e}"))?;
    let nonce = Nonce::generate();
    let ct = cipher
        .encrypt(&nonce, plain.as_ref())
        .map_err(|_| "Ошибка шифрования пакета".to_string())?;

    let mut out = Vec::with_capacity(4 + 1 + 4 + 16 + 12 + ct.len());
    out.extend_from_slice(SYNC_MAGIC);
    out.push(SYNC_VERSION);
    out.extend_from_slice(&SYNC_PBKDF2_ITERS.to_be_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);

    if out.len() < 37 || &out[0..4] != SYNC_MAGIC || out[4] != SYNC_VERSION {
        return Err("Self-check заголовка пакета не прошёл".to_string());
    }
    let nonce_arr: [u8; 12] = out[25..37]
        .try_into()
        .map_err(|_| "Self-check nonce не прошёл".to_string())?;
    let verified_plain = cipher
        .decrypt(&Nonce::from(nonce_arr), &out[37..])
        .map_err(|_| "Self-check дешифровки не прошёл".to_string())?;
    let _verified: SyncBundle = serde_json::from_slice(&verified_plain)
        .map_err(|e| format!("Self-check разбора JSON не прошёл: {e}"))?;
    Ok(out)
}

pub fn sync_backups_dir() -> PathBuf {
    app_data_dir().join("sync_backups")
}

/// Уровень 2: локальный архив снимков (до 5 последних версий).
pub fn save_local_sync_snapshot(data: &[u8], tag: &str) -> Result<PathBuf, String> {
    if data.is_empty() {
        return Err("Пустые данные для снимка".to_string());
    }
    let dir = sync_backups_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать sync_backups: {e}"))?;
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let safe_tag: String = tag
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let path = dir.join(format!("sync_{ts}_{safe_tag}.rshell"));
    crate::profile::write_private_file_atomic(&path, data)
        .map_err(|e| format!("Не удалось записать снимок: {e}"))?;

    if let Ok(entries) = fs::read_dir(&dir) {
        let mut files: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("rshell") {
                    let name = p.file_name()?.to_str()?.to_string();
                    Some((name, p))
                } else {
                    None
                }
            })
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, old_path) in files.into_iter().skip(5) {
            let _ = fs::remove_file(old_path);
        }
    }
    Ok(path)
}

pub fn list_local_sync_snapshots() -> Vec<(String, PathBuf, u64)> {
    let dir = sync_backups_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("rshell") {
                let name = p.file_name()?.to_str()?.to_string();
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                Some((name, p, size))
            } else {
                None
            }
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

pub fn load_local_sync_snapshot(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("Не удалось прочитать снимок: {e}"))
}

/// Уровень 3: атомарная запись через `.tmp` + ротация `.bak1`..`.bak3`.
pub fn write_file_atomic_with_backups(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Не удалось создать папку: {e}"))?;
    }
    if path.exists() {
        let b1 = PathBuf::from(format!("{}.bak1", path.display()));
        let b2 = PathBuf::from(format!("{}.bak2", path.display()));
        let b3 = PathBuf::from(format!("{}.bak3", path.display()));
        if b2.exists() {
            let _ = fs::rename(&b2, &b3);
        }
        if b1.exists() {
            let _ = fs::rename(&b1, &b2);
        }
        let _ = fs::copy(path, &b1);
    }
    let tmp_path = PathBuf::from(format!("{}.tmp", path.display()));
    {
        let mut f = fs::File::create(&tmp_path)
            .map_err(|e| format!("Не удалось создать временный файл: {e}"))?;
        f.write_all(data)
            .map_err(|e| format!("Не удалось записать во временный файл: {e}"))?;
        let _ = f.sync_all();
    }
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Не удалось атомарно заменить файл: {e}")
    })
}

/// Уровень 4: pre-flight защита авто-перезаписи.
pub fn check_safe_auto_overwrite(
    existing_remote_bytes: Option<&[u8]>,
    master_password: &str,
    last_synced_hash: Option<&str>,
    local_profiles_count: usize,
) -> Result<(), String> {
    let Some(remote) = existing_remote_bytes else {
        return Ok(());
    };
    if remote.is_empty() {
        return Ok(());
    }
    let remote_bundle = decrypt_sync_bundle(remote, master_password).map_err(|e| {
        format!("Авто-синхронизация остановлена: не удалось расшифровать удалённый файл ({e})")
    })?;
    if local_profiles_count == 0 && !remote_bundle.profiles.is_empty() {
        return Err("Авто-синхронизация остановлена: локальная база пуста, а удалённый файл содержит профили".to_string());
    }
    if let Some(expected_hash) = last_synced_hash {
        let current_hash = bytes_sha256_hex(remote);
        if current_hash != expected_hash {
            return Err("Авто-синхронизация остановлена: удалённый файл изменён другим устройством (сначала сделайте Pull)".to_string());
        }
    }
    Ok(())
}

// === HTTPS клиент на базе rustls + webpki-roots для GitHub API ===

// === START: [2026-12-14] Явный выбор провайдера aws_lc_rs в rustls::ClientConfig::builder_with_provider ===
fn build_rustls_client_config() -> Result<std::sync::Arc<rustls::ClientConfig>, String> {
    let root_store = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS protocol config error: {e}"))?
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Ok(std::sync::Arc::new(config))
}
// === END: [2026-12-14] Явный выбор провайдера aws_lc_rs в rustls::ClientConfig::builder_with_provider ===

fn connect_tcp_with_timeout(
    host: &str,
    port: u16,
    timeout: std::time::Duration,
) -> Result<std::net::TcpStream, String> {
    use std::net::ToSocketAddrs;
    let clean_host = crate::session::clean_host_for_socket(host);
    let mut addrs: Vec<std::net::SocketAddr> = (clean_host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Ошибка DNS для {clean_host}:{port}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("Не удалось разрешить адрес {clean_host}:{port}"));
    }
    addrs.sort_by_key(|a| if a.is_ipv4() { 0 } else { 1 });
    let mut last_err = String::new();
    for addr in &addrs {
        match std::net::TcpStream::connect_timeout(addr, timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last_err = format!("Ошибка подключения к {addr}: {e}"),
        }
    }
    Err(last_err)
}

fn parse_content_length(head: &str) -> Option<usize> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| v.trim().parse::<usize>().ok())
            .flatten()
    })
}

fn decode_chunked_bytes_strict(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut saw_terminator = false;
    while pos < input.len() {
        let Some(rel_crlf) = input[pos..].windows(2).position(|w| w == b"\r\n") else {
            return Err("Некорректный или оборванный заголовок HTTP chunked".to_string());
        };
        let len_line = std::str::from_utf8(&input[pos..pos + rel_crlf])
            .map_err(|_| "Некорректная длина HTTP chunked".to_string())?;
        let len_hex = len_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(len_hex, 16)
            .map_err(|_| format!("Некорректный hex-размер HTTP-чанка: {len_hex}"))?;
        pos += rel_crlf + 2;
        if chunk_len == 0 {
            saw_terminator = true;
            break;
        }
        if pos + chunk_len > input.len() {
            return Err("Обрыв HTTP chunked-потока".to_string());
        }
        out.extend_from_slice(&input[pos..pos + chunk_len]);
        pos += chunk_len;
        if input[pos..].starts_with(b"\r\n") {
            pos += 2;
        } else {
            return Err("Отсутствует разделитель CRLF после HTTP-чанка".to_string());
        }
    }
    if !saw_terminator {
        return Err("HTTP chunked-ответ оборван до завершающего чанка".to_string());
    }
    Ok(out)
}

fn parse_http_response_bytes(raw: &[u8]) -> Result<(u16, String, Vec<u8>), String> {
    let hdr_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "Некорректный HTTP-ответ от сервера".to_string())?;
    let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
    let raw_body = &raw[hdr_end + 4..];
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let is_chunked = head
        .lines()
        .any(|l| l.to_ascii_lowercase().contains("transfer-encoding: chunked"));
    let body = if is_chunked {
        decode_chunked_bytes_strict(raw_body)?
    } else if let Some(expected_len) = parse_content_length(&head) {
        if raw_body.len() < expected_len {
            return Err(format!(
                "Обрыв HTTP-ответа: получено {} из {} байт",
                raw_body.len(),
                expected_len
            ));
        }
        raw_body[..expected_len].to_vec()
    } else {
        raw_body.to_vec()
    };
    Ok((status, head, body))
}

fn https_request(
    method: &str,
    url: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let without_scheme = url
        .strip_prefix("https://")
        .ok_or_else(|| "Поддерживается только https://".to_string())?;
    let (host_port, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)),
        None => (host_port, 443),
    };

    let config = build_rustls_client_config()?;
    let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|_| format!("Некорректный хост: {host}"))?;
    let conn = rustls::ClientConnection::new(config, server_name)
        .map_err(|e| format!("TLS init error: {e}"))?;

    let tcp = connect_tcp_with_timeout(host, port, std::time::Duration::from_secs(10))?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(15)));
    let _ = tcp.set_write_timeout(Some(std::time::Duration::from_secs(15)));
    let mut tls = rustls::StreamOwned::new(conn, tcp);

    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: remote-shell/{}\r\nAccept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\nConnection: close\r\n",
        env!("CARGO_PKG_VERSION")
    );
    if let Some(tok) = token {
        let t = tok.trim();
        if !t.is_empty() {
            req.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
    }
    if !payload.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    if !payload.is_empty() {
        req.push_str(payload);
    }
    tls.write_all(req.as_bytes())
        .map_err(|e| format!("Ошибка отправки HTTP-запроса: {e}"))?;
    tls.flush().ok();

    let mut raw = Vec::new();
    let read_res = tls.read_to_end(&mut raw);
    let (status, _head, body_bytes) = match parse_http_response_bytes(&raw) {
        Ok(parsed) => parsed,
        Err(parse_err) => {
            if let Err(io_err) = read_res {
                return Err(format!("Ошибка чтения HTTP-ответа: {io_err}"));
            }
            return Err(parse_err);
        }
    };
    if let Err(io_err) = read_res {
        if io_err.kind() != std::io::ErrorKind::UnexpectedEof {
            return Err(format!("Ошибка чтения HTTP-ответа: {io_err}"));
        }
    }
    let decoded_body = String::from_utf8(body_bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).to_string());
    Ok((status, decoded_body))
}

#[derive(Debug, Clone)]
pub struct GistRevision {
    pub version: String,
    pub committed_at: String,
}

pub fn gist_push(
    token: &str,
    gist_id: &str,
    filename: &str,
    encrypted_bytes: &[u8],
) -> Result<String, String> {
    if token.trim().is_empty() {
        return Err("Укажите GitHub Personal Access Token (scope: gist)".to_string());
    }
    let fname = if filename.trim().is_empty() {
        "remote-shell-sync.rshell"
    } else {
        filename.trim()
    };
    let b64 = crate::ppk::base64_encode(encrypted_bytes);
    let payload = serde_json::json!({
        "description": "Remote Shell encrypted sync bundle",
        "public": false,
        "files": {
            fname: { "content": b64 }
        }
    })
    .to_string();

    let (method, url) = if gist_id.trim().is_empty() {
        ("POST", "https://api.github.com/gists".to_string())
    } else {
        ("PATCH", format!("https://api.github.com/gists/{}", gist_id.trim()))
    };
    let (status, resp) = https_request(method, &url, Some(token), Some(&payload))?;
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Gist error ({status}): {resp}"));
    }
    let v: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("Ошибка разбора ответа Gist: {e}"))?;
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or(gist_id.trim())
        .to_string();
    Ok(id)
}

pub fn gist_pull(token: &str, gist_id: &str, filename: &str) -> Result<Vec<u8>, String> {
    if token.trim().is_empty() || gist_id.trim().is_empty() {
        return Err("Укажите GitHub Token и Gist ID".to_string());
    }
    let url = format!("https://api.github.com/gists/{}", gist_id.trim());
    let (status, resp) = https_request("GET", &url, Some(token), None)?;
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Gist error ({status}): {resp}"));
    }
    extract_gist_file_bytes_with_token(&resp, filename, Some(token))
}

pub fn gist_list_revisions(token: &str, gist_id: &str) -> Result<Vec<GistRevision>, String> {
    if token.trim().is_empty() || gist_id.trim().is_empty() {
        return Err("Укажите GitHub Token и Gist ID".to_string());
    }
    let url = format!("https://api.github.com/gists/{}/commits", gist_id.trim());
    let (status, resp) = https_request("GET", &url, Some(token), None)?;
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Gist revisions error ({status}): {resp}"));
    }
    let arr: Vec<serde_json::Value> =
        serde_json::from_str(&resp).map_err(|e| format!("Ошибка разбора ревизий Gist: {e}"))?;
    Ok(arr
        .into_iter()
        .filter_map(|item| {
            let version = item.get("version")?.as_str()?.to_string();
            let committed_at = item
                .get("committed_at")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            Some(GistRevision {
                version,
                committed_at,
            })
        })
        .take(10)
        .collect())
}

pub fn gist_pull_revision(
    token: &str,
    gist_id: &str,
    sha: &str,
    filename: &str,
) -> Result<Vec<u8>, String> {
    let url = format!("https://api.github.com/gists/{}/{}", gist_id.trim(), sha.trim());
    let (status, resp) = https_request("GET", &url, Some(token), None)?;
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Gist revision error ({status}): {resp}"));
    }
    extract_gist_file_bytes_with_token(&resp, filename, Some(token))
}

pub fn gist_pull_optional(
    token: &str,
    gist_id: &str,
    filename: &str,
) -> Result<Option<Vec<u8>>, String> {
    if token.trim().is_empty() || gist_id.trim().is_empty() {
        return Err("Укажите GitHub Token и Gist ID".to_string());
    }
    let url = format!("https://api.github.com/gists/{}", gist_id.trim());
    let (status, resp) = https_request("GET", &url, Some(token), None)?;
    if status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Gist pull error ({status}): {resp}"));
    }
    let v: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("Ошибка разбора JSON Gist: {e}"))?;
    let files = v
        .get("files")
        .and_then(|x| x.as_object())
        .ok_or_else(|| "В Gist отсутствуют файлы".to_string())?;
    let fname = if filename.trim().is_empty() {
        "remote-shell-sync.rshell"
    } else {
        filename.trim()
    };
    if !files.contains_key(fname) && files.is_empty() {
        return Ok(None);
    }
    extract_gist_file_bytes_with_token(&resp, filename, Some(token)).map(Some)
}

fn extract_gist_file_bytes_with_token(
    json_body: &str,
    filename: &str,
    token: Option<&str>,
) -> Result<Vec<u8>, String> {
    let v: serde_json::Value =
        serde_json::from_str(json_body).map_err(|e| format!("Ошибка разбора JSON Gist: {e}"))?;
    let files = v
        .get("files")
        .and_then(|x| x.as_object())
        .ok_or_else(|| "В Gist отсутствуют файлы".to_string())?;
    let fname = if filename.trim().is_empty() {
        "remote-shell-sync.rshell"
    } else {
        filename.trim()
    };
    let file_obj = files
        .get(fname)
        .or_else(|| files.values().next())
        .ok_or_else(|| format!("Файл '{fname}' не найден в Gist"))?;
    let truncated = file_obj
        .get("truncated")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let inline_content = file_obj.get("content").and_then(|x| x.as_str());
    let content_owned = if truncated || inline_content.is_none_or(|s| s.trim().is_empty()) {
        if let Some(raw_url) = file_obj.get("raw_url").and_then(|x| x.as_str()) {
            let safe_token = token.filter(|_| {
                raw_url.starts_with("https://gist.githubusercontent.com/")
                    || raw_url.starts_with("https://api.github.com/")
            });
            let (st, raw_body) = https_request("GET", raw_url, safe_token, None)?;
            if !(200..300).contains(&st) {
                return Err(format!("Ошибка загрузки полного файла Gist ({st})"));
            }
            raw_body
        } else {
            return Err("Файл в Gist обрезан и raw_url отсутствует".to_string());
        }
    } else {
        inline_content.unwrap_or("").to_string()
    };
    crate::ppk::base64_decode(&content_owned)
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub assets: Vec<ReleaseAsset>,
}

// === START: [2026-12-14] Семантическое сравнение версий (исключение предложения даунгрейда) ===
fn parse_semver_tuple(s: &str) -> Option<(u32, u32, u32)> {
    let clean = s
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?
        .trim();
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(remote_tag: &str, current_version: &str) -> bool {
    match (
        parse_semver_tuple(remote_tag),
        parse_semver_tuple(current_version),
    ) {
        (Some(rem), Some(cur)) => rem > cur,
        _ => {
            let r = remote_tag.trim().trim_start_matches(['v', 'V']);
            let c = current_version.trim().trim_start_matches(['v', 'V']);
            !r.is_empty() && r != c
        }
    }
}
// === END: [2026-12-14] Семантическое сравнение версий (исключение предложения даунгрейда) ===

#[derive(Debug, Clone)]
pub enum SelfUpdateOutcome {
    RestartRequired,
    DownloadedTo(String),
}

pub fn check_github_latest_release(repo: &str) -> Result<ReleaseInfo, String> {
    let r = if repo.trim().is_empty() {
        "uraz0v/remote-shell"
    } else {
        repo.trim()
    };
    let url = format!("https://api.github.com/repos/{r}/releases/latest");
    let (status, resp) = https_request("GET", &url, None, None)?;
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Releases ({status})"));
    }
    let v: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("Ошибка разбора релиза: {e}"))?;
    let tag_name = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let html_url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let assets = v
        .get("assets")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = a.get("name").and_then(|x| x.as_str())?.to_string();
                    let download_url = a
                        .get("browser_download_url")
                        .and_then(|x| x.as_str())?
                        .to_string();
                    Some(ReleaseAsset { name, download_url })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(ReleaseInfo {
        tag_name,
        html_url,
        assets,
    })
}

// === START: [2026-12-14] Скачивание бинарных файлов по HTTPS с поддержкой редиректов и автообновление из GitHub Releases ===
fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String, String> {
    if location.starts_with("https://") {
        return Ok(location.to_string());
    }
    if location.starts_with("http://") {
        return Err("Небезопасный редирект на http:// запрещён".to_string());
    }
    let without_scheme = base_url
        .strip_prefix("https://")
        .ok_or_else(|| format!("Некорректный базовый URL: {base_url}"))?;
    let origin = match without_scheme.find('/') {
        Some(idx) => &without_scheme[..idx],
        None => without_scheme,
    };
    if location.starts_with('/') {
        Ok(format!("https://{origin}{location}"))
    } else {
        Ok(format!("https://{origin}/{location}"))
    }
}

pub fn https_download_bytes(url: &str, max_redirects: u8) -> Result<Vec<u8>, String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| format!("Ожидался HTTPS URL: {trimmed}"))?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)),
        None => (host_port, 443),
    };

    let config = build_rustls_client_config()?;
    let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|_| format!("Некорректный хост: {host}"))?;
    let conn = rustls::ClientConnection::new(config, server_name)
        .map_err(|e| format!("TLS init error: {e}"))?;

    let tcp = connect_tcp_with_timeout(host, port, std::time::Duration::from_secs(10))?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(120)));
    let _ = tcp.set_write_timeout(Some(std::time::Duration::from_secs(30)));
    let mut tls = rustls::StreamOwned::new(conn, tcp);

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: remote-shell/{}\r\nAccept: application/octet-stream\r\nConnection: close\r\n\r\n",
        env!("CARGO_PKG_VERSION")
    );
    tls.write_all(req.as_bytes())
        .map_err(|e| format!("Ошибка отправки запроса: {e}"))?;
    tls.flush().ok();

    let mut raw = Vec::new();
    let read_res = tls.read_to_end(&mut raw);
    let hdr_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| match &read_res {
            Err(e) => format!("Ошибка скачивания: {e}"),
            Ok(_) => "Некорректный HTTP-ответ при скачивании".to_string(),
        })?;
    let head = String::from_utf8_lossy(&raw[..hdr_end]);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);

    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        if max_redirects == 0 {
            return Err("Слишком много редиректов при скачивании релиза".to_string());
        }
        let loc = head
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim().eq_ignore_ascii_case("location").then(|| v.trim().to_string())
            })
            .ok_or_else(|| "Отсутствует заголовок Location при редиректе".to_string())?;
        let next_url = resolve_redirect_url(trimmed, &loc)?;
        return https_download_bytes(&next_url, max_redirects - 1);
    }

    if !(200..300).contains(&status) {
        return Err(format!("Ошибка загрузки файла (HTTP {status})"));
    }

    let (_, _, body) = parse_http_response_bytes(&raw)?;
    if let Err(io_err) = read_res {
        if io_err.kind() != std::io::ErrorKind::UnexpectedEof {
            return Err(format!("Ошибка скачивания: {io_err}"));
        }
    }
    Ok(body)
}

pub fn cleanup_old_update_artifacts() {
    #[cfg(target_os = "windows")]
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
    // === START: [2026-12-15] Очистка старых временных папок rs_update_* на macOS ===
    #[cfg(target_os = "macos")]
    if let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in rd.flatten() {
            let p = entry.path();
            let is_upd = p
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("rs_update_"));
            if is_upd && p.is_dir() {
                let stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > std::time::Duration::from_secs(600));
                if stale {
                    let _ = std::fs::remove_dir_all(p);
                }
            }
        }
    }
    // === END: [2026-12-15] Очистка старых временных папок rs_update_* на macOS ===
}

fn verify_release_asset_sha256(info: &ReleaseInfo, asset_name: &str, bytes: &[u8]) -> Result<(), String> {
    let Some(sums_asset) = info
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
    else {
        return Ok(());
    };
    let Ok(sums_bytes) = https_download_bytes(&sums_asset.download_url, 6) else {
        return Ok(());
    };
    let sums_text = String::from_utf8_lossy(&sums_bytes);
    let expected = sums_text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let fname = parts.next()?.trim_start_matches('*');
        let base = std::path::Path::new(fname)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(fname);
        (base == asset_name).then(|| hash.to_ascii_lowercase())
    });
    if let Some(exp) = expected {
        let actual = bytes_sha256_hex(bytes);
        if actual != exp {
            return Err(format!(
                "Контрольная сумма SHA-256 не совпала для {asset_name} (файл повреждён)"
            ));
        }
    }
    Ok(())
}

pub fn install_github_release(info: &ReleaseInfo) -> Result<SelfUpdateOutcome, String> {
    #[cfg(target_os = "macos")]
    {
        let asset = info
            .assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.contains("macos") && n.ends_with(".zip")
            })
            .ok_or_else(|| "В релизе не найден архив для macOS (.zip)".to_string())?;

        let bytes = https_download_bytes(&asset.download_url, 6)?;
        verify_release_asset_sha256(info, &asset.name, &bytes)?;
        let tmp_root = std::env::temp_dir().join(format!("rs_update_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root)
            .map_err(|e| format!("Не удалось создать временный каталог: {e}"))?;

        let zip_path = tmp_root.join("update.zip");
        std::fs::write(&zip_path, &bytes)
            .map_err(|e| format!("Ошибка записи архива обновления: {e}"))?;

        let stage_dir = tmp_root.join("stage");
        std::fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("Ошибка создания каталога распаковки: {e}"))?;
        let unzip_st = std::process::Command::new("ditto")
            .args([
                "-x",
                "-k",
                &zip_path.to_string_lossy(),
                &stage_dir.to_string_lossy(),
            ])
            .status()
            .map_err(|e| format!("Не удалось запустить ditto: {e}"))?;
        if !unzip_st.success() {
            return Err("Не удалось распаковать архив обновления macOS".to_string());
        }

        let new_app = std::fs::read_dir(&stage_dir)
            .ok()
            .and_then(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .find(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
            })
            .ok_or_else(|| "В архиве не найден пакет .app".to_string())?;

        let _ = std::process::Command::new("xattr")
            .args(["-cr", &new_app.to_string_lossy()])
            .status();
        let _ = std::process::Command::new("codesign")
            .args(["--force", "--deep", "--sign", "-", &new_app.to_string_lossy()])
            .status();

        let cur_exe = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь к приложению: {e}"))?;
        let target_app = cur_exe
            .ancestors()
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("/Applications/Remote Shell.app"));

        let pid = std::process::id();
        let bak_path = tmp_root.join(format!("prev_{pid}.app"));
        let legacy_old = format!("{}.old", target_app.display());
        let script = r#"
while kill -0 "$RS_PID" 2>/dev/null; do sleep 0.2; done
rm -rf "$RS_OLD" 2>/dev/null || true
if ! ((if [ -e "$RS_DST" ]; then mv "$RS_DST" "$RS_BAK"; fi) && ditto "$RS_SRC" "$RS_DST"); then
    osascript - "$RS_DST" "$RS_OLD" "$RS_SRC" <<'OSA' >/dev/null 2>&1 || true
on run argv
    set dst to quoted form of (item 1 of argv)
    set oldp to quoted form of (item 2 of argv)
    set src to quoted form of (item 3 of argv)
    do shell script "rm -rf " & dst & " " & oldp & " && ditto " & src & " " & dst & " && xattr -cr " & dst with administrator privileges
end run
OSA
fi
xattr -cr "$RS_DST" 2>/dev/null || true
codesign --force --deep --sign - "$RS_DST" 2>/dev/null || true
rm -rf "$RS_BAK" "$RS_TMP" 2>/dev/null || true
open "$RS_DST"
"#;
        std::process::Command::new("sh")
            .args(["-c", script])
            .env("RS_PID", pid.to_string())
            .env("RS_SRC", &new_app)
            .env("RS_DST", &target_app)
            .env("RS_BAK", &bak_path)
            .env("RS_OLD", &legacy_old)
            .env("RS_TMP", &tmp_root)
            .spawn()
            .map_err(|e| format!("Не удалось запустить установщик обновления: {e}"))?;

        Ok(SelfUpdateOutcome::RestartRequired)
    }

    #[cfg(target_os = "windows")]
    {
        let asset = info
            .assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.contains("windows") && n.ends_with(".exe")
            })
            .ok_or_else(|| "В релизе не найден файл для Windows (.exe)".to_string())?;

        let bytes = https_download_bytes(&asset.download_url, 6)?;
        verify_release_asset_sha256(info, &asset.name, &bytes)?;
        if bytes.len() < 65_536 || &bytes[..2] != b"MZ" {
            return Err("Скачанный файл повреждён (не является исполняемым файлом Windows)".to_string());
        }
        let cur_exe = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь к exe: {e}"))?;
        let new_exe = cur_exe.with_extension("exe.new");
        let old_exe = cur_exe.with_extension("exe.old");
        let _ = std::fs::remove_file(&new_exe);
        let _ = std::fs::remove_file(&old_exe);
        std::fs::write(&new_exe, &bytes)
            .map_err(|e| format!("Ошибка записи нового exe: {e}"))?;
        std::fs::rename(&cur_exe, &old_exe)
            .map_err(|e| format!("Не удалось заменить текущий exe (проверьте права): {e}"))?;
        if let Err(e) = std::fs::rename(&new_exe, &cur_exe) {
            let _ = std::fs::rename(&old_exe, &cur_exe);
            return Err(format!("Ошибка перемещения нового exe: {e}"));
        }
        std::process::Command::new(&cur_exe)
            .spawn()
            .map_err(|e| format!("Обновлено, но не удалось перезапустить: {e}"))?;
        Ok(SelfUpdateOutcome::RestartRequired)
    }

    #[cfg(target_os = "linux")]
    {
        let is_rpm = std::path::Path::new("/usr/bin/rpm").exists()
            && !std::path::Path::new("/usr/bin/dpkg").exists();
        let pkg_ext = if is_rpm { ".rpm" } else { ".deb" };
        if let Some(asset) = info.assets.iter().find(|a| a.name.to_lowercase().ends_with(pkg_ext)) {
            let bytes = https_download_bytes(&asset.download_url, 6)?;
            verify_release_asset_sha256(info, &asset.name, &bytes)?;
            let safe_name = std::path::Path::new(&asset.name)
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| "Некорректное имя файла релиза".to_string())?;
            let dl_dir = dirs::download_dir().unwrap_or_else(std::env::temp_dir);
            let _ = std::fs::create_dir_all(&dl_dir);
            let out_path = dl_dir.join(safe_name);
            std::fs::write(&out_path, &bytes)
                .map_err(|e| format!("Ошибка сохранения пакета: {e}"))?;
            return Ok(SelfUpdateOutcome::DownloadedTo(out_path.to_string_lossy().to_string()));
        }
        Err("В релизе не найден пакет для Linux".to_string())
    }

    #[cfg(target_os = "android")]
    {
        let asset = info
            .assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(".apk"))
            .ok_or_else(|| "В релизе не найден APK-файл".to_string())?;
        let bytes = https_download_bytes(&asset.download_url, 6)?;
        verify_release_asset_sha256(info, &asset.name, &bytes)?;
        if bytes.len() < 1024 || &bytes[..4] != b"PK\x03\x04" {
            return Err("Скачанный файл повреждён (не является APK-архивом)".to_string());
        }
        let safe_name = std::path::Path::new(&asset.name)
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "Некорректное имя APK-файла".to_string())?;
        let cache_dir = crate::android_apk_update_dir()
            .unwrap_or_else(|| crate::profile::app_data_dir().join("apk_updates"));
        let _ = std::fs::create_dir_all(&cache_dir);
        let out_path = cache_dir.join("Remote-Shell-update.apk");
        std::fs::write(&out_path, &bytes)
            .map_err(|e| format!("Ошибка сохранения APK: {e}"))?;

        let dl_dir = std::path::PathBuf::from("/sdcard/Download/UrazovSSH");
        if std::fs::create_dir_all(&dl_dir).is_ok() {
            let _ = std::fs::write(dl_dir.join(safe_name), &bytes);
        }

        let out_str = out_path.to_string_lossy().to_string();
        let _ = crate::android_install_apk(&out_str);
        Ok(SelfUpdateOutcome::DownloadedTo(out_str))
    }
}
// === END: [2026-12-14] Скачивание бинарных файлов по HTTPS с поддержкой редиректов и автообновление из GitHub Releases ===
// === END: [2026-12-09] 4-уровневая защита авто-синхронизации, бэкапы, GitHub Gist и проверка релизов ===

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use super::{
        build_merge_plan, decrypt_sync_bundle, encrypt_sync_bundle, pbkdf2_hmac_sha256,
        ProfileDiffKind, SyncBundle, SyncedProfile,
    };
    use crate::profile::{Profile, ProfileStore};

    #[test]
    fn pbkdf2_hmac_sha256_matches_rfc_6070_vector() {
        // RFC 6070 / Test vector: P="password", S="salt", c=1, dkLen=32
        let dk = pbkdf2_hmac_sha256(b"password", b"salt", 1);
        let hex: String = dk.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
    }

    #[test]
    fn encrypt_decrypt_roundtrip_and_wrong_password_rejection() {
        let mut bundle = SyncBundle {
            device_name: "TestMac".to_string(),
            ..Default::default()
        };
        bundle.profiles.push(SyncedProfile {
            profile: Profile::new_cisco("CoreSW", "10.0.0.1", "admin"),
            portable_key_name: None,
        });

        let ct = encrypt_sync_bundle(&bundle, "SuperSecret123!").unwrap();
        assert_eq!(&ct[..4], b"RSH1");
        // В шифротексте не должно быть открытого IP или имени
        assert!(!ct.windows(8).any(|w| w == b"10.0.0.1"));

        let dec = decrypt_sync_bundle(&ct, "SuperSecret123!").unwrap();
        assert_eq!(dec.device_name, "TestMac");
        assert_eq!(dec.profiles.len(), 1);
        assert_eq!(dec.profiles[0].profile.host, "10.0.0.1");

        assert!(decrypt_sync_bundle(&ct, "WrongPassword!").is_err());

        let mut corrupted = ct.clone();
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0xFF;
        assert!(decrypt_sync_bundle(&corrupted, "SuperSecret123!").is_err());
    }

    #[test]
    fn merge_plan_detects_new_modified_and_deleted_profiles() {
        let mut local = ProfileStore::default();
        let mut p1 = Profile::new_cisco("Router1", "10.0.0.1", "admin");
        p1.id = "id-1".to_string();
        p1.updated_at = 100;
        let mut p2 = Profile::new_cisco("OldDeleted", "10.0.0.2", "admin");
        p2.id = "id-2".to_string();
        p2.updated_at = 100;
        local.profiles = vec![p1.clone(), p2];

        let mut remote = SyncBundle::default();
        let mut p1_rem = p1;
        p1_rem.port = 2222;
        p1_rem.updated_at = 200;
        let mut p3_rem = Profile::new_cisco("NewSrv", "10.0.0.3", "root");
        p3_rem.id = "id-3".to_string();
        p3_rem.updated_at = 200;
        remote.profiles = vec![
            SyncedProfile {
                profile: p1_rem,
                portable_key_name: None,
            },
            SyncedProfile {
                profile: p3_rem,
                portable_key_name: None,
            },
        ];
        remote.deleted_profiles.insert("id-2".to_string(), 200);

        let plan = build_merge_plan(&local, remote, false);
        assert!(plan
            .profile_diffs
            .iter()
            .any(|d| d.kind == ProfileDiffKind::Modified && d.label.contains("Router1")));
        assert!(plan
            .profile_diffs
            .iter()
            .any(|d| d.kind == ProfileDiffKind::NewRemote && d.label.contains("NewSrv")));
        assert!(plan
            .profile_diffs
            .iter()
            .any(|d| d.kind == ProfileDiffKind::DeletedRemote && d.label.contains("OldDeleted")));
    }

    // === START: [2026-12-09] Юнит-тесты 4-уровневой защиты авто-синхронизации ===
    #[test]
    fn encrypt_and_verify_bundle_roundtrip() {
        let bundle = SyncBundle {
            device_name: "TestWin".to_string(),
            ..Default::default()
        };
        let ct = encrypt_and_verify_bundle(&bundle, "SuperSecret123!").unwrap();
        assert_eq!(&ct[..4], b"RSH1");
    }

    #[test]
    fn write_file_atomic_with_backups_rotates_three_generations() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "rshell_bak_test_{}",
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        let target = tmp_dir.join("sync.rshell");
        write_file_atomic_with_backups(&target, b"v1").unwrap();
        write_file_atomic_with_backups(&target, b"v2").unwrap();
        write_file_atomic_with_backups(&target, b"v3").unwrap();
        write_file_atomic_with_backups(&target, b"v4").unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"v4");
        assert_eq!(fs::read(format!("{}.bak1", target.display())).unwrap(), b"v3");
        assert_eq!(fs::read(format!("{}.bak2", target.display())).unwrap(), b"v2");
        assert_eq!(fs::read(format!("{}.bak3", target.display())).unwrap(), b"v1");
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn check_safe_auto_overwrite_blocks_corrupted_and_stale() {
        let mut bundle = SyncBundle::default();
        bundle.profiles.push(SyncedProfile {
            profile: Profile::new_cisco("Core", "10.0.0.1", "admin"),
            portable_key_name: None,
        });
        let ct = encrypt_sync_bundle(&bundle, "SuperSecret123!").unwrap();
        let hash = bytes_sha256_hex(&ct);

        assert!(check_safe_auto_overwrite(Some(b"corrupted"), "SuperSecret123!", None, 1).is_err());
        assert!(check_safe_auto_overwrite(Some(&ct), "SuperSecret123!", Some(&hash), 0).is_err());
        assert!(check_safe_auto_overwrite(Some(&ct), "SuperSecret123!", Some("other_hash"), 1).is_err());
        assert!(check_safe_auto_overwrite(Some(&ct), "SuperSecret123!", Some(&hash), 1).is_ok());
    }

    #[test]
    fn needs_write_back_is_false_for_pure_remote_import() {
        let local = ProfileStore::default();
        let mut remote = SyncBundle::default();
        let mut p = Profile::new_cisco("Core", "10.0.0.1", "admin");
        p.id = "id-remote-1".to_string();
        remote.profiles.push(SyncedProfile {
            profile: p,
            portable_key_name: None,
        });
        // === START: [2026-12-14] Изоляция теста от локального deleted_commands на диске разработчика ===
        remote.deleted_commands = export_deleted_commands();
        // === END: [2026-12-14] Изоляция теста от локального deleted_commands на диске разработчика ===
        let plan = build_merge_plan(&local, remote, true);
        assert!(!plan.needs_write_back());

        let mut local_with_own = ProfileStore::default();
        local_with_own.profiles.push(Profile::new_cisco("LocalOnly", "10.0.0.2", "admin"));
        let plan2 = build_merge_plan(&local_with_own, SyncBundle::default(), true);
        assert!(plan2.needs_write_back());
    }
    // === END: [2026-12-09] Юнит-тесты 4-уровневой защиты авто-синхронизации ===

// === START: [2026-12-14] Юнит-тест семантического сравнения версий ===
    #[test]
    fn version_comparison_prevents_downgrade() {
        assert!(!is_newer_version("v0.2.2", "0.2.3"));
        assert!(!is_newer_version("v0.2.3", "0.2.3"));
        assert!(is_newer_version("v0.2.4", "0.2.3"));
        assert!(is_newer_version("v0.3.0", "0.2.9"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
    }
// === END: [2026-12-14] Юнит-тест семантического сравнения версий ===

// === START: [2026-12-14] Юнит-тест обнаружения удалённых команд в плане слияния ===
    #[test]
    fn merge_plan_detects_remote_deleted_commands() {
        let local = ProfileStore::default();
        let mut remote = SyncBundle {
            deleted_commands: export_deleted_commands(),
            ..Default::default()
        };
        remote
            .deleted_commands
            .push("__unit_test_deleted_cmd_v024__".to_string());

        let plan = build_merge_plan(&local, remote, false);
        assert_eq!(plan.new_deleted_commands_count, 1);
        assert!(!plan.is_empty());
    }
// === END: [2026-12-14] Юнит-тест обнаружения удалённых команд в плане слияния ===

// === START: [2026-12-19] Юнит-тест синхронизации редактируемых пресетов SSH-пробросов ===
    #[test]
    fn merge_plan_syncs_edited_port_forward_presets() {
        let mut local = ProfileStore::default();
        let mut remote_store = ProfileStore::default();
        remote_store.port_forward_presets[0].bind_port = 1088;
        remote_store.port_forward_presets[0].label = "SOCKS5 Custom".to_string();

        let bundle = build_local_bundle(&remote_store, false);
        let plan = build_merge_plan(&local, bundle, false);
        assert!(
            plan.setting_diffs.iter().any(|d| d.key == "port_forward_presets"),
            "Изменение пресетов должно отражаться в плане слияния"
        );
        apply_merge_plan(&mut local, &plan);
        assert_eq!(local.port_forward_presets[0].bind_port, 1088);
        assert_eq!(local.port_forward_presets[0].label, "SOCKS5 Custom");
    }
// === END: [2026-12-19] Юнит-тест синхронизации редактируемых пресетов SSH-пробросов ===
}
// === END: [2026-12-08] Сквозная синхронизация настроек (PBKDF2-HMAC-SHA256 + AES-256-GCM, SFTP, Облака/Шары/SAF, Diff & Merge) ===
