//! Current-user Windows DPAPI protection for local credentials and optional encrypted backups.
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::c_void,
    io, ptr, slice,
    sync::{Mutex, OnceLock},
};
use zeroize::Zeroize;

pub use super::Result;

pub const PREFIX: &str = "dpapi:v1:";
const FORMAT: &str = "LumaBrowse/encrypted-backup-v1";
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 1;
const MAX_CACHE_ENTRIES: usize = 4096;

fn dpapi_cache() -> &'static Mutex<HashMap<[u8; 32], String>> {
    static CACHE: OnceLock<Mutex<HashMap<[u8; 32], String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_put(plain: &str, cipher: &str) {
    if plain.len() > 8192 || cipher.len() > 16 * 1024 {
        return;
    }
    let key: [u8; 32] = Sha256::digest(plain.as_bytes()).into();
    if let Ok(mut map) = dpapi_cache().lock() {
        if map.len() >= MAX_CACHE_ENTRIES && !map.contains_key(&key) {
            map.clear();
        }
        map.insert(key, cipher.to_owned());
    }
}

#[repr(C)]
struct Blob {
    len: u32,
    data: *mut u8,
}

// SAFETY: The declarations use the Windows ABI and repr(C) DATA_BLOB layout.
// All output buffers belong to the caller and must be released by LocalFree.
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}

// SAFETY: LocalFree is called once on the allocation returned by successful DPAPI operations.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

// Construct only from a successful Crypt[Un]protectData call with a non-null result.
struct DpapiOutput(Blob);

impl DpapiOutput {
    fn copy(&self) -> Result<Vec<u8>> {
        let len = self.0.len as usize;
        let mut result = Vec::new();
        result.try_reserve_exact(len)?;
        // SAFETY: DPAPI initialized len bytes. The successful reservation also
        // guarantees Rust can represent this byte count as one allocation.
        result.extend_from_slice(unsafe { slice::from_raw_parts(self.0.data, len) });
        Ok(result)
    }
}

impl Drop for DpapiOutput {
    fn drop(&mut self) {
        let len = self.0.len as usize;
        // SAFETY: this guard uniquely owns the successful LocalAlloc result.
        // Zero the initialized region before freeing it, including error exits.
        unsafe {
            if len <= isize::MAX as usize {
                slice::from_raw_parts_mut(self.0.data, len).zeroize();
            }
            LocalFree(self.0.data.cast());
        }
    }
}

fn dpapi(bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    fn input(bytes: &[u8]) -> Result<Blob> {
        Ok(Blob {
            len: bytes.len().try_into()?,
            data: bytes.as_ptr().cast_mut(),
        })
    }
    let data = input(bytes)?;
    let entropy = input(b"LumaBrowse-DPAPI-v1")?;
    let mut out = Blob {
        len: 0,
        data: ptr::null_mut(),
    };
    // SAFETY: DPAPI only reads borrowed input buffers during the synchronous call.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &data,
                ptr::null(),
                &entropy,
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                ptr::null_mut(),
                &entropy,
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if out.data.is_null() {
        return Err("DPAPI 未返回数据".into());
    }
    DpapiOutput(out).copy()
}

pub fn is_protected(s: &str) -> bool {
    s.starts_with(PREFIX)
}

pub fn protect_string(plain: &str) -> Result<String> {
    if plain.is_empty()
        || (is_protected(plain) && unprotect_string(plain).map(zeroize::Zeroizing::new).is_ok())
    {
        return Ok(plain.to_owned());
    }
    if plain.len() <= 8192
        && let Ok(map) = dpapi_cache().lock()
        && let Some(cached) = map.get(&<[u8; 32]>::from(Sha256::digest(plain.as_bytes())))
    {
        return Ok(cached.clone());
    }
    let cipher = format!(
        "{PREFIX}{}",
        STANDARD.encode(dpapi(plain.as_bytes(), true)?)
    );
    cache_put(plain, &cipher);
    Ok(cipher)
}

pub fn unprotect_string(stored: &str) -> Result<String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    let plain = String::from_utf8(dpapi(&STANDARD.decode(encoded)?, false)?).map_err(|e| {
        e.into_bytes().zeroize();
        "DPAPI 数据不是有效文本"
    })?;
    cache_put(&plain, stored);
    Ok(plain)
}

pub fn protect_proxy_if_secret(proxy: &str) -> Result<String> {
    if proxy.contains('@') {
        protect_string(proxy)
    } else {
        Ok(proxy.to_owned())
    }
}

pub fn unprotect_proxy_if_secret(stored: &str) -> Result<String> {
    unprotect_string(stored)
}

pub fn encrypt_backup_json(plain_json: &str) -> Result<String> {
    let payload = protect_string(plain_json)?;
    if !is_protected(&payload) {
        return Err("备份内容为空".into());
    }
    Ok(serde_json::json!({"format": FORMAT, "payload": payload}).to_string())
}

pub fn decrypt_backup_json(raw: &str) -> Result<(String, bool)> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}'))
        && value["format"] == FORMAT
    {
        let payload = value["payload"]
            .as_str()
            .filter(|s| is_protected(s))
            .ok_or("加密备份无效")?;
        return Ok((unprotect_string(payload)?, true));
    }
    Ok((raw.to_owned(), false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_text_dpapi_results_are_rejected_without_returning_bytes() -> Result<()> {
        let blob = dpapi(&[0xff, 0xfe, 0x80], true)?;
        let stored = format!("{PREFIX}{}", STANDARD.encode(blob));
        let error = unprotect_string(&stored).expect_err("invalid UTF-8");
        assert_eq!(error.to_string(), "DPAPI 数据不是有效文本");
        Ok(())
    }

    #[test]
    fn malformed_secret_markers_still_get_encrypted() -> Result<()> {
        for raw in ["dpapi:v1:private-text", "http://user:private-text@invalid"] {
            let stored = if raw.contains('@') {
                protect_proxy_if_secret(raw)?
            } else {
                protect_string(raw)?
            };
            assert!(!stored.contains("private-text"));
            assert_eq!(unprotect_string(&stored)?, raw);
        }
        Ok(())
    }
    #[test]
    fn dpapi_round_trip_and_backup_envelope() -> Result<()> {
        let secret = "中文\0Secret#2026!";
        let cipher = protect_string(secret)?;
        assert!(is_protected(&cipher));
        assert_eq!(protect_string(&cipher)?, cipher);
        assert_eq!(unprotect_string(&cipher)?, secret);
        assert_eq!(protect_string("")?, "");
        assert!(unprotect_string("dpapi:v1:YWJj").is_err());

        let proxy = "socks5://alice:supersecret@127.0.0.1:1080";
        let protected_proxy = protect_proxy_if_secret(proxy)?;
        assert!(is_protected(&protected_proxy));
        assert_eq!(unprotect_proxy_if_secret(&protected_proxy)?, proxy);
        assert_eq!(
            protect_proxy_if_secret("http://127.0.0.1:8080")?,
            "http://127.0.0.1:8080"
        );

        let plain = r#"{"name":"私密窗口"}"#;
        let enc = encrypt_backup_json(plain)?;
        assert!(!enc.contains("私密窗口"));
        assert_eq!(decrypt_backup_json(&enc)?, (plain.to_owned(), true));
        assert_eq!(decrypt_backup_json(plain)?, (plain.to_owned(), false));
        Ok(())
    }
}
