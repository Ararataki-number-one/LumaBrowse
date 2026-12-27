//! Personal Workbench Apps & Plugin Host (100% pure-Rust MIT implementation).
//! Provides:
//! - Plugin registry & `luma-plugin.json` local manifest / web-tool management (`registry`)
//! - Universal Link & Media Downloader engine (`media_engine`, managing external `yt-dlp` / `ffmpeg` / `node`)
//! - 17-provider Cloud Drive aggregator & direct-link prober (`cloud_drive`)
//! - Unified streaming Transfer Queue manager (`transfers`)
//! - Zero-plaintext RAII `TempCookieFile` & ephemeral `ProxyBridge` helpers for isolated profile linkage
pub mod cloud_drive;
pub mod media_engine;
pub mod registry;
pub(crate) mod transfer_control;
pub mod transfers;

use crate::browser::{
    cdp,
    cookies::{self, CookieItem},
};
use crate::core::RecoverLock;
use crate::core::{context::AppState, vault::Result};
use crate::network::proxy_bridge::ProxyBridge;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;

static TEMP_COOKIE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Short-lived RAII Netscape `cookies.txt` file for passing isolated profile cookies
/// to external processes (such as `yt-dlp`) without ever exposing cookie plaintext to the
/// frontend DOM, activity logs, or persistent disk storage.
///
/// On `Drop`, the file contents are overwritten with zeroes before removal.
pub struct TempCookieFile {
    path: PathBuf,
    count: usize,
}

