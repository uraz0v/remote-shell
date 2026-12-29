// === START: [2026-12-08] Модуль интерактивного автодополнения команд (command_history.json, импорт shell, фильтр секретов) ===
use crate::profile::{app_data_dir, SavedHistoryLine, SavedTabsStore};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
#[cfg(not(target_os = "android"))]
use std::fs::File;
#[cfg(not(target_os = "android"))]
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const MAX_COMMAND_HISTORY_ENTRIES: usize = 1500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandHistoryEntry {
    pub command: String,
    pub host_tag: String,
    pub last_used: i64,
    pub run_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestionSource {
    CurrentHost,
    OtherHost(String),
    LocalShell,
    Builtin,
}

impl SuggestionSource {
    pub fn badge(&self) -> String {
        match self {
            Self::CurrentHost => "[хост]".to_string(),
            Self::OtherHost(h) => format!("[{h}]"),
            Self::LocalShell => "[local]".to_string(),
            Self::Builtin => "[шаблон]".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSuggestion {
    pub command: String,
    pub source: SuggestionSource,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommandHistoryStore {
    #[serde(default)]
    pub entries: Vec<CommandHistoryEntry>,
// === START: [2026-12-13] Список скрытых встроенных шаблонов при удалении подсказки ===
    #[serde(default)]
    pub hidden_builtins: HashSet<String>,
// === END: [2026-12-13] Список скрытых встроенных шаблонов при удалении подсказки ===
// === START: [2026-12-14] Постоянный реестр удалённых команд (защита от повторного импорта) ===
    #[serde(default)]
    pub deleted_commands: HashSet<String>,
// === END: [2026-12-14] Постоянный реестр удалённых команд (защита от повторного импорта) ===
}

static GLOBAL_CMD_HISTORY: OnceLock<Mutex<CommandHistoryStore>> = OnceLock::new();
static LOCAL_SHELL_IMPORTED: OnceLock<()> = OnceLock::new();

fn store_lock() -> &'static Mutex<CommandHistoryStore> {
    GLOBAL_CMD_HISTORY.get_or_init(|| Mutex::new(CommandHistoryStore::load()))
}

pub fn is_safe_command_to_record(prompt_prefix: &str, cmd: &str) -> bool {
    if cmd.is_empty() || cmd.starts_with(' ') || cmd.starts_with('\t') {
        return false;
    }
    let trimmed = cmd.trim();
    let char_len = trimmed.chars().count();
    if !(2..=400).contains(&char_len) {
        return false;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    let lower_prompt = prompt_prefix.to_lowercase();
    if lower_prompt.contains("password")
        || lower_prompt.contains("passphrase")
        || lower_prompt.contains("пароль")
        || lower_prompt.contains("pin:")
        || lower_prompt.contains("verification code")
        || lower_prompt.contains("otp")
    {
        return false;
    }
    let lower_cmd = trimmed.to_lowercase();
    !(lower_cmd.contains("sshpass -p")
        || lower_cmd.contains("--password=")
        || lower_cmd.contains("mysql_pwd=")
        || lower_cmd.contains("pgpassword="))
}

impl CommandHistoryStore {
    pub fn path() -> PathBuf {
        app_data_dir().join("command_history.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(mut parsed) = serde_json::from_slice::<Self>(&bytes) {
// === START: [2026-12-14] Миграция hidden_builtins и очистка entries от удалённых команд при загрузке ===
                for b in parsed.hidden_builtins.iter() {
                    let t = b.trim();
                    if !t.is_empty() {
                        parsed.deleted_commands.insert(t.to_string());
                    }
                }
                let deleted = parsed.deleted_commands.clone();
                let hidden = parsed.hidden_builtins.clone();
                parsed.entries.retain(|e| {
                    let t = e.command.trim();
                    !t.is_empty()
                        && !deleted.contains(t)
                        && !hidden.contains(e.command.as_str())
                        && !hidden.contains(t)
                });
// === END: [2026-12-14] Миграция hidden_builtins и очистка entries от удалённых команд при загрузке ===
                parsed.trim_to_limit();
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::path();
        let json = serde_json::to_vec(self)?;
        crate::profile::write_private_file_atomic(&path, &json)
    }

    fn trim_to_limit(&mut self) {
        if self.entries.len() > MAX_COMMAND_HISTORY_ENTRIES {
            self.entries
                .sort_by(|a, b| b.last_used.cmp(&a.last_used).then(b.run_count.cmp(&a.run_count)));
            self.entries.truncate(MAX_COMMAND_HISTORY_ENTRIES);
        }
    }

    pub fn is_deleted(&self, cmd: &str) -> bool {
        let t = cmd.trim();
        !t.is_empty()
            && (self.deleted_commands.contains(t)
                || self.hidden_builtins.contains(cmd)
                || self.hidden_builtins.contains(t))
    }

    pub fn record(&mut self, host_tag: &str, cmd: &str, ts: i64, increment_count: bool) -> bool {
        if !is_safe_command_to_record("", cmd) {
            return false;
        }
        let trimmed = cmd.trim();
        // === START: [2026-12-14] Авто-разблокировка команды при ручном вводе в терминале и блокировка фонового импорта ===
        if increment_count {
            self.deleted_commands.remove(trimmed);
            self.hidden_builtins.retain(|b| b.trim() != trimmed);
        } else if self.is_deleted(trimmed) {
            return false;
        }
        // === END: [2026-12-14] Авто-разблокировка команды при ручном вводе в терминале и блокировка фонового импорта ===
        let host = if host_tag.trim().is_empty() {
            "local"
        } else {
            host_tag.trim()
        };
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|e| e.host_tag == host && e.command == trimmed)
        {
            if ts > existing.last_used {
                existing.last_used = ts;
            }
            if increment_count {
                existing.run_count = existing.run_count.saturating_add(1);
            }
            return true;
        }
        self.entries.push(CommandHistoryEntry {
            command: trimmed.to_string(),
            host_tag: host.to_string(),
            last_used: ts,
            run_count: 1,
        });
        self.trim_to_limit();
        true
    }

    pub fn merge_entries(&mut self, incoming: &[CommandHistoryEntry]) -> usize {
        let mut added = 0usize;
        for item in incoming {
            if !is_safe_command_to_record("", &item.command) {
                continue;
            }
            let trimmed = item.command.trim();
            if self.is_deleted(trimmed) {
                continue;
            }
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|e| e.host_tag == item.host_tag && e.command == trimmed)
            {
                if item.last_used > existing.last_used {
                    existing.last_used = item.last_used;
                }
                existing.run_count = existing.run_count.max(item.run_count);
            } else {
                self.entries.push(CommandHistoryEntry {
                    command: trimmed.to_string(),
                    host_tag: item.host_tag.clone(),
                    last_used: item.last_used,
                    run_count: item.run_count.max(1),
                });
                added += 1;
            }
        }
        self.trim_to_limit();
        added
    }

// === START: [2026-12-14] Сквозное удаление команды и синхронизация deleted_commands ===
    pub fn remove_command(&mut self, command: &str) -> bool {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return false;
        }
        let before = self.entries.len();
        self.entries.retain(|e| e.command.trim() != trimmed);
        let removed_entry = self.entries.len() < before;
        let added_deleted = self.deleted_commands.insert(trimmed.to_string());
        let hid_builtin = if BUILTIN_COMMANDS.contains(&command) {
            self.hidden_builtins.insert(command.to_string())
        } else {
            false
        };
        removed_entry || added_deleted || hid_builtin
    }

    pub fn merge_deleted(&mut self, cmds: &[String]) -> bool {
        let mut changed = false;
        for c in cmds {
            let t = c.trim();
            if t.is_empty() {
                continue;
            }
            if self.deleted_commands.insert(t.to_string()) {
                changed = true;
            }
            let before = self.entries.len();
            self.entries.retain(|e| e.command.trim() != t);
            if self.entries.len() < before {
                changed = true;
            }
        }
        changed
    }

// === END: [2026-12-14] Сквозное удаление команды и синхронизация deleted_commands ===
}

fn extract_prompt_command_candidates(line: &str) -> Vec<&str> {
    let mut best_pos: Option<(usize, usize)> = None;
    for sep in ["# ", "$ ", "% ", "> "] {
        let mut from = 0usize;
        while let Some(rel) = line[from..].find(sep) {
            let pos = from + rel;
            if best_pos.is_none_or(|(bp, _)| pos < bp) {
                best_pos = Some((pos, sep.len()));
            }
            from = pos + sep.len();
        }
    }
    let mut out = Vec::new();
    if let Some((pos, len)) = best_pos {
        out.push(&line[pos + len..]);
    }
    out
}

fn saved_line_matches_deleted_command(line: &str, target: &str) -> bool {
    for sep in ["# ", "$ ", "% ", "> "] {
        let mut from = 0usize;
        while let Some(rel) = line[from..].find(sep) {
            let pos = from + rel;
            if line[pos + sep.len()..].trim() == target {
                return true;
            }
            from = pos + sep.len();
        }
    }
    false
}

fn purge_command_from_saved_tabs_file(command: &str) {
    let target = command.trim();
    if target.is_empty() {
        return;
    }
    let path = SavedTabsStore::path();
    let Ok(bytes) = fs::read(&path) else {
        return;
    };
    let Ok(mut saved) = serde_json::from_slice::<SavedTabsStore>(&bytes) else {
        return;
    };
    let mut changed = false;
    let mut clear_lines = |lines: &mut [SavedHistoryLine]| {
        for line in lines.iter_mut() {
            if !line.cmd {
                continue;
            }
            if saved_line_matches_deleted_command(&line.text, target) {
                line.cmd = false;
                changed = true;
            }
        }
    };
    for tab in &mut saved.saved_tabs {
        clear_lines(&mut tab.history);
        for pane in &mut tab.panes {
            clear_lines(&mut pane.history);
        }
    }
    if changed {
        let _ = saved.save();
    }
}

pub fn remove_suggested_command(command: &str) -> bool {
    let removed = if let Ok(mut store) = store_lock().lock() {
        if store.remove_command(command) {
            let _ = store.save();
            true
        } else {
            false
        }
    } else {
        false
    };
    if removed {
        purge_command_from_saved_tabs_file(command);
    }
    removed
}

pub fn record_command(host_tag: &str, prompt_prefix: &str, cmd: &str) {
    if !is_safe_command_to_record(prompt_prefix, cmd) {
        return;
    }
    let now = chrono::Local::now().timestamp();
    if let Ok(mut store) = store_lock().lock() {
        if store.record(host_tag, cmd, now, true) {
            let _ = store.save();
        }
    }
}

pub fn import_from_saved_history(host_tag: &str, lines: &[SavedHistoryLine]) {
    let mut changed = false;
    let fallback_ts = chrono::Local::now().timestamp();
    if let Ok(mut store) = store_lock().lock() {
        for line in lines {
            if !line.cmd {
                continue;
            }
            for cmd in extract_prompt_command_candidates(&line.text) {
                let ts = line.ts.unwrap_or(fallback_ts);
                if store.record(host_tag, cmd, ts, false) {
                    changed = true;
                }
            }
        }
        if changed {
            let _ = store.save();
        }
    }
}

pub fn parse_shell_history_bytes(bytes: &[u8], host_tag: &str) -> Vec<CommandHistoryEntry> {
    parse_shell_history_slice(bytes, host_tag, false)
}

pub fn parse_shell_history_slice(
    bytes: &[u8],
    host_tag: &str,
    truncated_head: bool,
) -> Vec<CommandHistoryEntry> {
    let slice = if truncated_head {
        match bytes.iter().position(|&b| b == b'\n') {
            Some(pos) => &bytes[pos + 1..],
            None => return Vec::new(),
        }
    } else {
        bytes
    };
    let text = String::from_utf8_lossy(slice);
    let mut out = Vec::new();
    let mut pending = String::new();
    let now = chrono::Local::now().timestamp();

    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        let cleaned = if let Some(rest) = line.strip_prefix(": ") {
            if let Some(semi) = rest.find(';') {
                &rest[semi + 1..]
            } else {
                line
            }
        } else {
            line
        };

        if let Some(without_slash) = cleaned.strip_suffix('\\') {
            pending.push_str(without_slash.trim_end());
            pending.push(' ');
            continue;
        }

        let full = if pending.is_empty() {
            cleaned.to_string()
        } else {
            let mut s = std::mem::take(&mut pending);
            s.push_str(cleaned);
            s
        };

        if is_safe_command_to_record("", &full) {
            out.push(CommandHistoryEntry {
                command: full.trim().to_string(),
                host_tag: host_tag.to_string(),
                last_used: now,
                run_count: 1,
            });
        }
    }
    out
}

pub fn import_local_shell_history_once() {
    LOCAL_SHELL_IMPORTED.get_or_init(|| {
        #[cfg(not(target_os = "android"))]
        if let Some(home) = dirs::home_dir() {
            let mut collected = Vec::new();
            for fname in [".zsh_history", ".bash_history"] {
                let p = home.join(fname);
                if let Ok(mut f) = File::open(&p) {
                    if let Ok(meta) = f.metadata() {
                        let len = meta.len();
                        let start = len.saturating_sub(128 * 1024);
                        if f.seek(SeekFrom::Start(start)).is_ok() {
                            let mut buf = Vec::new();
                            if f.read_to_end(&mut buf).is_ok() {
                                collected.extend(parse_shell_history_slice(
                                    &buf,
                                    "local",
                                    start > 0,
                                ));
                            }
                        }
                    }
                }
            }
            if !collected.is_empty() {
                if let Ok(mut store) = store_lock().lock() {
                    if store.merge_entries(&collected) > 0 {
                        let _ = store.save();
                    }
                }
            }
        }
    });
}

pub fn merge_remote_shell_history(host_tag: &str, bytes: &[u8]) {
    let parsed = parse_shell_history_bytes(bytes, host_tag);
    if parsed.is_empty() {
        return;
    }
    if let Ok(mut store) = store_lock().lock() {
        if store.merge_entries(&parsed) > 0 {
            let _ = store.save();
        }
    }
}

pub fn export_all_entries() -> Vec<CommandHistoryEntry> {
    store_lock()
        .lock()
        .map(|s| {
            s.entries
                .iter()
                .filter(|e| !s.is_deleted(&e.command))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

// === START: [2026-12-14] Публичные функции для синхронизации и сброса удалённых команд ===
pub fn export_deleted_commands() -> Vec<String> {
    let mut out: Vec<String> = store_lock()
        .lock()
        .map(|s| s.deleted_commands.iter().cloned().collect())
        .unwrap_or_default();
    out.sort();
    out
}

pub fn merge_sync_deleted_commands(incoming: &[String]) -> bool {
    if incoming.is_empty() {
        return false;
    }
    let changed = if let Ok(mut store) = store_lock().lock() {
        if store.merge_deleted(incoming) {
            let _ = store.save();
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed {
        for c in incoming {
            purge_command_from_saved_tabs_file(c);
        }
    }
    changed
}

pub fn count_new_deleted_commands(incoming: &[String]) -> usize {
    let Ok(store) = store_lock().lock() else {
        return 0;
    };
    incoming
        .iter()
        .filter(|c| {
            let t = c.trim();
            !t.is_empty() && !store.deleted_commands.contains(t)
        })
        .count()
}

// === END: [2026-12-14] Публичные функции для синхронизации и сброса удалённых команд ===

pub fn merge_sync_entries(incoming: &[CommandHistoryEntry]) -> usize {
    if incoming.is_empty() {
        return 0;
    }
    if let Ok(mut store) = store_lock().lock() {
        let added = store.merge_entries(incoming);
        if added > 0 {
            let _ = store.save();
        }
        added
    } else {
        0
    }
}

pub fn count_new_sync_entries(incoming: &[CommandHistoryEntry]) -> usize {
    let Ok(store) = store_lock().lock() else {
        return 0;
    };
    let existing: HashSet<(&str, &str)> = store
        .entries
        .iter()
        .map(|e| (e.host_tag.as_str(), e.command.as_str()))
        .collect();
    incoming
        .iter()
        .filter(|e| {
            !store.is_deleted(&e.command)
                && !existing.contains(&(e.host_tag.as_str(), e.command.as_str()))
        })
        .count()
}

const BUILTIN_COMMANDS: &[&str] = &[
    "systemctl status ",
    "systemctl restart ",
    "systemctl reload ",
    "systemctl daemon-reload",
    "journalctl -xeu ",
    "journalctl -f",
    "docker ps -a",
    "docker compose up -d",
    "docker compose logs -f",
    "docker logs -f ",
    "git status",
    "git pull",
    "git log --oneline -n 20",
    "ip -br a",
    "ip route",
    "ss -tulpn",
    "netstat -tulpn",
    "tcpdump -i any -nn ",
    "ping -c 4 ",
    "traceroute ",
    "mtr ",
    "dig ",
    "curl -I ",
    "df -h",
    "du -sh *",
    "free -h",
    "htop",
    "top",
    "ps aux | grep ",
    "rsync -avzP ",
    "tar -xzvf ",
    "tar -czvf ",
    "grep -rn ",
    "find . -name ",
    "chmod 600 ",
    "chown -R ",
    "tail -f ",
    "less ",
    "nginx -t && systemctl reload nginx",
    "ufw status",
    "iptables -L -n -v",
    "show ip interface brief",
    "show running-config",
    "show version",
    "show log",
    "ls -la",
    "cd ",
];

pub fn suggest_commands(
    query: &str,
    host_tag: &str,
    limit: usize,
    allow_empty: bool,
) -> Vec<CommandSuggestion> {
    import_local_shell_history_once();
    let q = query.trim_start();
    if q.is_empty() && !allow_empty {
        return Vec::new();
    }
    let q_lower = q.to_lowercase();
    let host = if host_tag.trim().is_empty() {
        "local"
    } else {
        host_tag.trim()
    };

    let (entries, hidden_builtins, deleted_commands) = store_lock()
        .lock()
        .map(|s| {
            (
                s.entries.clone(),
                s.hidden_builtins.clone(),
                s.deleted_commands.clone(),
            )
        })
        .unwrap_or_default();

    // (tier, last_used, run_count, command, source)
    let mut candidates: Vec<(u8, i64, u32, String, SuggestionSource)> = Vec::new();
    for e in &entries {
        if e.command == q || deleted_commands.contains(e.command.trim()) {
            continue;
        }
        let cmd_lower = e.command.to_lowercase();
        let is_prefix = q.is_empty() || cmd_lower.starts_with(&q_lower);
        let is_sub = !is_prefix && cmd_lower.contains(&q_lower);
        if !is_prefix && !is_sub {
            continue;
        }
        let is_cur = e.host_tag == host;
        let tier = match (is_cur, is_prefix) {
            (true, true) => 0,
            (false, true) => 1,
            (true, false) => 2,
            (false, false) => 3,
        };
        let src = if is_cur {
            SuggestionSource::CurrentHost
        } else if e.host_tag == "local" {
            SuggestionSource::LocalShell
        } else {
            SuggestionSource::OtherHost(e.host_tag.clone())
        };
        candidates.push((tier, e.last_used, e.run_count, e.command.clone(), src));
    }

    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.cmp(&a.1))
            .then(b.2.cmp(&a.2))
            .then(a.3.len().cmp(&b.3.len()))
    });

    let mut out = Vec::with_capacity(limit);
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (_, _, _, cmd, src) in candidates {
        if seen.contains_key(&cmd) {
            continue;
        }
        seen.insert(cmd.clone(), 1);
        out.push(CommandSuggestion {
            command: cmd,
            source: src,
        });
        if out.len() >= limit {
            return out;
        }
    }

    if !q.is_empty() {
        for &b in BUILTIN_COMMANDS {
            if b != q
                && !hidden_builtins.contains(b)
                && !deleted_commands.contains(b.trim())
                && b.to_lowercase().starts_with(&q_lower)
                && !seen.contains_key(b)
            {
                seen.insert(b.to_string(), 1);
                out.push(CommandSuggestion {
                    command: b.to_string(),
                    source: SuggestionSource::Builtin,
                });
                if out.len() >= limit {
                    break;
                }
            }
        }
    }

    out
}

pub fn build_completion_input_bytes(typed: &str, target: &str) -> Vec<u8> {
    if let Some(rest) = target.strip_prefix(typed) {
        return rest.as_bytes().to_vec();
    }
    let mut out = vec![0x7f; typed.chars().count()];
    out.extend_from_slice(target.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::{
        build_completion_input_bytes, is_safe_command_to_record, parse_shell_history_bytes,
        CommandHistoryStore,
    };

    #[test]
    fn secret_filter_rejects_passwords_and_leading_space() {
        assert!(!is_safe_command_to_record("Password:", "mysecret"));
        assert!(!is_safe_command_to_record("Enter passphrase:", "key123"));
        assert!(!is_safe_command_to_record("user@host $ ", " secret_cmd"));
        assert!(!is_safe_command_to_record("user@host $ ", "sshpass -p 12345 ssh root@h"));
        assert!(is_safe_command_to_record("user@host ~ % ", "systemctl restart nginx"));
    }

    #[test]
    fn zsh_history_parser_handles_extended_format_and_multiline() {
        let raw = b": 1700000001:0;git status\n: 1700000002:0;echo hello \\\nworld\nls -la\n";
        let entries = parse_shell_history_bytes(raw, "srv1");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].command, "git status");
        assert_eq!(entries[1].command, "echo hello world");
        assert_eq!(entries[2].command, "ls -la");
        assert_eq!(entries[0].host_tag, "srv1");
    }

    #[test]
    fn store_deduplicates_and_completion_bytes_handle_prefix_and_replace() {
        let mut store = CommandHistoryStore::default();
        assert!(store.record("srv1", "docker ps -a", 100, true));
        assert!(store.record("srv1", "docker ps -a", 200, true));
        assert_eq!(store.entries.len(), 1);
        assert_eq!(store.entries[0].run_count, 2);
        assert_eq!(store.entries[0].last_used, 200);

        assert_eq!(
            build_completion_input_bytes("doc", "docker ps -a"),
            b"ker ps -a"
        );
        assert_eq!(
            build_completion_input_bytes("ps", "docker ps -a"),
            b"\x7f\x7fdocker ps -a"
        );
    }

// === START: [2026-12-14] Unit-тест защиты от повторного импорта удалённых команд ===
    #[test]
    fn remove_command_deletes_history_and_blocks_reimport() {
        let mut store = CommandHistoryStore::default();
        store.record("srv1", "firewall-cmd --list-all", 100, true);
        store.record("local", "firewall-cmd --list-all", 150, true);
        assert!(store.remove_command("firewall-cmd --list-all"));
        assert!(store.entries.is_empty());
        assert!(store.deleted_commands.contains("firewall-cmd --list-all"));

        // Фоновый импорт (saved_tabs / .zsh_history / SFTP) не должен возвращать команду
        assert!(!store.record("srv1", "firewall-cmd --list-all", 300, false));
        let incoming = vec![super::CommandHistoryEntry {
            command: "firewall-cmd --list-all".to_string(),
            host_tag: "local".to_string(),
            last_used: 400,
            run_count: 3,
        }];
        assert_eq!(store.merge_entries(&incoming), 0);
        assert!(store.entries.is_empty());

        // Живой ручной ввод команды в терминале (increment_count = true) автоматически разблокирует её
        assert!(store.record("srv1", "firewall-cmd --list-all", 500, true));
        assert!(!store.deleted_commands.contains("firewall-cmd --list-all"));
        assert_eq!(store.entries.len(), 1);
    }
// === END: [2026-12-14] Unit-тест защиты от повторного импорта удалённых команд ===
}
// === END: [2026-12-08] Модуль интерактивного автодополнения команд (command_history.json, импорт shell, фильтр секретов) ===
