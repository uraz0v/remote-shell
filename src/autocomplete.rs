// === START: [2026-12-08] Модуль интерактивного автодополнения команд (command_history.json, импорт shell, фильтр секретов) ===
use crate::profile::{app_data_dir, SavedHistoryLine};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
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
                parsed.trim_to_limit();
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn trim_to_limit(&mut self) {
        if self.entries.len() > MAX_COMMAND_HISTORY_ENTRIES {
            self.entries
                .sort_by(|a, b| b.last_used.cmp(&a.last_used).then(b.run_count.cmp(&a.run_count)));
            self.entries.truncate(MAX_COMMAND_HISTORY_ENTRIES);
        }
    }

    pub fn record(&mut self, host_tag: &str, cmd: &str, ts: i64, increment_count: bool) -> bool {
        let trimmed = cmd.trim();
        if !is_safe_command_to_record("", trimmed) {
            return false;
        }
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
            let trimmed = item.command.trim();
            if !is_safe_command_to_record("", trimmed) {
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

// === START: [2026-12-13] Удаление предлагаемой команды из истории и скрытие встроенного шаблона ===
    pub fn remove_command(&mut self, command: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.command != command);
        let removed_entry = self.entries.len() < before;
        let hid_builtin = if BUILTIN_COMMANDS.contains(&command) {
            self.hidden_builtins.insert(command.to_string())
        } else {
            false
        };
        removed_entry || hid_builtin
    }
// === END: [2026-12-13] Удаление предлагаемой команды из истории и скрытие встроенного шаблона ===
}

// === START: [2026-12-13] Публичный вызов удаления команды из автодополнения ===
pub fn remove_suggested_command(command: &str) -> bool {
    if let Ok(mut store) = store_lock().lock() {
        if store.remove_command(command) {
            let _ = store.save();
            return true;
        }
    }
    false
}
// === END: [2026-12-13] Публичный вызов удаления команды из автодополнения ===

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
            for sep in ["# ", "$ ", "% ", "> "] {
                if let Some(pos) = line.text.find(sep) {
                    let cmd = line.text[pos + sep.len()..].trim();
                    let ts = line.ts.unwrap_or(fallback_ts);
                    if store.record(host_tag, cmd, ts, false) {
                        changed = true;
                    }
                    break;
                }
            }
        }
        if changed {
            let _ = store.save();
        }
    }
}

pub fn parse_shell_history_bytes(bytes: &[u8], host_tag: &str) -> Vec<CommandHistoryEntry> {
    let text = String::from_utf8_lossy(bytes);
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

        let trimmed = full.trim();
        if is_safe_command_to_record("", trimmed) {
            out.push(CommandHistoryEntry {
                command: trimmed.to_string(),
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
                                collected.extend(parse_shell_history_bytes(&buf, "local"));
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
        .map(|s| s.entries.clone())
        .unwrap_or_default()
}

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
        .filter(|e| !existing.contains(&(e.host_tag.as_str(), e.command.as_str())))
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

    let (entries, hidden_builtins) = store_lock()
        .lock()
        .map(|s| (s.entries.clone(), s.hidden_builtins.clone()))
        .unwrap_or_default();

    // (tier, last_used, run_count, command, source)
    let mut candidates: Vec<(u8, i64, u32, String, SuggestionSource)> = Vec::new();
    for e in &entries {
        if e.command == q {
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

// === START: [2026-12-13] Unit-тест удаления команды и скрытия встроенного шаблона ===
    #[test]
    fn remove_command_deletes_history_and_hides_builtin() {
        let mut store = CommandHistoryStore::default();
        store.record("srv1", "docker ps -a", 100, true);
        store.record("local", "docker ps -a", 150, true);
        assert!(store.remove_command("docker ps -a"));
        assert!(store.entries.is_empty());
        assert!(store.hidden_builtins.contains("docker ps -a"));
        assert!(!store.remove_command("docker ps -a"));
    }
// === END: [2026-12-13] Unit-тест удаления команды и скрытия встроенного шаблона ===
}
// === END: [2026-12-08] Модуль интерактивного автодополнения команд (command_history.json, импорт shell, фильтр секретов) ===
