//! Cryptographic primitives for FZU evening roll-call protocol and optional local config import.
//!
//! Uses only workspace crates (`aes`, `aes_gcm`, `aead`, `cipher`, `base64`, `sha2`, `getrandom`)
//! plus pure-Rust RFC 1321 MD5 (for `Csrf-Value` header). Zero `.unwrap()` / `.expect()`, zero `unsafe`.

use aead::{Aead, KeyInit};
use aes::{Aes128Dec, Aes128Enc, Aes192Enc, Aes256Enc, Block as AesBlock};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{Engine, engine::general_purpose::STANDARD};
use cipher::{BlockCipherDecrypt, BlockCipherEncrypt};
use serde::Serialize;
use sha2::{Digest, Sha256};

const PARAMS_KEY: [u8; 16] = *b"apexinfoapexinfo";
const CSRF_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const FZU_SEALED_PREFIX: &str = "enc:v1:";

pub fn pkcs7_pad(data: &[u8], block: usize) -> Vec<u8> {
    let b = if block == 0 { 16 } else { block };
    let pad = b - (data.len() % b);
    let mut out = Vec::with_capacity(data.len() + pad);
    out.extend_from_slice(data);
    out.resize(data.len() + pad, pad as u8);
    out
}

pub fn pkcs7_unpad(data: &[u8], block: usize) -> Result<Vec<u8>, String> {
    let b = if block == 0 { 16 } else { block };
    if data.is_empty() || !data.len().is_multiple_of(b) {
        return Err("密文长度不是块大小的整数倍".into());
    }
    let Some(&pad_byte) = data.last() else {
        return Err("PKCS7 补位非法".into());
    };
    let pad = pad_byte as usize;
    if pad == 0 || pad > b || pad > data.len() {
        return Err("PKCS7 补位非法".into());
    }
    if data[data.len() - pad..].iter().any(|&x| x as usize != pad) {
        return Err("PKCS7 补位非法".into());
    }
    Ok(data[..data.len() - pad].to_vec())
}

/// Python `json.dumps(obj, separators=(",", ":"))` byte-compatible serializer (`ensure_ascii=True`).
pub fn py_marshal<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let raw = serde_json::to_string(value).map_err(|e| format!("JSON 序列化失败: {e}"))?;
    Ok(escape_non_ascii(&raw).into_bytes())
}

pub fn escape_non_ascii(s: &str) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        let code = ch as u32;
        if code < 0x80 {
            out.push(ch);
        } else if code <= 0xFFFF {
            out.push_str(&format!("\\u{code:04x}"));
        } else {
            let v = code - 0x10000;
            let hi = 0xD800 + (v >> 10);
            let lo = 0xDC00 + (v & 0x3FF);
            out.push_str(&format!("\\u{hi:04x}\\u{lo:04x}"));
        }
    }
    out
}

/// AES-128-CBC (KEY == IV == "apexinfoapexinfo") + PKCS7 + Base64.
pub fn encrypt_params<T: Serialize>(value: &T) -> Result<String, String> {
    let plain = py_marshal(value)?;
    encrypt_params_raw(&plain)
}

pub fn encrypt_params_raw(plain: &[u8]) -> Result<String, String> {
    let enc = Aes128Enc::new(&PARAMS_KEY.into());
    let padded = pkcs7_pad(plain, 16);
    let mut out = Vec::with_capacity(padded.len());
    let mut prev = PARAMS_KEY;
    for chunk in padded.as_chunks::<16>().0 {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let mut aes_block = AesBlock::from(block);
        enc.encrypt_block(&mut aes_block);
        let bytes: [u8; 16] = aes_block.into();
        out.extend_from_slice(&bytes);
        prev = bytes;
    }
    Ok(STANDARD.encode(out))
}

pub fn decrypt_params(b64: &str) -> Result<String, String> {
    let raw = STANDARD
        .decode(b64.trim())
        .map_err(|e| format!("base64 解码失败: {e}"))?;
    if raw.is_empty() || !raw.len().is_multiple_of(16) {
        return Err("密文长度不是块大小的整数倍".into());
    }
    let dec = Aes128Dec::new(&PARAMS_KEY.into());
    let mut out = Vec::with_capacity(raw.len());
    let mut prev = PARAMS_KEY;
    for chunk in raw.as_chunks::<16>().0 {
        let mut arr = [0u8; 16];
        arr.copy_from_slice(chunk);
        let mut aes_block = AesBlock::from(arr);
        dec.decrypt_block(&mut aes_block);
        let dec_bytes: [u8; 16] = aes_block.into();
        for i in 0..16 {
            out.push(dec_bytes[i] ^ prev[i]);
        }
        prev = arr;
    }
    let unpadded = pkcs7_unpad(&out, 16)?;
    String::from_utf8(unpadded).map_err(|e| format!("解密结果非 UTF-8: {e}"))
}