impl TempCookieFile {
    pub fn from_items(items: &[CookieItem]) -> Result<Option<Self>> {
        if items.is_empty() {
            return Ok(None);
        }
        let seq = TEMP_COOKIE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("luma-wb-ck-{pid}-{seq}-{nanos}.txt"));
        let content = cookies::to_netscape(items);
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        f.write_all(content.as_bytes())?;
        f.flush()?;
        drop(f);
        Ok(Some(Self {
            path,
            count: items.len(),
        }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn count(&self) -> usize {
        self.count
    }
}

impl Drop for TempCookieFile {
    fn drop(&mut self) {
        if let Ok(meta) = fs::metadata(&self.path) {
            let len = meta.len().min(4 * 1024 * 1024) as usize;
            if len > 0
                && let Ok(mut f) = OpenOptions::new().write(true).open(&self.path)
            {
                let zeros = vec![0u8; len];
                let _ = f.write_all(&zeros);
                let _ = f.flush();
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Loads cookies for an isolated profile (live CDP if running, otherwise DPAPI pending queue).
/// Returned plaintext `CookieItem`s stay strictly inside Rust RAM and MUST NEVER be logged or sent to DOM.
pub fn load_profile_cookies_in_memory(state: &AppState, profile_id: u32) -> Vec<CookieItem> {
    if profile_id == 0 {
        return Vec::new();
    }
    let cdp_port = state
        .sessions
        .lock()
        .or_recover()
        .get(&profile_id)
        .and_then(|s| s.cdp_port);
    if let Some(port) = cdp_port
        && let Ok(live) = cdp::get_cookies(port)
        && !live.is_empty()
    {
        return live;
    }
    cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default()
}

pub fn create_temp_cookie_file_for_profile(
    state: &AppState,
    profile_id: u32,
) -> Result<Option<TempCookieFile>> {
    if profile_id == 0 {
        return Ok(None);
    }
    let items = load_profile_cookies_in_memory(state, profile_id);
    TempCookieFile::from_items(&items)
}

/// Builds an in-memory HTTP `Cookie` request header from `items` matching `target_url`.
/// Strictly enforces scheme (`Secure`), host/subdomain boundary (RFC 6265), path prefix, and expiry
/// so cookies never leak to unrelated hosts.
pub fn cookie_header_from_items(items: &[CookieItem], target_url: &str) -> Option<String> {
    let parsed = Url::parse(target_url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let path = parsed.path();
    let is_https = parsed.scheme().eq_ignore_ascii_case("https");
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let mut pairs = Vec::new();
    for c in items {
        if c.secure && !is_https {
            continue;
        }
        if let Some(exp) = c.expires
            && exp > 0.0
            && exp < now_secs
        {
            continue;
        }
        let dom = c.domain.trim_start_matches('.').to_ascii_lowercase();
        if dom.is_empty() {
            continue;
        }
        let host_ok = if c.domain.starts_with('.') {
            host == dom || host.ends_with(&format!(".{dom}"))
        } else {
            host == dom
        };
        if !host_ok {
            continue;
        }
        let cpath = if c.path.is_empty() { "/" } else { &c.path };
        if !path.starts_with(cpath) {
            continue;
        }
        pairs.push(format!("{}={}", c.name, c.value));
    }
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

/// Builds an in-memory HTTP `Cookie` request header matching `target_url` from an isolated profile.
pub fn build_cookie_header_for_url(
    state: &AppState,
    profile_id: u32,
    target_url: &str,
) -> Option<String> {
    if profile_id == 0 {
        return None;
    }
    let items = load_profile_cookies_in_memory(state, profile_id);
    cookie_header_from_items(&items, target_url)
}

/// RAII guard for short-lived `ProxyBridge` instances used by workbench downloads & probes.
/// Guarantees clean local listener shutdown on normal completion, error, or panic unwind.
pub struct ProxyBridgeGuard {
    bridge: Option<ProxyBridge>,
}

impl ProxyBridgeGuard {
    pub fn new(bridge: ProxyBridge) -> Self {
        Self {
            bridge: Some(bridge),
        }
    }

    pub fn local_url(&self) -> String {
        self.bridge
            .as_ref()
            .map(ProxyBridge::local_url)
            .unwrap_or_default()
    }
}

impl Drop for ProxyBridgeGuard {
    fn drop(&mut self) {
        if let Some(bridge) = self.bridge.take() {
            bridge.shutdown();
        }
    }
}

/// Creates a short-lived local `ProxyBridgeGuard` for a workbench operation:
/// - `profile_id == 0`: Direct mode (`""`, auto-follows Windows system proxy with safe fallback)
/// - `profile_id > 0`: Uses that profile's exact proxy configuration (strictly isolated if proxy is set,
///   never exposing proxy credentials to CLI arguments or logs!)
pub fn start_profile_proxy_bridge(
    state: &AppState,
    profile_id: u32,
) -> Result<(ProxyBridgeGuard, String)> {
    let (raw_proxy, profile_name) = if profile_id == 0 {
        (String::new(), "本机网络（系统代理）".to_owned())
    } else {
        let lib = state.library.read().or_recover();
        let p = lib.get(profile_id)?;
        (p.config.proxy.clone(), p.config.name.clone())
    };
    let bridge = ProxyBridge::start(&raw_proxy)?;
    Ok((ProxyBridgeGuard::new(bridge), profile_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_cookie_file_writes_netscape_and_zeroes_on_drop() {
        let items = vec![CookieItem {
            name: "SESSION_SECRET".into(),
            value: "SUPER_SENSITIVE_TOKEN_9981".into(),
            domain: ".example.com".into(),
            path: "/".into(),
            expires: Some(2_900_000_000.0),
            http_only: true,
            secure: true,
            same_site: "lax".into(),
        }];
        let saved_path: PathBuf;
        {
            let guard = TempCookieFile::from_items(&items)
                .unwrap()
                .expect("should create temp cookie file");
            saved_path = guard.path().to_path_buf();
            assert_eq!(guard.count(), 1);
            assert!(saved_path.is_file());
            let body = fs::read_to_string(&saved_path).unwrap();
            assert!(body.contains("# Netscape HTTP Cookie File"));
            assert!(body.contains("#HttpOnly_.example.com"));
            assert!(body.contains("SUPER_SENSITIVE_TOKEN_9981"));
        }
        // Strictly wiped & physically deleted on Drop
        assert!(
            !saved_path.exists(),
            "TempCookieFile MUST be deleted immediately on Drop"
        );
    }

    #[test]
    fn temp_cookie_file_deletes_on_panic_unwind() {
        let items = vec![CookieItem {
            name: "PANIC_SECRET".into(),
            value: "MUST_VANISH_ON_UNWIND".into(),
            domain: ".pan.example.com".into(),
            path: "/".into(),
            expires: None,
            http_only: true,
            secure: false,
            same_site: "lax".into(),
        }];
        let shared_path = std::sync::Arc::new(std::sync::Mutex::new(PathBuf::new()));
        let path_for_closure = shared_path.clone();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let guard = TempCookieFile::from_items(&items)
                .unwrap()
                .expect("should create temp cookie file");
            *path_for_closure.lock().or_recover() = guard.path().to_path_buf();
            assert!(guard.path().is_file());
            panic!("simulated panic during media download");
        }));
        assert!(res.is_err());
        let saved_path = shared_path.lock().or_recover().clone();
        assert!(!saved_path.as_os_str().is_empty());
        assert!(
            !saved_path.exists(),
            "TempCookieFile MUST be wiped and removed even on panic unwind"
        );
    }

    #[test]
    fn cookie_header_strictly_isolates_unrelated_hosts_and_schemes() {
        let items = vec![
            CookieItem {
                name: "BDUSS".into(),
                value: "secret-baidu".into(),
                domain: ".baidu.com".into(),
                path: "/".into(),
                expires: Some(4_000_000_000.0),
                http_only: true,
                secure: true,
                same_site: "lax".into(),
            },
            CookieItem {
                name: "EXACT_HOST".into(),
                value: "only-root".into(),
                domain: "dl.example.com".into(),
                path: "/files".into(),
                expires: None,
                http_only: false,
                secure: false,
                same_site: "lax".into(),
            },
        ];
        // Subdomain match on HTTPS succeeds
        assert_eq!(
            cookie_header_from_items(&items, "https://pan.baidu.com/s/abc").as_deref(),
            Some("BDUSS=secret-baidu")
        );
        // Secure cookie NEVER sent over plain HTTP
        assert_eq!(
            cookie_header_from_items(&items, "http://pan.baidu.com/s/abc"),
            None
        );
        // Lookalike domain NEVER receives cookie
        assert_eq!(
            cookie_header_from_items(&items, "https://evilbaidu.com/s/abc"),
            None
        );
        // Host-only cookie matches exact host + path, not subdomain or different path
        assert_eq!(
            cookie_header_from_items(&items, "http://dl.example.com/files/a.zip").as_deref(),
            Some("EXACT_HOST=only-root")
        );
        assert_eq!(
            cookie_header_from_items(&items, "http://sub.dl.example.com/files/a.zip"),
            None
        );
        assert_eq!(
            cookie_header_from_items(&items, "http://dl.example.com/other/a.zip"),
            None
        );
    }
}
