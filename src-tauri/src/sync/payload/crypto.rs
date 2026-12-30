use super::cookies::normalize_synced_cookies;
use super::types::{
    BUNDLE_SCHEMA_V2, ENV_SCHEMA_V2, LpenvBundle, MAX_LPENV_BYTES, MAX_LPENV_CIPHERTEXT_BYTES,
    MAX_LPENV_GZIP_BYTES, MAX_LPENV_RAW_JSON_BYTES,
};
use crate::sync::node::SyncResult;
use age::secrecy::SecretString;
use flate2::Compression;
use flate2::bufread::GzDecoder;
use flate2::write::GzEncoder;
use std::io::{Read, Write};
use std::str::FromStr;

pub(super) struct LimitedWriter(usize, pub(super) zeroize::Zeroizing<Vec<u8>>);
impl LimitedWriter {
    pub(super) fn new(limit: usize) -> Self {
        Self(limit, zeroize::Zeroizing::default())
    }
}
impl Write for LimitedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.0 - self.1.len() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::FileTooLarge,
                "lpenv_size_limit",
            ));
        }
        self.1.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(in crate::sync) fn bundle_bytes(
    bundle: &LpenvBundle,
) -> SyncResult<zeroize::Zeroizing<Vec<u8>>> {
    let mut out = LimitedWriter::new(MAX_LPENV_RAW_JSON_BYTES);
    serde_json::to_writer(&mut out, bundle)?;
    Ok(out.1)
}
pub fn read_bundle(path: &str) -> SyncResult<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_LPENV_BYTES as u64 {
        return Err("lpenv_ciphertext_limit".into());
    }
    let mut out = Vec::new();
    file.take(MAX_LPENV_BYTES as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() > MAX_LPENV_BYTES {
        return Err("lpenv_ciphertext_limit".into());
    }
    Ok(out)
}

/// Encrypts an `LpenvBundle` via gzip + standard `age 0.13` (passphrase scrypt OR X25519/PQ key).
pub fn encrypt_lpenv_bundle(
    bundle: &LpenvBundle,
    passphrase: Option<&str>,
    recipient_pubkey: Option<&str>,
    armored: bool,
) -> SyncResult<Vec<u8>> {
    let pass = passphrase.map(str::trim).filter(|s| !s.is_empty());
    let pubkey = recipient_pubkey.map(str::trim).filter(|s| !s.is_empty());

    if pass.is_none() && pubkey.is_none() {
        return Err("导出 .lpenv 必须提供加密口令或对端 age 公钥".into());
    }
    if pass.is_some() && pubkey.is_some() {
        return Err("标准 age 格式不支持同时混用口令与公钥接收者，请二选一".into());
    }

    let json_bytes = bundle_bytes(bundle)?;
    encrypt_lpenv_json(&json_bytes, pass, pubkey, armored)
}

/// Encode a validated, size-checked bundle. Offline and cloud use the same wire format.
pub(in crate::sync) fn encrypt_lpenv_json(
    json_bytes: &[u8],
    pass: Option<&str>,
    pubkey: Option<&str>,
    armored: bool,
) -> SyncResult<Vec<u8>> {
    if json_bytes.len() > MAX_LPENV_RAW_JSON_BYTES {
        return Err("lpenv_json_limit".into());
    }
    let mut gz = GzEncoder::new(
        LimitedWriter::new(MAX_LPENV_GZIP_BYTES),
        Compression::default(),
    );
    gz.write_all(json_bytes)?;
    let compressed = gz.finish()?.1;
    let mut out = LimitedWriter::new(MAX_LPENV_CIPHERTEXT_BYTES);
    let encryptor = if let Some(p) = pass {
        age::Encryptor::with_user_passphrase(SecretString::from(p.to_owned()))
    } else {
        let pk_str = pubkey.ok_or("缺少 age 公钥")?;
        let recipient: Box<dyn age::Recipient + Send> = if pk_str.starts_with("age1pq1") {
            Box::new(
                age::pq::Recipient::from_str(pk_str)
                    .map_err(|e| format!("无效的 age PQ 公钥：{e}"))?,
            )
        } else {
            #[allow(deprecated)]
            let classic = age::x25519::Recipient::from_str(pk_str)
                .map_err(|e| format!("无效的 age X25519 公钥：{e}"))?;
            Box::new(classic)
        };
        age::Encryptor::with_recipients(std::iter::once(recipient.as_ref() as &dyn age::Recipient))
            .map_err(|e| format!("初始化 age 加密器失败：{e}"))?
    };

    if armored {
        let armor_writer =
            age::armor::ArmoredWriter::wrap_output(&mut out, age::armor::Format::AsciiArmor)?;
        let mut writer = encryptor.wrap_output(armor_writer)?;
        writer.write_all(&compressed)?;
        let armor_writer = writer.finish()?;
        armor_writer.finish()?;
    } else {
        let mut writer = encryptor.wrap_output(&mut out)?;
        writer.write_all(&compressed)?;
        writer.finish()?;
    }

    Ok(std::mem::take(&mut *out.1))
}

