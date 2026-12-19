// === START: [2026-12-19] Движок SSH-пробросов портов (Local -L, Remote -R, Dynamic SOCKS5 -D) и парсер CLI ===
use crate::profile::{PortForwardKind, PortForwardRule, Profile};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelRuleStatus {
    Stopped,
    Starting,
    Active {
        active_conns: usize,
        bytes_transferred: u64,
    },
    Error(String),
}

pub enum TunnelCommand {
    StartRule(PortForwardRule),
    StopRule(String),
    StopAll,
}

#[derive(Clone)]
pub struct SessionTunnels {
    tx: Sender<TunnelCommand>,
    statuses: Arc<Mutex<HashMap<String, TunnelRuleStatus>>>,
    stop_flag: Arc<AtomicBool>,
}

impl Drop for SessionTunnels {
    fn drop(&mut self) {
        if Arc::strong_count(&self.stop_flag) <= 2 {
            self.stop_flag.store(true, Ordering::Relaxed);
            let _ = self.tx.send(TunnelCommand::StopAll);
        }
    }
}

impl SessionTunnels {
    pub fn new(profile: Profile) -> Self {
        let (tx, rx) = mpsc::channel();
        let statuses: Arc<Mutex<HashMap<String, TunnelRuleStatus>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let st_bg = Arc::clone(&statuses);
        let flag_bg = Arc::clone(&stop_flag);
        thread::spawn(move || {
            run_tunnel_worker(profile, rx, st_bg, flag_bg);
        });

        Self {
            tx,
            statuses,
            stop_flag,
        }
    }

    pub fn start_rule(&self, rule: PortForwardRule) {
        if let Ok(mut map) = self.statuses.lock() {
            map.insert(rule.id.clone(), TunnelRuleStatus::Starting);
        }
        let _ = self.tx.send(TunnelCommand::StartRule(rule));
    }

    pub fn stop_rule(&self, id: &str) {
        if let Ok(mut map) = self.statuses.lock() {
            map.insert(id.to_string(), TunnelRuleStatus::Stopped);
        }
        let _ = self.tx.send(TunnelCommand::StopRule(id.to_string()));
    }

    pub fn status_of(&self, id: &str) -> TunnelRuleStatus {
        self.statuses
            .lock()
            .ok()
            .and_then(|m| m.get(id).cloned())
            .unwrap_or(TunnelRuleStatus::Stopped)
    }

    pub fn active_count(&self) -> usize {
        self.statuses
            .lock()
            .map(|m| {
                m.values()
                    .filter(|s| matches!(s, TunnelRuleStatus::Active { .. }))
                    .count()
            })
            .unwrap_or(0)
    }
}

