//! 整机备份里的 WebDAV 同步配置：`[webdav_sync]` 段的剥离、合并与可选口令加密。
//!
//! 小鹤的同步配置没有独立文件，它就是用户层 `config.toml` 里的 `[webdav_sync]` 段
//! （服务器地址、账号、应用密码、云目录、同步根、四组黑白名单）。整机备份默认不把
//! 这段明文塞进 `config/config.toml`，而是按需单独写一个 `sync` 条目：
//!
//! - 不勾选「包含同步配置」：剥掉该段，包里没有任何同步凭据；
//! - 勾选但不设口令：写 `config/webdav_sync.toml`（type=`sync`, meta.encrypted=false）；
//! - 勾选并设口令：写 `config/webdav_sync.toml.enc`（type=`sync`, meta.encrypted=true），
//!   用 Argon2id + XChaCha20-Poly1305 加密，与 `wind-sync::link` 同一套参数口径。
//!
//! 旧备份（`config/config.toml` 里直接带 `[webdav_sync]`、无 `sync` 条目）仍按原样还原，
//! 保持向后兼容。

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use getrandom::getrandom;

pub const MIN_PASSPHRASE_CHARS: usize = 8;

/// 备份包内同步配置条目名（明文 / 加密）。
pub const SYNC_ENTRY_PLAIN: &str = "config/webdav_sync.toml";
pub const SYNC_ENTRY_ENC: &str = "config/webdav_sync.toml.enc";

const SECTION_HEADER: &str = "[webdav_sync]";
const ENC_PREFIX: &str = "windinput-sync-cfg#e1.";
const AAD: &[u8] = b"windinput-backup-sync-e1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KDF_MEM_KIB: u32 = 64 * 1024;
const KDF_TIME: u32 = 3;
const KDF_LANES: u32 = 1;

const B64: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::RequireNone),
);

/// TOML 段头行（`[foo]` / `[[foo]]`）的段名，非段头返回 `None`。
fn section_header_name(line: &str) -> Option<&str> {
    let t = line.trim();
    if t.starts_with("[[") && t.ends_with("]]") {
        return Some(t[2..t.len() - 2].trim());
    }
    if t.starts_with('[') && t.ends_with(']') {
        return Some(t[1..t.len() - 1].trim());
    }
    None
}

/// 从 `config.toml` 文本中剥出 `[webdav_sync]` 段，返回 `(剩余配置, 段原文)`。
/// 逐行处理以保留其余段的注释与排版，不做整文件 TOML 解析再序列化。
pub fn split_webdav_sync(config: &str) -> (String, Option<String>) {
    let mut rest = String::with_capacity(config.len());
    let mut sync = String::new();
    let mut in_sync = false;
    let mut found = false;
    for line in config.split_inclusive('\n') {
        if section_header_name(line).is_some() {
            if in_sync {
                in_sync = false;
            } else if line.trim() == SECTION_HEADER {
                in_sync = true;
                found = true;
            }
        }
        if in_sync {
            sync.push_str(line);
        } else {
            rest.push_str(line);
        }
    }
    (rest, found.then_some(sync))
}

/// 把 `[webdav_sync]` 段写回 `config.toml`：替换已有段，或追加到末尾（确保段间空行）。
pub fn merge_webdav_sync(config: &str, sync: &str) -> String {
    let (base, _) = split_webdav_sync(config);
    let mut sync_text = sync.trim_end_matches(['\r', '\n']).to_string();
    if !sync_text.trim_start().starts_with(SECTION_HEADER) {
        sync_text = format!("{SECTION_HEADER}\n{sync_text}");
    }
    let mut out = base.trim_end_matches(['\r', '\n']).to_string();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(&sync_text);
    out.push('\n');
    out
}

/// 是否为空口令（含全空白）。
pub fn passphrase_of(p: Option<&str>) -> Option<&str> {
    p.map(str::trim).filter(|p| !p.is_empty())
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom(&mut out).expect("系统随机数不可用");
    out
}

