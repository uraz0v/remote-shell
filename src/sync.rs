// === START: [2026-12-08] Сквозная синхронизация настроек (PBKDF2-HMAC-SHA256 + AES-256-GCM, SFTP, Облака/Шары/SAF, Diff & Merge) ===
use crate::autocomplete::{count_new_sync_entries, export_all_entries, merge_sync_entries, CommandHistoryEntry};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SyncBackend {
    #[default]
    CloudOrFile,
    Sftp,
}

impl SyncBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::CloudOrFile => "☁ Облако / Шара / Файл",
            Self::Sftp => "🌐 SSH / SFTP сервер",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncConfig {
    pub backend: SyncBackend,
    pub linked_file_path: String,
    pub linked_file_label: String,
    pub sftp_profile_id: Option<String>,
    pub sftp_host: String,
    pub sftp_port: u16,
    pub sftp_username: String,
    pub sftp_key_path: String,
    pub sftp_remote_path: String,
    pub include_secrets: bool,
    pub check_on_startup: bool,
    pub last_synced_at: Option<i64>,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            backend: SyncBackend::CloudOrFile,
            linked_file_path: String::new(),
            linked_file_label: String::new(),
            sftp_profile_id: None,
            sftp_host: String::new(),
            sftp_port: 22,
            sftp_username: crate::profile::whoami(),
            sftp_key_path: String::new(),
            sftp_remote_path: ".config/remote-shell/sync.rshell".to_string(),
            include_secrets: true,
            check_on_startup: false,
            last_synced_at: None,
        }
    }
}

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
            .filter(|(k, _)| !k.starts_with("sync|"))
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
    }
}

fn describe_profile_changes(local: &Profile, remote: &Profile) -> Vec<String> {
    let mut diffs = Vec::new();
    if local.name != remote.name {
        diffs.push(format!("Имя: «{}» → «{}»", local.name, remote.name));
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
    if local.auth_type != remote.auth_type {
        diffs.push("Способ авторизации изменён".to_string());
    }
    if local.cisco_mode != remote.cisco_mode || local.term_type != remote.term_type {
        diffs.push("Параметры терминала/Cisco изменены".to_string());
    }
    if local.rdp_quality != remote.rdp_quality
        || local.rdp_stretch_to_fit != remote.rdp_stretch_to_fit
        || local.rdp_domain != remote.rdp_domain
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
        if k.starts_with("sync|") || rv.is_empty() {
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

    let new_commands_count = count_new_sync_entries(&remote.command_history);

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
                    if let Some(existing) = store.profiles.iter_mut().find(|x| x.id == p.id) {
                        *existing = p;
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
            _ => {}
        }
    }

    if plan.merge_commands && plan.new_commands_count > 0 {
        merge_sync_entries(&plan.remote_bundle.command_history);
    }

    store.sync_config.last_synced_at = Some(chrono::Local::now().timestamp());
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
        Err(_) => Ok(None),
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
    let mut wf = sftp
        .create(&rpath)
        .map_err(|e| format!("Не удалось создать файл на сервере ({}): {e}", rpath.display()))?;
    wf.write_all(data)
        .map_err(|e| format!("Ошибка записи на сервер: {e}"))?;
    wf.flush()
        .map_err(|e| format!("Ошибка сброса буфера на сервер: {e}"))?;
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

#[cfg(test)]
mod tests {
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
}
// === END: [2026-12-08] Сквозная синхронизация настроек (PBKDF2-HMAC-SHA256 + AES-256-GCM, SFTP, Облака/Шары/SAF, Diff & Merge) ===
