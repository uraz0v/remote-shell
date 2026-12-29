// === START: [2026-12-01] Конвертер PuTTY .ppk (v2/v3) -> OpenSSH PEM и нормализация приватных ключей ===
//! Поддержка импорта и чтения приватных SSH-ключей различных форматов:
//! - OpenSSH (`-----BEGIN OPENSSH PRIVATE KEY-----`) и классический PEM (`RSA`/`EC`/`DSA`/`PKCS8`)
//! - PuTTY `.ppk` версии 2 и 3 (без пароля: `ssh-rsa`, `ssh-ed25519`, `ecdsa-sha2-nistp256/384/521`)

/// Подготавливает содержимое файла или вставленного текста ключа для передачи в `libssh2`:
/// убирает UTF-8 BOM, нормализует переводы строк, конвертирует PuTTY `.ppk` в OpenSSH PEM.
pub fn prepare_private_key_pem(raw: &str) -> Result<String, String> {
    let cleaned = raw.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err("Файл или текст приватного ключа пуст".to_string());
    }

    if trimmed.starts_with("PuTTY-User-Key-File-2:") || trimmed.starts_with("PuTTY-User-Key-File-3:") {
        return convert_ppk_to_openssh_pem(trimmed);
    }

    if trimmed.starts_with("ssh-rsa ")
        || trimmed.starts_with("ssh-ed25519 ")
        || trimmed.starts_with("ecdsa-sha2-")
        || trimmed.starts_with("ssh-dss ")
    {
        return Err(
            "Вставлен публичный ключ (ssh-rsa / ssh-ed25519 ...). Нужен ПРИВАТНЫЙ ключ (-----BEGIN ... PRIVATE KEY----- или .ppk)."
                .to_string(),
        );
    }

    if trimmed.contains("-----BEGIN ") {
        let mut search_from = 0usize;
        while let Some(rel) = trimmed[search_from..].find("-----BEGIN ") {
            let begin_idx = search_from + rel;
            let after_begin = &trimmed[begin_idx..];
            let header_end = after_begin.find('\n').unwrap_or(after_begin.len());
            let header_line = after_begin[..header_end].trim();
            if header_line.ends_with("PRIVATE KEY-----") {
                if let Some(end_rel) = after_begin.find("-----END ") {
                    let after_end = &after_begin[end_rel..];
                    let end_line_len = after_end.find('\n').unwrap_or(after_end.len());
                    let end_line = after_end[..end_line_len].trim();
                    if end_line.ends_with("PRIVATE KEY-----") {
                        let mut extracted = after_begin[..end_rel + end_line_len].trim().to_string();
                        extracted.push('\n');
                        return Ok(extracted);
                    }
                }
            }
            search_from = begin_idx + header_end.max(1);
        }
        return Err(
            "В файле не найден блок приватного ключа (-----BEGIN ... PRIVATE KEY-----).".to_string(),
        );
    }

    let mut out = trimmed.to_string();
    out.push('\n');
    Ok(out)
}