/// Decrypts a standard `age 0.13` (binary or ASCII-armored) + gzip `.lpenv` bundle.
pub fn decrypt_lpenv_bundle(
    raw: &[u8],
    passphrase: Option<&str>,
    identity_secret: Option<&str>,
) -> SyncResult<LpenvBundle> {
    if raw.is_empty() || raw.len() > MAX_LPENV_BYTES {
        return Err("lpenv_ciphertext_limit: 文件无效或超过 48 MiB".into());
    }

    let pass = passphrase.map(str::trim).filter(|s| !s.is_empty());
    let id_str = identity_secret.map(str::trim).filter(|s| !s.is_empty());
    if pass.is_none() && id_str.is_none() {
        return Err("解密 .lpenv 需要提供口令或对应的 age 私钥".into());
    }

    let mut identities: Vec<Box<dyn age::Identity>> = Vec::new();
    if let Some(p) = pass {
        identities.push(Box::new(age::scrypt::Identity::new(SecretString::from(
            p.to_owned(),
        ))));
    }
    if let Some(sec) = id_str {
        if sec.starts_with("AGE-SECRET-KEY-PQ-") {
            identities.push(Box::new(
                age::pq::Identity::from_str(sec).map_err(|e| format!("无效的 age PQ 私钥：{e}"))?,
            ));
        } else {
            identities.push(Box::new(
                age::x25519::Identity::from_str(sec)
                    .map_err(|e| format!("无效的 age X25519 私钥：{e}"))?,
            ));
        }
    }

    let is_armored = raw.starts_with(b"-----BEGIN AGE ENCRYPTED FILE-----");
    let mut compressed = zeroize::Zeroizing::new(Vec::new());
    let id_refs: Vec<&dyn age::Identity> = identities.iter().map(|b| b.as_ref()).collect();

    if is_armored {
        let armor = age::armor::ArmoredReader::new(raw);
        let decryptor =
            age::Decryptor::new(armor).map_err(|_| "不是有效的 age 加密 .lpenv 文件")?;
        let reader = decryptor
            .decrypt(id_refs.into_iter())
            .map_err(|_| "解密失败：口令或私钥不匹配")?;
        reader
            .take(MAX_LPENV_GZIP_BYTES as u64 + 1)
            .read_to_end(&mut compressed)?;
    } else {
        let decryptor = age::Decryptor::new(raw).map_err(|_| "不是有效的 age 加密 .lpenv 文件")?;
        let reader = decryptor
            .decrypt(id_refs.into_iter())
            .map_err(|_| "解密失败：口令或私钥不匹配")?;
        reader
            .take(MAX_LPENV_GZIP_BYTES as u64 + 1)
            .read_to_end(&mut compressed)?;
    }
    decode_payload(&compressed)
}

pub(super) fn decode_payload(compressed: &[u8]) -> SyncResult<LpenvBundle> {
    if compressed.is_empty() || compressed.len() > MAX_LPENV_GZIP_BYTES {
        return Err("lpenv_gzip_limit: 超过 32 MiB".into());
    }

    let mut gz = GzDecoder::new(compressed);
    let mut json_bytes = zeroize::Zeroizing::new(Vec::new());
    (&mut gz)
        .take(MAX_LPENV_RAW_JSON_BYTES as u64 + 1)
        .read_to_end(&mut json_bytes)?;
    if !gz.into_inner().is_empty() {
        return Err(".lpenv 压缩包包含多余数据".into());
    }
    parse_bundle_json(&json_bytes)
}

pub(super) fn parse_bundle_json(json_bytes: &[u8]) -> SyncResult<LpenvBundle> {
    if json_bytes.len() > MAX_LPENV_RAW_JSON_BYTES {
        return Err("lpenv_json_limit: 超过 32 MiB".into());
    }
    super::shape::check(json_bytes)?;
    let mut bundle: LpenvBundle = serde_json::from_slice(json_bytes)
        .map_err(|e| format!(".lpenv JSON 字段无效（行 {}，列 {}）", e.line(), e.column()))?;
    if bundle.schema != BUNDLE_SCHEMA_V2 {
        return Err("不支持的 .lpenv 版本".into());
    }
    let mut seen = std::collections::HashSet::with_capacity(bundle.environments.len());
    for env in &mut bundle.environments {
        if env.schema != ENV_SCHEMA_V2 {
            return Err("不支持的环境载荷版本".into());
        }
        let id = uuid::Uuid::parse_str(env.sync_uuid.trim()).map_err(|_| "无效的环境标识")?;
        if !seen.insert(id) {
            return Err("加密包包含重复的环境标识".into());
        }
        env.cookies = normalize_synced_cookies(std::mem::take(&mut env.cookies));
    }
    Ok(bundle)
}
