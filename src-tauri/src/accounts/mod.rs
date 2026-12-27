//! Local platform accounts vault and pure-Rust RFC 6238 TOTP (2FA) generator.
//! Passwords and Base32 TOTP secrets are Windows DPAPI-encrypted on disk and never rendered in DOM.
use crate::core::vault::Result;
use crate::core::{clock::now, validation::label};
use crate::network::address::valid;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_ACCOUNTS: usize = 2000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct PlatformAccount {
    pub id: String,
    pub profile_id: u32,
    pub platform: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub totp_secret: String,
    pub note: String,
    pub updated: u64,
    #[serde(default)]
    pub updated_ms: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAccountView {
    pub id: String,
    pub profile_id: u32,
    pub platform: String,
    pub url: String,
    pub username: String,
    pub has_password: bool,
    pub has_totp: bool,
    pub note: String,
    pub updated: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpPreview {
    pub code: String,
    pub remaining: u8,
    pub period: u8,
}

impl PlatformAccount {
    pub fn new_id() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        format!(
            "acc-{}-{}-{}",
            now(),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn normalize(&mut self) -> Result<()> {
        if self.id.trim().is_empty() {
            self.id = Self::new_id();
        } else {
            self.id = label(&self.id, 64, true)?;
        }
        self.platform = label(&self.platform, 40, true)?;
        self.username = label(&self.username, 160, true)?;
        self.url = label(&self.url, 512, false)?;
        if !self.url.is_empty() && !valid(&self.url) {
            return Err("账号登录网址需以 http:// 或 https:// 开头".into());
        }
        if self.password.chars().count() > 256 || self.password.chars().any(char::is_control) {
            return Err("账号密码不能超过 256 个字符且不能包含控制字符".into());
        }
        self.note = label(&self.note, 180, false)?;
        let raw_totp = self.totp_secret.trim();
        if raw_totp.is_empty() {
            self.totp_secret.clear();
        } else {
            let cleaned = extract_totp_secret(raw_totp)?;
            decode_base32(&cleaned)?;
            self.totp_secret = cleaned;
        }
        Ok(())
    }

    pub fn effective_updated_ms(&self) -> i64 {
        if self.updated_ms > 0 {
            self.updated_ms
        } else {
            (self.updated as i64).saturating_mul(1000)
        }
    }

    pub fn masked(&self) -> PlatformAccountView {
        PlatformAccountView {
            id: self.id.clone(),
            profile_id: self.profile_id,
            platform: self.platform.clone(),
            url: self.url.clone(),
            username: self.username.clone(),
            has_password: !self.password.is_empty(),
            has_totp: !self.totp_secret.is_empty(),
            note: self.note.clone(),
            updated: self.updated,
        }
    }
}

pub fn extract_totp_secret(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("2FA 密钥不能为空".into());
    }
    let source = if trimmed.to_ascii_lowercase().starts_with("otpauth://") {
        let parsed = url::Url::parse(trimmed).map_err(|_| "无效的 otpauth:// 2FA 链接")?;
        if !parsed
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("totp"))
        {
            return Err("目前仅支持 otpauth://totp 类型的 2FA 密钥".into());
        }
        parsed
            .query_pairs()
            .find_map(|(k, v)| k.eq_ignore_ascii_case("secret").then(|| v.into_owned()))
            .ok_or("otpauth 链接中缺少 secret 参数")?
    } else {
        trimmed.to_owned()
    };
    let cleaned: String = source
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\t' | '\r' | '\n'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if cleaned.len() < 8 || cleaned.len() > 256 {
        return Err("2FA Base32 密钥长度应为 8～256 位".into());
    }
    Ok(cleaned)
}

pub fn decode_base32(input: &str) -> Result<Vec<u8>> {
    let trimmed = input.trim().trim_end_matches('=');
    if trimmed.is_empty() {
        return Err("2FA Base32 密钥为空".into());
    }
    let mut out = Vec::with_capacity(trimmed.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for b in trimmed.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a',
            b'2'..=b'7' => b - b'2' + 26,
            b' ' | b'-' => continue,
            _ => return Err("2FA 密钥包含无效的 Base32 字符（仅支持 A-Z 与 2-7）".into()),
        };
        buffer = (buffer << 5) | u32::from(val);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if out.is_empty() {
        return Err("2FA Base32 密钥无效".into());
    }
    Ok(out)
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut bytes = data.to_vec();
    let bits = (bytes.len() as u64) * 8;
    bytes.push(0x80);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend_from_slice(&bits.to_be_bytes());
    let mut h = [
        0x67452301u32,
        0xefcdab89,
        0x98badcfe,
        0x10325476,
        0xc3d2e1f0,
    ];
    for chunk in bytes.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (dst, word) in w.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *dst = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.into_iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a827999),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            [a, b, c, d, e] = [next, a, b.rotate_left(30), c, d];
        }
        for (state, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *state = state.wrapping_add(v);
        }
    }
    let mut out = [0u8; 20];
    for (slot, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *slot = word.to_be_bytes();
    }
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= block[i];
        opad[i] ^= block[i];
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha1(&inner);
    let mut outer = [0u8; 84];
    outer[..64].copy_from_slice(&opad);
    outer[64..].copy_from_slice(&inner_hash);
    sha1(&outer)
}

pub fn hotp_code(key: &[u8], counter: u64, digits: u32) -> String {
    let digest = hmac_sha1(key, &counter.to_be_bytes());
    let offset = usize::from(digest[19] & 0x0f);
    let binary = (u32::from(digest[offset] & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    let modulo = 10u32.pow(digits);
    format!("{:0width$}", binary % modulo, width = digits as usize)
}

pub fn totp_code(secret: &str, unix_secs: u64) -> Result<TotpPreview> {
    let cleaned = extract_totp_secret(secret)?;
    let key = decode_base32(&cleaned)?;
    let step = unix_secs / 30;
    let remaining = (30 - (unix_secs % 30)) as u8;
    Ok(TotpPreview {
        code: hotp_code(&key, step, 6),
        remaining,
        period: 30,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4226_and_rfc6238_vectors() {
        let key = b"12345678901234567890";
        for (counter, want) in [
            (0, "755224"),
            (1, "287082"),
            (2, "359152"),
            (3, "969429"),
            (9, "520489"),
        ] {
            assert_eq!(hotp_code(key, counter, 6), want);
        }
        let b32 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        for (t, want, rem) in [
            (59, "287082", 1),
            (1111111109, "081804", 1),
            (1111111111, "050471", 29),
            (1234567890, "005924", 30),
        ] {
            let p = totp_code(b32, t).unwrap();
            assert_eq!(p.code, want);
            assert_eq!(p.remaining, rem);
        }
    }

    #[test]
    fn otpauth_and_masked_view() {
        let mut acc = PlatformAccount {
            platform: "Amazon US".into(),
            url: "https://sellercentral.amazon.com/".into(),
            username: "ops@luma.dev".into(),
            password: "UltraSecretPassword!".into(),
            totp_secret: "otpauth://totp/Amazon:ops?secret=jbsw-y3dp-ehpk-3pxp".into(),
            note: "主店".into(),
            ..Default::default()
        };
        acc.normalize().unwrap();
        assert_eq!(acc.totp_secret, "JBSWY3DPEHPK3PXP");
        let json = serde_json::to_string(&acc.masked()).unwrap();
        assert!(!json.contains("UltraSecretPassword!"));
        assert!(!json.contains("JBSWY3DPEHPK3PXP"));
    }
}