fn derive(passphrase: &str, salt: &[u8]) -> [u8; 32] {
    let params = Params::new(KDF_MEM_KIB, KDF_TIME, KDF_LANES, Some(32)).expect("参数为常量");
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut out)
        .expect("盐长与输出长为常量");
    out
}

/// 用口令加密同步配置段文本；返回带版本前缀的 base64url 串。
pub fn encrypt(text: &str, passphrase: &str) -> String {
    let salt = random_bytes::<SALT_LEN>();
    let nonce = random_bytes::<NONCE_LEN>();
    let key = derive(passphrase, &salt);
    let ct = XChaCha20Poly1305::new((&key).into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: text.as_bytes(),
                aad: AAD,
            },
        )
        .expect("XChaCha20-Poly1305 加密不会失败");
    let mut raw = Vec::with_capacity(SALT_LEN + NONCE_LEN + ct.len());
    raw.extend_from_slice(&salt);
    raw.extend_from_slice(&nonce);
    raw.extend_from_slice(&ct);
    format!("{ENC_PREFIX}{}", B64.encode(&raw))
}

/// 解开加密的同步配置段；口令错误或文本损坏均返回错误。
pub fn decrypt(payload: &str, passphrase: &str) -> anyhow::Result<String> {
    let body = payload
        .strip_prefix(ENC_PREFIX)
        .ok_or_else(|| anyhow::anyhow!("同步配置加密格式无法识别"))?;
    let raw = B64
        .decode(body)
        .map_err(|_| anyhow::anyhow!("同步配置密文已损坏"))?;
    if raw.len() < SALT_LEN + NONCE_LEN + 16 {
        anyhow::bail!("同步配置密文不完整");
    }
    let (salt, rest) = raw.split_at(SALT_LEN);
    let (nonce, ct) = rest.split_at(NONCE_LEN);
    let key = derive(passphrase, salt);
    let text = XChaCha20Poly1305::new((&key).into())
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: AAD })
        .map_err(|_| anyhow::anyhow!("同步配置口令错误或密文已损坏"))?;
    String::from_utf8(text).map_err(|_| anyhow::anyhow!("同步配置解密后不是合法 UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_merge_webdav_sync_roundtrip() {
        let cfg = "# 顶部注释\nversion = 1\n\n[webdav_sync]\nserver_url = \"https://dav.example.com/\"\nusername = \"me\"\npassword = \"secret\"\n\n[other]\nfoo = 1\n";
        let (rest, sync) = split_webdav_sync(cfg);
        let sync = sync.expect("应剥出同步段");
        assert!(sync.contains("password = \"secret\""));
        assert!(!rest.contains("webdav_sync"));
        assert!(rest.contains("[other]"));
        assert!(rest.contains("# 顶部注释"));
        let merged = merge_webdav_sync(&rest, &sync);
        assert!(merged.contains("[webdav_sync]\n"));
        assert!(merged.contains("password = \"secret\""));
        assert!(merged.contains("[other]\n"));
    }

    #[test]
    fn split_absent_sync_returns_none() {
        let cfg = "version = 1\n\n[other]\nfoo = 1\n";
        let (rest, sync) = split_webdav_sync(cfg);
        assert!(sync.is_none());
        assert_eq!(rest, cfg);
    }

    #[test]
    fn encrypt_decrypt_roundtrip_and_bad_passphrase() {
        let text = "[webdav_sync]\nusername = \"me\"\npassword = \"secret\"\n";
        let enc = encrypt(text, "correct horse battery staple");
        assert!(enc.starts_with(ENC_PREFIX));
        assert!(!enc.contains("secret"));
        assert_eq!(decrypt(&enc, "correct horse battery staple").unwrap(), text);
        assert!(decrypt(&enc, "wrong passphrase").is_err());
    }
}