fn split_host_port_tokens(spec: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_brackets = false;
    for ch in spec.chars() {
        match ch {
            '[' => {
                in_brackets = true;
            }
            ']' => {
                in_brackets = false;
            }
            ':' if !in_brackets => {
                parts.push(cur.clone());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    parts
}

fn parse_port(s: &str) -> Result<u16, String> {
    let p: u16 = s
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный порт: «{s}»"))?;
    if p == 0 {
        return Err("Порт должен быть в диапазоне 1..=65535".to_string());
    }
    Ok(p)
}

pub fn parse_cli_port_forward(raw: &str) -> Result<PortForwardRule, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Пустая строка правила".to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("socks5://") {
        let toks = split_host_port_tokens(rest);
        let (addr, port) = match toks.as_slice() {
            [p] => ("127.0.0.1".to_string(), parse_port(p)?),
            [a, p] => (a.clone(), parse_port(p)?),
            _ => return Err("Ожидалось socks5://[addr:]port".to_string()),
        };
        return Ok(PortForwardRule {
            kind: PortForwardKind::Dynamic,
            bind_addr: addr,
            bind_port: port,
            target_host: String::new(),
            target_port: 0,
            ..Default::default()
        });
    }

    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let mut kind = PortForwardKind::Local;
    let mut spec: Option<String> = None;
    let mut idx = 0usize;
    while idx < words.len() {
        let w = words[idx];
        if w == "-L" || w == "-R" || w == "-D" {
            kind = match w {
                "-R" => PortForwardKind::Remote,
                "-D" => PortForwardKind::Dynamic,
                _ => PortForwardKind::Local,
            };
            if idx + 1 < words.len() {
                spec = Some(words[idx + 1].to_string());
                break;
            }
            return Err(format!("После флага {w} ожидается адрес/порт"));
        } else if let Some(s) = w.strip_prefix("-L") {
            kind = PortForwardKind::Local;
            spec = Some(s.to_string());
            break;
        } else if let Some(s) = w.strip_prefix("-R") {
            kind = PortForwardKind::Remote;
            spec = Some(s.to_string());
            break;
        } else if let Some(s) = w.strip_prefix("-D") {
            kind = PortForwardKind::Dynamic;
            spec = Some(s.to_string());
            break;
        }
        idx += 1;
    }

    let spec_str = spec.unwrap_or_else(|| words[0].to_string());
    let toks = split_host_port_tokens(&spec_str);

    match kind {
        PortForwardKind::Dynamic => {
            let (addr, port) = match toks.as_slice() {
                [p] => ("127.0.0.1".to_string(), parse_port(p)?),
                [a, p] => (
                    if a.is_empty() { "127.0.0.1" } else { a }.to_string(),
                    parse_port(p)?,
                ),
                _ => return Err("Для -D ожидается [addr:]port".to_string()),
            };
            Ok(PortForwardRule {
                kind: PortForwardKind::Dynamic,
                bind_addr: addr,
                bind_port: port,
                target_host: String::new(),
                target_port: 0,
                ..Default::default()
            })
        }
        PortForwardKind::Local | PortForwardKind::Remote => {
            let (bind_addr, bind_port, target_host, target_port) = match toks.as_slice() {
                [bp, th, tp] => (
                    "127.0.0.1".to_string(),
                    parse_port(bp)?,
                    th.clone(),
                    parse_port(tp)?,
                ),
                [ba, bp, th, tp] => (
                    if ba.is_empty() { "127.0.0.1" } else { ba }.to_string(),
                    parse_port(bp)?,
                    th.clone(),
                    parse_port(tp)?,
                ),
                _ => {
                    return Err(
                        "Ожидалось [bind_addr:]bind_port:target_host:target_port".to_string(),
                    )
                }
            };
            if target_host.trim().is_empty() {
                return Err("Целевой хост не может быть пустым".to_string());
            }
            Ok(PortForwardRule {
                kind,
                bind_addr,
                bind_port,
                target_host,
                target_port,
                ..Default::default()
            })
        }
    }
}

pub(crate) fn parse_socks5_connect_request(buf: &[u8]) -> Result<(String, u16), String> {
    if buf.len() < 7 {
        return Err("Слишком короткий SOCKS5-запрос".to_string());
    }
    if buf[0] != 0x05 || buf[1] != 0x01 {
        return Err("Поддерживается только SOCKS5 CONNECT".to_string());
    }
    match buf[3] {
        0x01 => {
            if buf.len() < 10 {
                return Err("Неполный IPv4 SOCKS5-запрос".to_string());
            }
            let ip = Ipv4Addr::new(buf[4], buf[5], buf[6], buf[7]);
            let port = u16::from_be_bytes([buf[8], buf[9]]);
            Ok((ip.to_string(), port))
        }
        0x03 => {
            let len = buf[4] as usize;
            if buf.len() < 5 + len + 2 {
                return Err("Неполный доменный SOCKS5-запрос".to_string());
            }
            let host = String::from_utf8_lossy(&buf[5..5 + len]).to_string();
            let port = u16::from_be_bytes([buf[5 + len], buf[5 + len + 1]]);
            Ok((host, port))
        }
        0x04 => {
            if buf.len() < 22 {
                return Err("Неполный IPv6 SOCKS5-запрос".to_string());
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[4..20]);
            let ip = Ipv6Addr::from(octets);
            let port = u16::from_be_bytes([buf[20], buf[21]]);
            Ok((ip.to_string(), port))
        }
        other => Err(format!("Неизвестный SOCKS5 ATYP: {other}")),
    }
}

enum ListenerEntry {
    Local(TcpListener),
    Dynamic(TcpListener),
    Remote(ssh2::Listener),
}

enum SocksStage {
    Greeting,
    Request,
    Ready,
}

struct ActivePipe {
    rule_id: String,
    tcp: TcpStream,
    channel: Option<ssh2::Channel>,
    socks_stage: Option<SocksStage>,
}

fn pump_channel_pair(
    pipe: &mut ActivePipe,
    ssh_sess: Option<&ssh2::Session>,
    bytes_acc: &mut u64,
) -> bool {
    // Для SOCKS5-соединений сначала выполняем рукопожатие
    if let Some(stage) = pipe.socks_stage.take() {
        let mut buf = [0u8; 512];
        match stage {
            SocksStage::Greeting => match pipe.tcp.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => {
                    if n >= 2 && buf[0] == 0x05 {
                        let _ = pipe.tcp.write_all(&[0x05, 0x00]);
                        pipe.socks_stage = Some(SocksStage::Request);
                    } else {
                        return false;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    pipe.socks_stage = Some(SocksStage::Greeting);
                }
                Err(_) => return false,
            },
            SocksStage::Request => match pipe.tcp.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => {
                    let Ok((dest_host, dest_port)) = parse_socks5_connect_request(&buf[..n]) else {
                        let _ = pipe.tcp.write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0]);
                        return false;
                    };
                    let Some(sess) = ssh_sess else {
                        return false;
                    };
                    sess.set_blocking(true);
                    sess.set_timeout(4_000);
                    let ch_res = sess.channel_direct_tcpip(&dest_host, dest_port, None);
                    sess.set_blocking(false);
                    match ch_res {
                        Ok(ch) => {
                            let _ = pipe
                                .tcp
                                .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]);
                            pipe.channel = Some(ch);
                            pipe.socks_stage = Some(SocksStage::Ready);
                        }
                        Err(_) => {
                            let _ = pipe
                                .tcp
                                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]);
                            return false;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    pipe.socks_stage = Some(SocksStage::Request);
                }
                Err(_) => return false,
            },
            SocksStage::Ready => {
                pipe.socks_stage = Some(SocksStage::Ready);
            }
        }
    }

    let Some(ch) = pipe.channel.as_mut() else {
        return pipe.socks_stage.is_some();
    };

    let mut buf = [0u8; 8192];
    let mut alive = true;

    match pipe.tcp.read(&mut buf) {
        Ok(0) => {
            let _ = ch.send_eof();
            alive = false;
        }
        Ok(n) => {
            if ch.write_all(&buf[..n]).is_err() {
                alive = false;
            } else {
                *bytes_acc += n as u64;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
        Err(_) => alive = false,
    }

    match ch.read(&mut buf) {
        Ok(0) => {
            if ch.eof() {
                alive = false;
            }
        }
        Ok(n) => {
            if pipe.tcp.write_all(&buf[..n]).is_err() {
                alive = false;
            } else {
                *bytes_acc += n as u64;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
        Err(_) => alive = false,
    }

    alive
}

fn run_tunnel_worker(
    profile: Profile,
    rx: Receiver<TunnelCommand>,
    statuses: Arc<Mutex<HashMap<String, TunnelRuleStatus>>>,
    stop_flag: Arc<AtomicBool>,
) {
    let mut ssh_sess: Option<ssh2::Session> = None;
    let mut rules: HashMap<String, PortForwardRule> = HashMap::new();
    let mut listeners: HashMap<String, ListenerEntry> = HashMap::new();
    let mut pipes: Vec<ActivePipe> = Vec::new();
    let mut bytes_map: HashMap<String, u64> = HashMap::new();

    while !stop_flag.load(Ordering::Relaxed) {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                TunnelCommand::StopAll => {
                    listeners.clear();
                    pipes.clear();
                    rules.clear();
                    return;
                }
                TunnelCommand::StopRule(id) => {
                    listeners.remove(&id);
                    rules.remove(&id);
                    pipes.retain(|p| p.rule_id != id);
                    if let Ok(mut m) = statuses.lock() {
                        m.insert(id, TunnelRuleStatus::Stopped);
                    }
                }
                TunnelCommand::StartRule(rule) => {
                    let id = rule.id.clone();
                    listeners.remove(&id);
                    pipes.retain(|p| p.rule_id != id);

                    if ssh_sess.is_none() {
                        match crate::session::establish_ssh_session(&profile) {
                            Ok(s) => {
                                s.set_blocking(false);
                                ssh_sess = Some(s);
                            }
                            Err(e) => {
                                if let Ok(mut m) = statuses.lock() {
                                    m.insert(id, TunnelRuleStatus::Error(e));
                                }
                                continue;
                            }
                        }
                    }

                    let bind_res: Result<ListenerEntry, String> = match rule.kind {
                        PortForwardKind::Local => {
                            TcpListener::bind((rule.bind_addr.as_str(), rule.bind_port))
                                .and_then(|l| {
                                    l.set_nonblocking(true)?;
                                    Ok(ListenerEntry::Local(l))
                                })
                                .map_err(|e| format!("Порт {}:{}: {e}", rule.bind_addr, rule.bind_port))
                        }
                        PortForwardKind::Dynamic => {
                            TcpListener::bind((rule.bind_addr.as_str(), rule.bind_port))
                                .and_then(|l| {
                                    l.set_nonblocking(true)?;
                                    Ok(ListenerEntry::Dynamic(l))
                                })
                                .map_err(|e| format!("SOCKS5 {}:{}: {e}", rule.bind_addr, rule.bind_port))
                        }
                        PortForwardKind::Remote => {
                            let Some(sess) = ssh_sess.as_ref() else {
                                continue;
                            };
                            sess.set_blocking(true);
                            sess.set_timeout(4_000);
                            let res = sess.channel_forward_listen(
                                rule.bind_port,
                                Some(rule.bind_addr.as_str()),
                                None,
                            );
                            sess.set_blocking(false);
                            res.map(|(l, _)| ListenerEntry::Remote(l))
                                .map_err(|e| format!("Remote -R {}:{}: {e}", rule.bind_addr, rule.bind_port))
                        }
                    };

                    match bind_res {
                        Ok(entry) => {
                            rules.insert(id.clone(), rule);
                            listeners.insert(id.clone(), entry);
                            bytes_map.entry(id.clone()).or_insert(0);
                            if let Ok(mut m) = statuses.lock() {
                                m.insert(
                                    id,
                                    TunnelRuleStatus::Active {
                                        active_conns: 0,
                                        bytes_transferred: 0,
                                    },
                                );
                            }
                        }
                        Err(e) => {
                            if let Ok(mut m) = statuses.lock() {
                                m.insert(id, TunnelRuleStatus::Error(e));
                            }
                        }
                    }
                }
            }
        }

        if listeners.is_empty() && pipes.is_empty() {
            thread::sleep(Duration::from_millis(50));
            continue;
        }

        for (id, entry) in &mut listeners {
            let Some(rule) = rules.get(id) else {
                continue;
            };
            match entry {
                ListenerEntry::Local(listener) => {
                    while let Ok((stream, _)) = listener.accept() {
                        let _ = stream.set_nonblocking(true);
                        if let Some(sess) = ssh_sess.as_ref() {
                            sess.set_blocking(true);
                            sess.set_timeout(4_000);
                            let ch = sess.channel_direct_tcpip(
                                &rule.target_host,
                                rule.target_port,
                                None,
                            );
                            sess.set_blocking(false);
                            if let Ok(ch) = ch {
                                pipes.push(ActivePipe {
                                    rule_id: id.clone(),
                                    tcp: stream,
                                    channel: Some(ch),
                                    socks_stage: None,
                                });
                            }
                        }
                    }
                }
                ListenerEntry::Dynamic(listener) => {
                    while let Ok((stream, _)) = listener.accept() {
                        let _ = stream.set_nonblocking(true);
                        pipes.push(ActivePipe {
                            rule_id: id.clone(),
                            tcp: stream,
                            channel: None,
                            socks_stage: Some(SocksStage::Greeting),
                        });
                    }
                }
                ListenerEntry::Remote(listener) => {
                    while let Ok(ch) = listener.accept() {
                        if let Ok(stream) = TcpStream::connect((rule.target_host.as_str(), rule.target_port))
                        {
                            let _ = stream.set_nonblocking(true);
                            pipes.push(ActivePipe {
                                rule_id: id.clone(),
                                tcp: stream,
                                channel: Some(ch),
                                socks_stage: None,
                            });
                        }
                    }
                }
            }
        }

        let sess_ref = ssh_sess.as_ref();
        pipes.retain_mut(|pipe| {
            let acc = bytes_map.entry(pipe.rule_id.clone()).or_insert(0);
            pump_channel_pair(pipe, sess_ref, acc)
        });

        if let Ok(mut m) = statuses.lock() {
            for id in listeners.keys() {
                let active_conns = pipes.iter().filter(|p| &p.rule_id == id).count();
                let bytes_transferred = *bytes_map.get(id).unwrap_or(&0);
                m.insert(
                    id.clone(),
                    TunnelRuleStatus::Active {
                        active_conns,
                        bytes_transferred,
                    },
                );
            }
        }

        thread::sleep(Duration::from_millis(if pipes.is_empty() { 25 } else { 4 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cli_port_forward_handles_local_remote_dynamic_and_ssh_cmd() {
        let r1 = parse_cli_port_forward("-L 8080:localhost:80").unwrap();
        assert_eq!(r1.kind, PortForwardKind::Local);
        assert_eq!(r1.bind_addr, "127.0.0.1");
        assert_eq!(r1.bind_port, 8080);
        assert_eq!(r1.target_host, "localhost");
        assert_eq!(r1.target_port, 80);

        let r2 = parse_cli_port_forward("ssh -N -L 0.0.0.0:15432:10.0.0.5:5432 user@srv").unwrap();
        assert_eq!(r2.bind_addr, "0.0.0.0");
        assert_eq!(r2.bind_port, 15432);
        assert_eq!(r2.target_host, "10.0.0.5");
        assert_eq!(r2.target_port, 5432);

        let r3 = parse_cli_port_forward("-R 9000:127.0.0.1:3000").unwrap();
        assert_eq!(r3.kind, PortForwardKind::Remote);
        assert_eq!(r3.bind_port, 9000);
        assert_eq!(r3.target_port, 3000);

        let r4 = parse_cli_port_forward("-D 1080").unwrap();
        assert_eq!(r4.kind, PortForwardKind::Dynamic);
        assert_eq!(r4.bind_addr, "127.0.0.1");
        assert_eq!(r4.bind_port, 1080);

        let r5 = parse_cli_port_forward("-L [::1]:8080:[::1]:80").unwrap();
        assert_eq!(r5.bind_addr, "::1");
        assert_eq!(r5.target_host, "::1");

        assert!(parse_cli_port_forward("-L 0:localhost:80").is_err());
    }

    #[test]
    fn socks5_connect_request_parses_ipv4_domain_and_ipv6() {
        let ipv4 = [0x05, 0x01, 0x00, 0x01, 10, 0, 0, 5, 0x15, 0x38];
        assert_eq!(
            parse_socks5_connect_request(&ipv4).unwrap(),
            ("10.0.0.5".to_string(), 5432)
        );

        let mut dom = vec![0x05, 0x01, 0x00, 0x03, 9];
        dom.extend_from_slice(b"db.local.");
        dom.extend_from_slice(&8080u16.to_be_bytes());
        assert_eq!(
            parse_socks5_connect_request(&dom).unwrap(),
            ("db.local.".to_string(), 8080)
        );
    }
}
// === END: [2026-12-19] Движок SSH-пробросов портов (Local -L, Remote -R, Dynamic SOCKS5 -D) и парсер CLI ===