/// AES-ECB + PKCS7 for SSO password encryption (`croypto` key: 16/24/32 bytes).
pub fn encrypt_ecb_block(key: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    let padded = pkcs7_pad(plain, 16);
    let mut out = Vec::with_capacity(padded.len());
    match key.len() {
        16 => {
            let mut arr = [0u8; 16];
            arr.copy_from_slice(key);
            let enc = Aes128Enc::new(&arr.into());
            for chunk in padded.as_chunks::<16>().0 {
                let mut b = [0u8; 16];
                b.copy_from_slice(chunk);
                let mut ab = AesBlock::from(b);
                enc.encrypt_block(&mut ab);
                let bytes: [u8; 16] = ab.into();
                out.extend_from_slice(&bytes);
            }
        }
        24 => {
            let mut arr = [0u8; 24];
            arr.copy_from_slice(key);
            let enc = Aes192Enc::new(&arr.into());
            for chunk in padded.as_chunks::<16>().0 {
                let mut b = [0u8; 16];
                b.copy_from_slice(chunk);
                let mut ab = AesBlock::from(b);
                enc.encrypt_block(&mut ab);
                let bytes: [u8; 16] = ab.into();
                out.extend_from_slice(&bytes);
            }
        }
        32 => {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(key);
            let enc = Aes256Enc::new(&arr.into());
            for chunk in padded.as_chunks::<16>().0 {
                let mut b = [0u8; 16];
                b.copy_from_slice(chunk);
                let mut ab = AesBlock::from(b);
                enc.encrypt_block(&mut ab);
                let bytes: [u8; 16] = ab.into();
                out.extend_from_slice(&bytes);
            }
        }
        n => {
            return Err(format!(
                "AES 密钥长度非法（需 16/24/32 字节，croypto 解码为 {n} 字节）"
            ));
        }
    }
    Ok(out)
}

/// RFC 3986 unreserved percent-encoding matching `urllib.parse.quote(s, safe="")`.
pub fn percent_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Double percent-encoding expected by the upstream axios/Java endpoint.
pub fn encode_param(cipher: &str) -> String {
    percent_encode(&percent_encode(cipher))
}

/// Generate `(Csrf-Key, Csrf-Value)` headers for `sso.fzu.edu.cn/api/protected/sms/*`.
pub fn generate_csrf_headers() -> Result<(String, String), String> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| format!("系统随机数不可用: {e}"))?;
    let mut key = String::with_capacity(32);
    for b in buf {
        let idx = (b as usize) % CSRF_ALPHABET.len();
        key.push(CSRF_ALPHABET[idx] as char);
    }
    let val = compute_csrf_value(&key);
    Ok((key, val))
}

pub fn compute_csrf_value(key: &str) -> String {
    let b64 = STANDARD.encode(key.as_bytes());
    let half = b64.len() / 2;
    let combined = format!("{}{}{}", &b64[..half], b64, &b64[half..]);
    md5_hex(combined.as_bytes())
}

pub fn random_f64() -> f64 {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        return 0.5;
    }
    let v = u64::from_le_bytes(bytes) >> 11;
    (v as f64) * (1.0 / ((1u64 << 53) as f64))
}

pub fn random_hex(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    let _ = getrandom::fill(&mut buf);
    let mut out = String::with_capacity(byte_len * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Decrypt an `enc:v1:` field produced by `fzu-auto-checkin` (AES-256-GCM, key = SHA256("config\0" || secret.key)).
pub fn open_fzu_sealed(sealed: &str, secret_key_bytes: &[u8]) -> Result<String, String> {
    let Some(rest) = sealed.strip_prefix(FZU_SEALED_PREFIX) else {
        return Ok(sealed.to_owned());
    };
    let mut h = Sha256::new();
    h.update(b"config");
    h.update([0u8]);
    h.update(secret_key_bytes);
    let key: [u8; 32] = h.finalize().into();

    let raw = STANDARD
        .decode(rest.trim())
        .map_err(|e| format!("fzu 配置密文 Base64 非法: {e}"))?;
    if raw.len() < 12 + 16 {
        return Err("fzu 配置密文长度不足".into());
    }
    let cipher = Aes256Gcm::new(&key.into());
    let mut nonce_arr = [0u8; 12];
    nonce_arr.copy_from_slice(&raw[..12]);
    let nonce = Nonce::from(nonce_arr);
    let plain = cipher
        .decrypt(
            &nonce,
            aead::Payload {
                msg: &raw[12..],
                aad: FZU_SEALED_PREFIX.as_bytes(),
            },
        )
        .map_err(|_| "fzu 配置解密校验失败（secret.key 不匹配）".to_owned())?;
    String::from_utf8(plain).map_err(|e| format!("fzu 解密文本非 UTF-8: {e}"))
}

/// Pure-Rust RFC 1321 MD5 lowercase hex digest.
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) =
        (0x6745_2301u32, 0xefcd_ab89u32, 0x98ba_dcfe, 0x1032_5476u32);
    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *w = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}