fn convert_ppk_to_openssh_pem(ppk: &str) -> Result<String, String> {
    let lines: Vec<&str> = ppk.lines().collect();
    if lines.is_empty() {
        return Err("Пустой файл .ppk".to_string());
    }

    let mut idx = 0usize;
    let first = lines[idx].trim();
    let alg = first
        .strip_prefix("PuTTY-User-Key-File-2:")
        .or_else(|| first.strip_prefix("PuTTY-User-Key-File-3:"))
        .map(str::trim)
        .ok_or_else(|| "Неподдерживаемая версия заголовка .ppk".to_string())?;
    idx += 1;

    let mut encryption = "none";
    let mut comment = String::new();
    let mut pub_lines: Option<usize> = None;

    while idx < lines.len() {
        let line = lines[idx].trim();
        idx += 1;
        if let Some(v) = line.strip_prefix("Encryption:") {
            encryption = v.trim();
        } else if let Some(v) = line.strip_prefix("Comment:") {
            comment = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Public-Lines:") {
            pub_lines = Some(
                v.trim()
                    .parse::<usize>()
                    .map_err(|_| "Некорректное поле Public-Lines в .ppk".to_string())?,
            );
            break;
        }
    }

    if encryption != "none" {
        return Err(
            "Зашифрованные .ppk с паролем пока не поддерживаются. Снимите пароль в PuTTYgen (или экспортируйте в OpenSSH) и импортируйте ключ снова."
                .to_string(),
        );
    }

    let pub_count = pub_lines.ok_or_else(|| "В .ppk отсутствует Public-Lines".to_string())?;
    if idx + pub_count > lines.len() {
        return Err("Неожиданный конец файла .ppk в блоке Public-Lines".to_string());
    }
    let pub_b64: String = lines[idx..idx + pub_count]
        .iter()
        .map(|s| s.trim())
        .collect();
    idx += pub_count;

    let mut priv_lines: Option<usize> = None;
    while idx < lines.len() {
        let line = lines[idx].trim();
        idx += 1;
        if let Some(v) = line.strip_prefix("Private-Lines:") {
            priv_lines = Some(
                v.trim()
                    .parse::<usize>()
                    .map_err(|_| "Некорректное поле Private-Lines в .ppk".to_string())?,
            );
            break;
        }
    }

    let priv_count = priv_lines.ok_or_else(|| "В .ppk отсутствует Private-Lines".to_string())?;
    if idx + priv_count > lines.len() {
        return Err("Неожиданный конец файла .ppk в блоке Private-Lines".to_string());
    }
    let priv_b64: String = lines[idx..idx + priv_count]
        .iter()
        .map(|s| s.trim())
        .collect();

    let pub_blob = base64_decode(&pub_b64)?;
    let priv_blob = base64_decode(&priv_b64)?;

    let mut priv_section = Vec::new();
    let check_int: u32 = 0x5A5A_A5A5;
    push_u32(&mut priv_section, check_int);
    push_u32(&mut priv_section, check_int);
    push_ssh_str(&mut priv_section, alg.as_bytes());

    match alg {
        "ssh-rsa" => {
            let mut p_off = 0usize;
            let _alg_in_pub = read_ssh_str(&pub_blob, &mut p_off)?;
            let e = read_ssh_str(&pub_blob, &mut p_off)?;
            let n = read_ssh_str(&pub_blob, &mut p_off)?;

            let mut s_off = 0usize;
            let d = read_ssh_str(&priv_blob, &mut s_off)?;
            let p = read_ssh_str(&priv_blob, &mut s_off)?;
            let q = read_ssh_str(&priv_blob, &mut s_off)?;
            let iqmp = read_ssh_str(&priv_blob, &mut s_off)?;

            push_ssh_str(&mut priv_section, n);
            push_ssh_str(&mut priv_section, e);
            push_ssh_str(&mut priv_section, d);
            push_ssh_str(&mut priv_section, iqmp);
            push_ssh_str(&mut priv_section, p);
            push_ssh_str(&mut priv_section, q);
        }
        "ssh-ed25519" => {
            let mut p_off = 0usize;
            let _alg_in_pub = read_ssh_str(&pub_blob, &mut p_off)?;
            let pub_key = read_ssh_str(&pub_blob, &mut p_off)?;

            let mut s_off = 0usize;
            let priv_seed = read_ssh_str(&priv_blob, &mut s_off)?;

            let mut combined = Vec::with_capacity(priv_seed.len() + pub_key.len());
            combined.extend_from_slice(priv_seed);
            combined.extend_from_slice(pub_key);

            push_ssh_str(&mut priv_section, pub_key);
            push_ssh_str(&mut priv_section, &combined);
        }
        "ecdsa-sha2-nistp256" | "ecdsa-sha2-nistp384" | "ecdsa-sha2-nistp521" => {
            let mut p_off = 0usize;
            let _alg_in_pub = read_ssh_str(&pub_blob, &mut p_off)?;
            let curve = read_ssh_str(&pub_blob, &mut p_off)?;
            let q_point = read_ssh_str(&pub_blob, &mut p_off)?;

            let mut s_off = 0usize;
            let priv_scalar = read_ssh_str(&priv_blob, &mut s_off)?;

            push_ssh_str(&mut priv_section, curve);
            push_ssh_str(&mut priv_section, q_point);
            push_ssh_str(&mut priv_section, priv_scalar);
        }
        other => {
            return Err(format!("Неподдерживаемый алгоритм ключа .ppk: {other}"));
        }
    }

    push_ssh_str(&mut priv_section, comment.as_bytes());
    let mut pad = 1u8;
    while !priv_section.len().is_multiple_of(8) {
        priv_section.push(pad);
        pad = pad.wrapping_add(1);
    }

    let mut openssh = Vec::new();
    openssh.extend_from_slice(b"openssh-key-v1\0");
    push_ssh_str(&mut openssh, b"none");
    push_ssh_str(&mut openssh, b"none");
    push_ssh_str(&mut openssh, b"");
    push_u32(&mut openssh, 1);
    push_ssh_str(&mut openssh, &pub_blob);
    push_ssh_str(&mut openssh, &priv_section);

    let b64 = base64_encode(&openssh);
    let mut pem = String::from("-----BEGIN OPENSSH PRIVATE KEY-----\n");
    for chunk in b64.as_bytes().chunks(70) {
        pem.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        pem.push('\n');
    }
    pem.push_str("-----END OPENSSH PRIVATE KEY-----\n");
    Ok(pem)
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_ssh_str(out: &mut Vec<u8>, data: &[u8]) {
    push_u32(out, data.len() as u32);
    out.extend_from_slice(data);
}

fn read_ssh_str<'a>(buf: &'a [u8], off: &mut usize) -> Result<&'a [u8], String> {
    if *off + 4 > buf.len() {
        return Err("Повреждённая структура SSH-блока в .ppk".to_string());
    }
    let len = u32::from_be_bytes([buf[*off], buf[*off + 1], buf[*off + 2], buf[*off + 3]]) as usize;
    *off += 4;
    if *off + len > buf.len() {
        return Err("Выход за границы блока при чтении .ppk".to_string());
    }
    let slice = &buf[*off..*off + len];
    *off += len;
    Ok(slice)
}

pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;

    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err("Некорректный символ Base64 в файле .ppk".to_string()),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

pub(crate) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{base64_decode, base64_encode, prepare_private_key_pem};

    #[test]
    fn normalizes_bom_crlf_and_rejects_public_key() {
        let raw = "\u{feff}  some header\r\n-----BEGIN OPENSSH PRIVATE KEY-----\r\nabcd\r\n-----END OPENSSH PRIVATE KEY-----\r\nextra";
        let res = prepare_private_key_pem(raw).unwrap();
        assert_eq!(
            res,
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabcd\n-----END OPENSSH PRIVATE KEY-----\n"
        );

        let err = prepare_private_key_pem("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA test").unwrap_err();
        assert!(err.contains("публичный"));
    }

    #[test]
    fn converts_ppk_v3_ed25519_to_openssh_pem() {
        let mut pub_blob = Vec::new();
        super::push_ssh_str(&mut pub_blob, b"ssh-ed25519");
        super::push_ssh_str(&mut pub_blob, &[11u8; 32]);

        let mut priv_blob = Vec::new();
        super::push_ssh_str(&mut priv_blob, &[22u8; 32]);

        let ppk = format!(
            "PuTTY-User-Key-File-3: ssh-ed25519\n\
             Encryption: none\n\
             Comment: test-ed25519\n\
             Public-Lines: 1\n\
             {}\n\
             Private-Lines: 1\n\
             {}\n\
             Private-MAC: 0000\n",
            base64_encode(&pub_blob),
            base64_encode(&priv_blob)
        );

        let pem = prepare_private_key_pem(&ppk).unwrap();
        assert!(pem.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\n"));
        assert!(pem.ends_with("-----END OPENSSH PRIVATE KEY-----\n"));

        let b64_body: String = pem
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let decoded = base64_decode(&b64_body).unwrap();
        assert!(decoded.starts_with(b"openssh-key-v1\0"));
    }
}
// === END: [2026-12-01] Конвертер PuTTY .ppk (v2/v3) -> OpenSSH PEM и нормализация приватных ключей ===
