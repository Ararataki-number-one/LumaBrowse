//! Pure-Rust Portable In-App Auto-Updater for LumaBrowse (Windows x64 Portable Edition).
//!
//! Features:
//! - Dual-source manifest fetching (primary `raw.githubusercontent.com` static JSON to avoid
//!   GitHub API 60 req/hr rate limits, with automatic fallback to GitHub Releases API + `SHA256SUMS.txt`).
//! - Strict HTTPS domain whitelist re-validated on EVERY redirect hop (up to 5 hops).
//! - Automatic Windows System Proxy routing via short-lived `ProxyBridge::start("")`.
//! - Streaming download with live progress events (`app-update-progress`) and instant cancellation cleanup.
//! - Dual integrity verification: whole-ZIP SHA-256 + anti-ZipSlip/anti-bomb extraction (<=256 MiB) +
//!   internal `SHA256SUMS.txt` verification covering `LumaBrowse.exe`, `lumactl.exe`, and `WebView2Loader.dll`.
//! - Portable atomic file swap with automatic `.old` backup and full rollback on mid-swap failure.
//! - Transport-agnostic event callback (`UpdaterEventEmitter`) so `lumabrowse_lib` unit tests stay
//!   100% decoupled from `tauri::AppHandle`.

use crate::core::RecoverLock;
use std::cmp::Ordering as CmpOrdering;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use crate::browser::win32_layout;
use crate::core::model::now;
use crate::core::vault::Result;
use crate::extensions::hub::{reject_link, safe_component};
use crate::network::proxy_bridge::ProxyBridge;

/// Transport-agnostic UI event callback so `crate::updater` never imports `tauri::AppHandle`.
pub type UpdaterEventEmitter = Arc<dyn Fn(&str, Value) + Send + Sync>;

pub const PRIMARY_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/Ararataki-number-one/LumaBrowse/main/updates/latest.json";
pub const FALLBACK_GITHUB_RELEASE_URL: &str =
    "https://api.github.com/repos/Ararataki-number-one/LumaBrowse/releases/latest";

const OFFICIAL_REPO_PREFIX: &str = "/Ararataki-number-one/LumaBrowse/";
const OFFICIAL_API_PREFIX: &str = "/repos/Ararataki-number-one/LumaBrowse/";
const MAX_REDIRECT_HOPS: usize = 5;
const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const MAX_ZIP_EXTRACTED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ZIP_FILES: usize = 4_096;
const REQUIRED_PACKAGE_FILES: &[&str] = &["LumaBrowse.exe", "lumactl.exe", "WebView2Loader.dll"];
const UPDATE_USER_AGENT: &str = concat!("LumaBrowse/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub notes: String,
    pub download_url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: u64,
    pub percent: u8,
    pub stage: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateStatus {
    pub install_on_exit: bool,
    pub current_version: String,
    pub last_checked_at: u64,
    pub auto_check_updates: bool,
    pub skipped_version: String,
    pub available_update: Option<UpdateManifest>,
    pub update_available: bool,
    pub has_unskipped_update: bool,
    pub download_state: String,
    pub progress: Option<UpdateDownloadProgress>,
    pub staged_path: Option<String>,
    pub staged_version: Option<String>,
    pub install_dir_writable: bool,
    pub just_updated_from: Option<String>,
    pub running_profiles_count: usize,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug)]
struct UpdaterInnerState {
    install_on_exit: bool,
    staged_digest: Option<String>,
    available_update: Option<UpdateManifest>,
    download_state: String,
    progress: Option<UpdateDownloadProgress>,
    staged_path: Option<PathBuf>,
    staged_version: Option<String>,
    just_updated_from: Option<String>,
    last_error: Option<String>,
}

impl Default for UpdaterInnerState {
    fn default() -> Self {
        Self {
            install_on_exit: false,
            staged_digest: None,
            available_update: None,
            download_state: "idle".to_owned(),
            progress: None,
            staged_path: None,
            staged_version: None,
            just_updated_from: None,
            last_error: None,
        }
    }
}

/// Central thread-safe portable auto-updater manager held inside `AppState`.
pub struct UpdaterManager {
    inner: Mutex<UpdaterInnerState>,
    active_cancel: Mutex<Option<Arc<AtomicBool>>>,
    download_lock: tokio::sync::Mutex<()>,
}

impl Default for UpdaterManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdaterManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(UpdaterInnerState::default()),
            active_cancel: Mutex::new(None),
            download_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub fn set_just_updated_from(&self, old_version: Option<String>) {
        if let Ok(mut g) = self.inner.lock() {
            g.just_updated_from = old_version.filter(|s| !s.trim().is_empty());
        }
    }

    pub fn set_install_on_exit(&self, enabled: bool) {
        self.inner.lock().or_recover().install_on_exit = enabled;
    }
    /// Exit-mode is session-scoped and only a verified, still-current package can be applied.
    pub fn install_pending(
        &self,
        data_dir: &Path,
        install_dir: &Path,
        relaunch: bool,
    ) -> Result<bool> {
        let mut g = self.inner.lock().or_recover();
        if !relaunch && !g.install_on_exit {
            return Ok(false);
        }
        let (Some(root), Some(digest), Some(version)) =
            (&g.staged_path, &g.staged_digest, &g.staged_version)
        else {
            if relaunch {
                return Err("没有待安装更新".into());
            }
            return Ok(false);
        };
        if g.download_state != "ready"
            || !g
                .available_update
                .as_ref()
                .is_some_and(|m| m.version == *version)
        {
            return Err("已暂存版本不是当前更新".into());
        }
        spawn_portable_swap_helper(data_dir, install_dir, root, digest, relaunch)?;
        g.install_on_exit = false;
        g.download_state = "installing".into();
        Ok(true)
    }
    pub fn get_staged_info(&self) -> Option<(PathBuf, String)> {
        let g = self.inner.lock().ok()?;
        let path = g.staged_path.clone()?;
        let ver = g.staged_version.clone()?;
        Some((path, ver))
    }

    pub fn get_available_update(&self) -> Option<UpdateManifest> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.available_update.clone())
    }

    pub fn status_snapshot(
        &self,
        exe_dir: &Path,
        auto_check_updates: bool,
        skipped_version: &str,
        last_checked_at: u64,
        running_profiles_count: usize,
    ) -> AppUpdateStatus {
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let g = self.inner.lock().or_recover().clone();
        let update_available = g
            .available_update
            .as_ref()
            .is_some_and(|m| compare_semver(&m.version, &current_version) == CmpOrdering::Greater);
        let has_unskipped_update = update_available
            && g.available_update.as_ref().is_some_and(|m| {
                skipped_version.trim().is_empty()
                    || compare_semver(&m.version, skipped_version) != CmpOrdering::Equal
            });
        AppUpdateStatus {
            install_on_exit: g.install_on_exit,
            current_version,
            last_checked_at,
            auto_check_updates,
            skipped_version: skipped_version.to_owned(),
            available_update: g.available_update,
            update_available,
            has_unskipped_update,
            download_state: g.download_state,
            progress: g.progress,
            staged_path: g.staged_path.map(|p| p.display().to_string()),
            staged_version: g.staged_version,
            install_dir_writable: is_dir_writable(exe_dir),
            just_updated_from: g.just_updated_from,
            running_profiles_count,
            last_error: g.last_error,
        }
    }

    /// Checks for updates using the dual-source manifest strategy (or test loopback override).
    pub async fn check_now(&self) -> Result<UpdateManifest> {
        {
            let mut g = self.inner.lock().or_recover();
            if g.download_state == "idle" || g.download_state == "error" {
                g.download_state = "checking".to_owned();
            }
            g.last_error = None;
        }
        let manifest_override = test_manifest_url_override();
        let res = fetch_update_manifest(manifest_override.as_deref()).await;
        match res {
            Ok(manifest) => {
                let mut g = self.inner.lock().or_recover();
                let same_staged =
                    g.staged_version.as_deref().is_some_and(|v| {
                        compare_semver(v, &manifest.version) == CmpOrdering::Equal
                    }) && g.staged_path.as_ref().is_some_and(|p| p.is_dir());
                g.available_update = Some(manifest.clone());
                if g.download_state == "checking" || g.download_state == "error" {
                    g.download_state = if same_staged {
                        "ready".to_owned()
                    } else {
                        "idle".to_owned()
                    };
                }
                g.last_error = None;
                Ok(manifest)
            }
            Err(e) => {
                let msg = e.to_string();
                let mut g = self.inner.lock().or_recover();
                if g.download_state == "checking" {
                    g.download_state = "error".to_owned();
                }
                g.last_error = Some(msg.clone());
                Err(msg.into())
            }
        }
    }

    /// Cancels an active download (if any) so its `.part` and staging directory are wiped immediately.
    pub fn cancel_active_download(&self) -> bool {
        if let Ok(guard) = self.active_cancel.lock()
            && let Some(flag) = guard.as_ref()
        {
            flag.store(true, Ordering::Release);
            return true;
        }
        false
    }

    /// Streams, verifies (whole-ZIP SHA-256 + internal `SHA256SUMS.txt`), and stages the available update.
    pub async fn download_and_stage(
        &self,
        data_dir: &Path,
        emitter: Option<UpdaterEventEmitter>,
    ) -> Result<PathBuf> {
        let _dl_guard = self.download_lock.lock().await;
        let manifest = self
            .get_available_update()
            .ok_or("当前没有可下载的更新，请先检查更新")?;
        let current_version = env!("CARGO_PKG_VERSION");
        if compare_semver(&manifest.version, current_version) != CmpOrdering::Greater {
            return Err("当前已是最新版本，无需下载".into());
        }

        let cancel = Arc::new(AtomicBool::new(false));
        *self.active_cancel.lock().or_recover() = Some(cancel.clone());

        {
            let mut g = self.inner.lock().or_recover();
            g.staged_digest = None;
            g.download_state = "downloading".to_owned();
            g.last_error = None;
            g.staged_path = None;
            g.staged_version = None;
            g.progress = Some(UpdateDownloadProgress {
                downloaded_bytes: 0,
                total_bytes: (manifest.size_bytes > 0).then_some(manifest.size_bytes),
                speed_bytes_per_sec: 0,
                percent: 0,
                stage: "downloading".to_owned(),
            });
        }

        let allow_test_loopback = test_manifest_url_override().is_some();
        let emitter_cb = emitter.clone();
        let res = download_and_verify_update(
            data_dir,
            &manifest,
            allow_test_loopback,
            cancel.clone(),
            |prog| {
                if let Ok(mut g) = self.inner.lock() {
                    if prog.stage == "verifying" {
                        g.download_state = "verifying".to_owned();
                    }
                    g.progress = Some(prog.clone());
                }
                if let Some(ref emit) = emitter_cb
                    && let Ok(val) = serde_json::to_value(&prog)
                {
                    emit("app-update-progress", val);
                }
            },
        )
        .await;

        *self.active_cancel.lock().or_recover() = None;

        match res {
            Ok(staged_root) => {
                let path = staged_root.join("SHA256SUMS.txt");
                let digest = tokio::task::spawn_blocking(move || sha256_file(&path)).await??;
                let done_prog = UpdateDownloadProgress {
                    downloaded_bytes: manifest.size_bytes,
                    total_bytes: (manifest.size_bytes > 0).then_some(manifest.size_bytes),
                    speed_bytes_per_sec: 0,
                    percent: 100,
                    stage: "ready".to_owned(),
                };
                {
                    let mut g = self.inner.lock().or_recover();
                    g.download_state = "ready".to_owned();
                    g.staged_digest = Some(digest);
                    g.staged_path = Some(staged_root.clone());
                    g.staged_version = Some(manifest.version.clone());
                    g.progress = Some(done_prog.clone());
                    g.last_error = None;
                }
                if let Some(ref emit) = emitter
                    && let Ok(val) = serde_json::to_value(&done_prog)
                {
                    emit("app-update-progress", val);
                }
                Ok(staged_root)
            }
            Err(e) if cancel.load(Ordering::Acquire) || e.to_string() == "CANCELLED" => {
                {
                    let mut g = self.inner.lock().or_recover();
                    g.download_state = "idle".to_owned();
                    g.progress = None;
                    g.staged_path = None;
                    g.staged_version = None;
                    g.last_error = None;
                }
                if let Some(ref emit) = emitter {
                    emit(
                        "app-update-progress",
                        json!({
                            "downloadedBytes": 0,
                            "totalBytes": null,
                            "speedBytesPerSec": 0,
                            "percent": 0,
                            "stage": "cancelled"
                        }),
                    );
                }
                Err("已取消更新下载并清理临时文件".into())
            }
            Err(e) => {
                let msg = e.to_string();
                {
                    let mut g = self.inner.lock().or_recover();
                    g.download_state = "error".to_owned();
                    g.progress = None;
                    g.staged_path = None;
                    g.staged_version = None;
                    g.last_error = Some(msg.clone());
                }
                if let Some(ref emit) = emitter {
                    emit(
                        "app-update-progress",
                        json!({
                            "downloadedBytes": 0,
                            "totalBytes": null,
                            "speedBytesPerSec": 0,
                            "percent": 0,
                            "stage": "error",
                            "error": msg
                        }),
                    );
                }
                Err(msg.into())
            }
        }
    }
}

/// Returns the optional loopback test manifest URL ONLY when running under `#[cfg(test)]`
/// or `LUMA_TEST_BACKGROUND=1`, AND the URL strictly starts with `http://127.0.0.1:`.
pub fn test_manifest_url_override() -> Option<String> {
    if !(cfg!(test) || win32_layout::background_test_mode()) {
        return None;
    }
    let raw = std::env::var("LUMA_TEST_UPDATE_MANIFEST_URL").ok()?;
    let trimmed = raw.trim().to_owned();
    if trimmed.starts_with("http://127.0.0.1:") {
        Some(trimmed)
    } else {
        None
    }
}

/// Parses `--updated-from <version>` from process CLI arguments on startup.
pub fn parse_updated_from_arg<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let s = arg.as_ref();
        if let Some(rest) = s.strip_prefix("--updated-from=") {
            let clean = rest.trim();
            if !clean.is_empty() && clean.len() <= 64 {
                return Some(clean.to_owned());
            }
        } else if s == "--updated-from"
            && let Some(next) = iter.next()
        {
            let clean = next.as_ref().trim();
            if !clean.is_empty() && clean.len() <= 64 {
                return Some(clean.to_owned());
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSemver {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<String>,
}

fn parse_semver(raw: &str) -> ParsedSemver {
    let trimmed = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('+')
        .next()
        .unwrap_or_default();
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let mut nums = core.split('.').map(|part| {
        part.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    let prerelease = pre
        .map(|p| {
            p.split('.')
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    ParsedSemver {
        major,
        minor,
        patch,
        prerelease,
    }
}

/// Strict SemVer 2.0 comparison supporting leading `v` and pre-release tags.
pub fn compare_semver(a: &str, b: &str) -> CmpOrdering {
    let va = parse_semver(a);
    let vb = parse_semver(b);
    match (va.major, va.minor, va.patch).cmp(&(vb.major, vb.minor, vb.patch)) {
        CmpOrdering::Equal => {}
        ord => return ord,
    }
    match (va.prerelease.is_empty(), vb.prerelease.is_empty()) {
        (true, true) => CmpOrdering::Equal,
        (true, false) => CmpOrdering::Greater, // release > prerelease
        (false, true) => CmpOrdering::Less,
        (false, false) => {
            for (ia, ib) in va.prerelease.iter().zip(vb.prerelease.iter()) {
                let ord = match (ia.parse::<u64>(), ib.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => CmpOrdering::Less,
                    (Err(_), Ok(_)) => CmpOrdering::Greater,
                    (Err(_), Err(_)) => ia.cmp(ib),
                };
                if ord != CmpOrdering::Equal {
                    return ord;
                }
            }
            va.prerelease.len().cmp(&vb.prerelease.len())
        }
    }
}

/// Validates a URL against LumaBrowse's strict official HTTPS domain & path whitelist.
/// Only allows `http://127.0.0.1:<port>/...` when `allow_test_loopback == true`.
pub fn validate_update_url(raw: &str, allow_test_loopback: bool) -> Result<Url> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| "更新地址格式无效")?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("更新地址不允许包含认证凭据".into());
    }
    if parsed
        .path_segments()
        .is_some_and(|mut segs| segs.any(|s| s == ".." || s.contains('\\')))
    {
        return Err("更新地址路径包含非法目录穿越".into());
    }

    let scheme = parsed.scheme();
    let host = parsed
        .host_str()
        .ok_or("更新地址缺少主机名")?
        .to_ascii_lowercase();

    if allow_test_loopback && scheme == "http" && host == "127.0.0.1" && parsed.port().is_some() {
        return Ok(parsed);
    }

    if scheme != "https" {
        return Err(format!("安全策略拦截：更新地址必须使用 HTTPS（拒绝 {scheme}://）").into());
    }

    let path = parsed.path();
    let allowed = match host.as_str() {
        "github.com" | "raw.githubusercontent.com" => path.starts_with(OFFICIAL_REPO_PREFIX),
        "api.github.com" => path.starts_with(OFFICIAL_API_PREFIX),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => true,
        _ => false,
    };

    if !allowed {
        return Err(format!("安全策略拦截：拒绝非官方更新域名或路径（{host}）").into());
    }

    Ok(parsed)
}

fn is_valid_sha256_hex(s: &str) -> bool {
    let clean = s.trim();
    clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) struct BridgeGuard(Option<ProxyBridge>);

impl Drop for BridgeGuard {
    fn drop(&mut self) {
        if let Some(b) = self.0.take() {
            b.shutdown();
        }
    }
}

pub(crate) fn build_updater_http_client(
    connect_timeout_secs: u64,
    total_timeout_secs: Option<u64>,
) -> Result<(reqwest::Client, BridgeGuard)> {
    // Route through short-lived ProxyBridge::start("") so production automatically follows
    // Windows System Proxy while loopback 127.0.0.1 requests bypass system proxy cleanly!
    let bridge = ProxyBridge::start("")?;
    let proxy = reqwest::Proxy::all(bridge.local_url())?;
    let mut builder = reqwest::Client::builder()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(connect_timeout_secs))
        .user_agent(UPDATE_USER_AGENT);
    if let Some(secs) = total_timeout_secs {
        builder = builder.timeout(Duration::from_secs(secs));
    }
    let client = builder.build()?;
    Ok((client, BridgeGuard(Some(bridge))))
}

async fn get_following_whitelisted_redirects(
    client: &reqwest::Client,
    initial_url: &str,
    allow_test_loopback: bool,
    accept_header: Option<&str>,
) -> Result<reqwest::Response> {
    let mut current = validate_update_url(initial_url, allow_test_loopback)?;
    for _hop in 0..=MAX_REDIRECT_HOPS {
        let mut req = client.get(current.clone());
        if let Some(acc) = accept_header {
            req = req.header(reqwest::header::ACCEPT, acc);
        }
        let resp = req.send().await?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("更新重定向响应缺少 Location")?;
            let next = current.join(loc).map_err(|_| "更新重定向目标地址无效")?;
            current = validate_update_url(next.as_str(), allow_test_loopback)?;
            continue;
        }
        if !status.is_success() {
            return Err(format!("更新服务器返回 HTTP {}", status.as_u16()).into());
        }
        return Ok(resp);
    }
    Err("更新地址重定向次数超过安全上限（最多 5 次）".into())
}

async fn fetch_text_limited(
    client: &reqwest::Client,
    url: &str,
    allow_test_loopback: bool,
    accept: Option<&str>,
) -> Result<String> {
    let mut resp =
        get_following_whitelisted_redirects(client, url, allow_test_loopback, accept).await?;
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if buf.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err("更新清单响应体积超出安全上限".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8(buf).map_err(|_| "更新清单不是有效的 UTF-8 文本")?)
}

fn validate_manifest(mut m: UpdateManifest, allow_test_loopback: bool) -> Result<UpdateManifest> {
    m.version = m.version.trim().trim_start_matches(['v', 'V']).to_owned();
    if m.version.is_empty() || m.version.len() > 64 {
        return Err("更新清单缺少有效版本号".into());
    }
    if m.tag.trim().is_empty() {
        m.tag = format!("v{}", m.version);
    }
    m.sha256 = m.sha256.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&m.sha256) {
        return Err("更新清单缺少合法的 64 位 SHA-256 校验值".into());
    }
    validate_update_url(&m.download_url, allow_test_loopback)?;
    Ok(m)
}

/// Parses `<sha256>  <path>` / `<sha256> *<path>` lines from `SHA256SUMS.txt`.
pub fn parse_sha256sums(text: &str) -> Result<Vec<(String, String)>> {
    let mut entries = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
        let rest = parts
            .next()
            .unwrap_or_default()
            .trim()
            .trim_start_matches('*')
            .trim();
        if !is_valid_sha256_hex(&hash) || rest.is_empty() {
            return Err(format!("SHA256SUMS.txt 包含无效格式行：{line}").into());
        }
        entries.push((hash, rest.to_owned()));
    }
    if entries.is_empty() {
        return Err("SHA256SUMS.txt 不包含任何有效校验条目".into());
    }
    Ok(entries)
}

async fn fetch_manifest_from_github_api(client: &reqwest::Client) -> Result<UpdateManifest> {
    let raw = fetch_text_limited(
        client,
        FALLBACK_GITHUB_RELEASE_URL,
        false,
        Some("application/vnd.github+json"),
    )
    .await?;
    let json: Value = serde_json::from_str(&raw)?;
    let tag = json["tag_name"]
        .as_str()
        .ok_or("GitHub Release 缺少 tag_name")?
        .trim()
        .to_owned();
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    let published_at = json["published_at"].as_str().unwrap_or_default().to_owned();
    let notes = json["body"].as_str().unwrap_or_default().to_owned();
    let assets = json["assets"]
        .as_array()
        .ok_or("GitHub Release 缺少 assets 列表")?;

    let mut zip_asset: Option<(String, String, u64, String)> = None;
    let mut sums_url: Option<String> = None;

    for asset in assets {
        let name = asset["name"].as_str().unwrap_or_default();
        let dl = asset["browser_download_url"].as_str().unwrap_or_default();
        let size = asset["size"].as_u64().unwrap_or(0);
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("lumabrowse-v") && lower.ends_with("-windows-x64.zip") {
            let digest = asset["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            zip_asset = Some((name.to_owned(), dl.to_owned(), size, digest));
        } else if lower == "sha256sums.txt" {
            sums_url = Some(dl.to_owned());
        }
    }

    let (zip_name, download_url, size_bytes, mut sha256) =
        zip_asset.ok_or("GitHub Release 中未找到 LumaBrowse Windows x64 便携压缩包")?;

    if let Some(sums_dl) = sums_url
        && let Ok(sums_txt) = fetch_text_limited(client, &sums_dl, false, None).await
        && let Ok(parsed) = parse_sha256sums(&sums_txt)
        && let Some((hash, _)) = parsed.into_iter().find(|(_, fname)| {
            Path::new(fname)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&zip_name))
        })
    {
        sha256 = hash;
    }

    validate_manifest(
        UpdateManifest {
            version,
            tag,
            published_at,
            notes,
            download_url,
            sha256,
            size_bytes,
        },
        false,
    )
}

/// Dual-source update manifest fetcher:
/// 1. When `override_url` is provided (test/background loopback only), fetches from that URL.
/// 2. Otherwise tries static `raw.githubusercontent.com/.../updates/latest.json` first,
///    falling back to `api.github.com/.../releases/latest` + `SHA256SUMS.txt` on failure.
pub async fn fetch_update_manifest(override_url: Option<&str>) -> Result<UpdateManifest> {
    let (client, _bridge) = build_updater_http_client(12, Some(20))?;

    if let Some(custom_url) = override_url {
        let raw = fetch_text_limited(&client, custom_url, true, None).await?;
        let manifest: UpdateManifest = serde_json::from_str(&raw)?;
        return validate_manifest(manifest, true);
    }

    match fetch_text_limited(&client, PRIMARY_MANIFEST_URL, false, None).await {
        Ok(raw) => match serde_json::from_str::<UpdateManifest>(&raw)
            .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { Box::new(e) })
            .and_then(|m| validate_manifest(m, false))
        {
            Ok(valid_manifest) => Ok(valid_manifest),
            Err(primary_parse_err) => {
                // Fall back to GitHub Releases API
                fetch_manifest_from_github_api(&client)
                    .await
                    .map_err(|api_err| {
                        format!("主更新源解析失败（{primary_parse_err}），备用 GitHub API 也失败（{api_err}）").into()
                    })
            }
        },
        Err(primary_err) => fetch_manifest_from_github_api(&client)
            .await
            .map_err(|api_err| {
                format!("检查更新失败（主源：{primary_err}；备用源：{api_err}）").into()
            }),
    }
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(65536, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

fn sanitize_version_for_path(version: &str) -> String {
    let cleaned: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(48)
        .collect();
    if cleaned.is_empty() || !safe_component(&cleaned) {
        format!("update-{}", now())
    } else {
        cleaned
    }
}

/// Safe anti-ZipSlip + anti-zip-bomb (<= 256 MiB actual uncompressed bytes) ZIP extractor.
pub fn extract_update_zip_safe(zip_path: &Path, dest: &Path) -> Result<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "更新包不是有效的 ZIP 压缩文件")?;
    if archive.is_empty() || archive.len() > MAX_ZIP_FILES {
        return Err("更新包条目数量无效或超出安全上限".into());
    }

    // Pass 1: Validate every entry path, symlink flag, and declared size BEFORE writing anything.
    let mut seen = HashSet::new();
    let mut declared_total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| "无法读取更新包条目")?;
        if entry.is_symlink() {
            return Err("安全拦截：更新包包含不支持的符号链接".into());
        }
        let raw_name = entry.name();
        if raw_name.contains('\\') || raw_name.starts_with('/') || raw_name.contains(':') {
            return Err("安全拦截：更新包包含非法路径格式".into());
        }
        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            return Err("安全拦截：更新包存在 ZipSlip 目录穿越路径".into());
        };
        for comp in enclosed.components() {
            match comp {
                Component::Normal(os) => {
                    let s = os.to_str().ok_or("更新包路径包含非 UTF-8 字符")?;
                    if !safe_component(s) {
                        return Err("安全拦截：更新包包含非法文件名".into());
                    }
                }
                _ => return Err("安全拦截：更新包包含非法路径组件".into()),
            }
        }
        if !seen.insert(trimmed.to_ascii_lowercase()) {
            return Err("安全拦截：更新包存在大小写冲突的重复条目".into());
        }
        declared_total = declared_total
            .checked_add(entry.size())
            .ok_or("安全拦截：更新包解压体积溢出")?;
        if declared_total > MAX_ZIP_EXTRACTED_BYTES {
            return Err("安全拦截：更新包解压体积超过 256 MiB 上限".into());
        }
    }

    // Pass 2: Extract cleanly while enforcing actual copied byte limit (blocks spoofed headers).
    if dest.exists() {
        let _ = fs::remove_dir_all(dest);
    }
    fs::create_dir_all(dest)?;
    reject_link(dest)?;

    let mut actual_total = 0u64;
    let mut buf = [0u8; 65536];
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            let _ = fs::remove_dir_all(dest);
            return Err("安全拦截：更新包存在 ZipSlip 目录穿越路径".into());
        };
        let target = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                actual_total = actual_total
                    .checked_add(n as u64)
                    .ok_or("安全拦截：更新包实际解压体积溢出")?;
                if actual_total > MAX_ZIP_EXTRACTED_BYTES {
                    drop(out);
                    let _ = fs::remove_dir_all(dest);
                    return Err(
                        "安全拦截：更新包实际解压体积超过 256 MiB 上限（疑似炸弹包）".into(),
                    );
                }
                out.write_all(&buf[..n])?;
            }
            out.flush()?;
        }
    }

    Ok(())
}

/// Resolves the package root inside `extract_dir` (either directly or a single nested release folder)
/// and verifies EVERY file listed in `SHA256SUMS.txt` plus all required binaries.
pub fn locate_and_verify_extracted_package(extract_dir: &Path) -> Result<PathBuf> {
    let package_root = if extract_dir.join("SHA256SUMS.txt").is_file() {
        extract_dir.to_path_buf()
    } else {
        let mut dirs = Vec::new();
        for entry in fs::read_dir(extract_dir)? {
            let entry = entry?;
            let path = entry.path();
            reject_link(&path)?;
            if entry.file_type()?.is_dir() {
                dirs.push(path);
            }
        }
        if dirs.len() == 1 && dirs[0].join("SHA256SUMS.txt").is_file() {
            dirs.remove(0)
        } else {
            return Err("更新包内未找到 SHA256SUMS.txt 清单，已拒绝安装".into());
        }
    };

    let sums_path = package_root.join("SHA256SUMS.txt");
    reject_link(&sums_path)?;
    let sums_raw = fs::read_to_string(&sums_path)?;
    let entries = parse_sha256sums(&sums_raw)?;

    let mut verified_rel_lower = HashSet::new();
    for (expected_hash, rel_raw) in entries {
        if rel_raw.contains('\\') || rel_raw.starts_with('/') || rel_raw.contains(':') {
            return Err("SHA256SUMS.txt 包含非法路径".into());
        }
        let rel_path = Path::new(&rel_raw);
        for comp in rel_path.components() {
            match comp {
                Component::Normal(os) => {
                    let s = os.to_str().ok_or("SHA256SUMS.txt 包含非 UTF-8 路径")?;
                    if !safe_component(s) {
                        return Err("SHA256SUMS.txt 包含不安全文件名".into());
                    }
                }
                _ => return Err("SHA256SUMS.txt 存在目录穿越条目".into()),
            }
        }
        let full_path = package_root.join(rel_path);
        if !full_path.is_file() {
            return Err(format!("更新包缺失清单中的文件：{rel_raw}").into());
        }
        reject_link(&full_path)?;
        let actual_hash = sha256_file(&full_path)?;
        if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
            return Err(format!("文件 {rel_raw} SHA-256 完整性校验失败，疑似已被篡改").into());
        }
        if !verified_rel_lower.insert(rel_raw.to_ascii_lowercase()) {
            return Err("文件清单存在重复条目".into());
        }
    }

    for &required in REQUIRED_PACKAGE_FILES {
        if !verified_rel_lower.contains(&required.to_ascii_lowercase()) {
            return Err(format!("更新包缺少必需核心文件：{required}").into());
        }
    }

    let mut actual = Vec::new();
    collect_relative_files(&package_root, &package_root, &mut actual)?;
    if actual.len() != verified_rel_lower.len() + 1
        || actual.iter().any(|p| {
            let key = p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            key != "sha256sums.txt" && !verified_rel_lower.contains(&key)
        })
    {
        return Err("暂存文件集合与清单不一致".into());
    }
    Ok(package_root)
}

/// Streams the update ZIP, checks cancellation, verifies whole-ZIP SHA-256, safely extracts,
/// and verifies every file inside `SHA256SUMS.txt`. Cleans up all temporary files on failure/cancel.
pub async fn download_and_verify_update<F>(
    data_dir: &Path,
    manifest: &UpdateManifest,
    allow_test_loopback: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(UpdateDownloadProgress),
{
    use tokio::io::AsyncWriteExt;
    let staging_root = data_dir.join("updates").join("staging");
    tokio::fs::create_dir_all(&staging_root).await?;

    let safe_ver = sanitize_version_for_path(&manifest.version);
    let part_path = staging_root.join(format!("{safe_ver}.zip.part"));
    let zip_path = staging_root.join(format!("{safe_ver}.zip"));
    let extract_dir = staging_root.join(format!("extracted-{safe_ver}"));

    let cleanup = || async {
        let _ = tokio::fs::remove_file(&part_path).await;
        let _ = tokio::fs::remove_file(&zip_path).await;
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    };
    cleanup().await;

    let (client, _bridge) = build_updater_http_client(15, None)?;
    let resp = match get_following_whitelisted_redirects(
        &client,
        &manifest.download_url,
        allow_test_loopback,
        None,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            cleanup().await;
            return Err(e);
        }
    };

    let total_bytes = resp
        .content_length()
        .or((manifest.size_bytes > 0).then_some(manifest.size_bytes));
    let mut out_file = match tokio::fs::File::create(&part_path).await {
        Ok(f) => tokio::io::BufWriter::with_capacity(128 * 1024, f),
        Err(e) => {
            cleanup().await;
            return Err(e.into());
        }
    };

    let mut downloaded: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        if cancel.load(Ordering::Acquire) {
            drop(out_file);
            cleanup().await;
            return Err("CANCELLED".into());
        }
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(out_file);
                cleanup().await;
                return Err(format!("下载中断：{e}").into());
            }
        };
        if let Err(e) = out_file.write_all(&chunk).await {
            drop(out_file);
            cleanup().await;
            return Err(e.into());
        }
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_ZIP_EXTRACTED_BYTES {
            drop(out_file);
            cleanup().await;
            return Err("下载体积超过 256 MiB 安全上限，已中止".into());
        }

        if last_emit.elapsed() >= Duration::from_millis(120) {
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let speed = (downloaded as f64 / elapsed) as u64;
            let pct = total_bytes
                .filter(|&t| t > 0)
                .map(|t| ((downloaded.saturating_mul(95)) / t).min(95) as u8)
                .unwrap_or(0);
            on_progress(UpdateDownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bytes_per_sec: speed,
                percent: pct,
                stage: "downloading".to_owned(),
            });
            last_emit = Instant::now();
        }
    }

    if cancel.load(Ordering::Acquire) {
        drop(out_file);
        cleanup().await;
        return Err("CANCELLED".into());
    }
    if let Err(e) = out_file.flush().await {
        drop(out_file);
        cleanup().await;
        return Err(e.into());
    }
    drop(out_file);

    if let Err(e) = tokio::fs::rename(&part_path, &zip_path).await {
        cleanup().await;
        return Err(e.into());
    }

    // Verification Stage 1: Whole ZIP SHA-256
    on_progress(UpdateDownloadProgress {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
        speed_bytes_per_sec: 0,
        percent: 96,
        stage: "verifying".to_owned(),
    });

    let zip = zip_path.clone();
    let dir = extract_dir.clone();
    let expected = manifest.sha256.clone();
    let verification = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        if !sha256_file(&zip)?.eq_ignore_ascii_case(&expected) {
            return Err("安装包整包 SHA-256 校验不匹配，已自动删除异常文件".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        extract_update_zip_safe(&zip, &dir)?;
        let package = locate_and_verify_extracted_package(&dir)?;
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        Ok(package)
    })
    .await;
    match verification {
        Ok(Ok(package)) => {
            let _ = tokio::fs::remove_file(&zip_path).await;
            Ok(package)
        }
        Ok(Err(e)) => {
            cleanup().await;
            Err(e)
        }
        Err(e) => {
            cleanup().await;
            Err(e.into())
        }
    }
}

/// Probes whether `dir` is writable by the current Windows user (for portable hot-swap vs manual fallback).
pub fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".luma-write-probe-{}.tmp", std::process::id()));
    let ok = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&probe)
        .is_ok();
    let _ = fs::remove_file(&probe);
    ok
}

fn collect_relative_files(root: &Path, cur: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        reject_link(&path)?;
        if entry.file_type()?.is_dir() {
            collect_relative_files(root, &path, out)?;
        } else if entry.file_type()?.is_file() {
            let rel = path.strip_prefix(root)?;
            out.push(rel.to_path_buf());
        }
    }
    Ok(())
}

fn backup_path_for(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

/// Pure-Rust atomic file swap with `.old` backups and full rollback on any mid-swap error.
/// Returns the list of `.old` backup paths created on success.
pub fn apply_staged_files_atomic(install_dir: &Path, staged_root: &Path) -> Result<Vec<PathBuf>> {
    apply_staged_files_atomic_with_hook(install_dir, staged_root, |_| Ok(()))
}

fn apply_staged_files_atomic_with_hook<F>(
    install_dir: &Path,
    staged_root: &Path,
    mut before_install_file: F,
) -> Result<Vec<PathBuf>>
where
    F: FnMut(&Path) -> Result<()>,
{
    if !install_dir.is_dir() || !staged_root.is_dir() {
        return Err("安装目录或暂存目录不存在".into());
    }
    if staged_root.join("SHA256SUMS.txt").is_file() {
        locate_and_verify_extracted_package(staged_root)?;
    }

    let mut rel_files = Vec::new();
    collect_relative_files(staged_root, staged_root, &mut rel_files)?;
    rel_files.sort();
    if rel_files.is_empty() {
        return Err("暂存目录为空，拒绝覆盖安装".into());
    }

    let receipt = install_dir.join(".luma-install-transaction.json");
    if receipt.try_exists()? {
        let prior: Value = serde_json::from_slice(&fs::read(&receipt)?)?;
        if !matches!(prior["status"].as_str(), Some("installed" | "rolled_back")) {
            return Err("recovery_required".into());
        }
    }
    let mut rows = Vec::new();
    for rel in &rel_files {
        let dest = install_dir.join(rel);
        if dest == receipt || backup_path_for(&dest).try_exists()? {
            return Err("存在同名旧备份，已取消更新".into());
        }
        let old = if dest.try_exists()? {
            Some(sha256_file(&dest)?)
        } else {
            None
        };
        rows.push(json!({"path":rel,"oldSha256":old,"newSha256":sha256_file(&staged_root.join(rel))?,"state":"prepared"}));
    }
    let checkpoint = |status: &str, files: &[Value]| -> Result<()> {
        crate::core::storage::atomic_write(
            &receipt,
            &serde_json::to_vec(&json!({"status":status,"files":files}))?,
        )
    };
    checkpoint("prepared", &rows)?;
    let mut backups = Vec::new();
    let apply = (|| -> Result<()> {
        for (i, rel) in rel_files.iter().enumerate() {
            let dest = install_dir.join(rel);
            if rows[i]["oldSha256"].is_string() {
                let bak = backup_path_for(&dest);
                fs::rename(&dest, &bak)?;
                backups.push(bak);
                rows[i]["state"] = json!("backed_up");
                checkpoint("applying", &rows)?;
            }
        }
        for (i, rel) in rel_files.iter().enumerate() {
            before_install_file(rel)?;
            let dest = install_dir.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = File::create_new(&dest)?;
            rows[i]["state"] = json!("placing");
            std::io::copy(&mut File::open(staged_root.join(rel))?, &mut file)?;
            file.sync_all()?;
            drop(file);
            if rows[i]["newSha256"] != sha256_file(&dest)? {
                return Err("新文件校验失败".into());
            }
            rows[i]["state"] = json!("placed");
            checkpoint("applying", &rows)?;
        }
        checkpoint("installed", &rows)
    })();
    if let Err(error) = apply {
        let mut restored = true;
        for (rel, row) in rel_files.iter().zip(&mut rows) {
            let dest = install_dir.join(rel);
            let bak = backup_path_for(&dest);
            let valid = (|| -> Result<bool> {
                if let Some(old) = row["oldSha256"].as_str() {
                    if backups.contains(&bak) {
                        if sha256_file(&bak)? != old {
                            return Ok(false);
                        }
                        fs::copy(&bak, &dest)?;
                    }
                    Ok(sha256_file(&dest)? == old)
                } else {
                    if matches!(row["state"].as_str(), Some("placed" | "placing")) {
                        fs::remove_file(&dest)?;
                    }
                    Ok(!dest.try_exists()?)
                }
            })()
            .unwrap_or(false);
            restored &= valid;
            row["state"] = json!(if valid {
                "restored"
            } else {
                "recovery_required"
            });
        }
        checkpoint(
            if restored {
                "rolled_back"
            } else {
                "recovery_required"
            },
            &rows,
        )?;
        if !restored {
            return Err("recovery_required".into());
        }
        for backup in backups {
            let _ = fs::remove_file(backup);
        }
        return Err(error);
    }
    Ok(backups)
}

// Only move the files in the verified manifest. The process runs without a console and waits
// for the original process to release its executable before validating and replacing files.
const APPLY_UPDATE_PS1: &str = r#"param(
 [Parameter(Mandatory=$true)][int]$ParentPid,
 [Parameter(Mandatory=$true)][string]$InstallDir,
 [Parameter(Mandatory=$true)][string]$StagedDir,
 [Parameter(Mandatory=$true)][string]$OldVersion,
 [Parameter(Mandatory=$true)][string]$ExpectedManifest,
 [Parameter(Mandatory=$true)][string]$Relaunch
)
$ErrorActionPreference = 'Stop'
for ($i = 0; $i -lt 120; $i++) {
 if (-not (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue)) { break }
 Start-Sleep -Milliseconds 250
}
if (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue) { exit 3 }
$stagedRoot = [IO.Path]::GetFullPath($StagedDir).TrimEnd('\')
$installRoot = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$rows = New-Object System.Collections.ArrayList
$backups = New-Object System.Collections.ArrayList
$placed = New-Object System.Collections.ArrayList
function Assert-Physical([string]$file) {
 if (([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Link rejected' }
}
function Read-Digest([string]$file) {
 $sha=[System.Security.Cryptography.SHA256]::Create()
 $s=[IO.File]::OpenRead($file)
 try { [BitConverter]::ToString($sha.ComputeHash($s)).Replace('-','') }
 finally { $s.Dispose();$sha.Dispose() }
}
$journal=Join-Path $PSScriptRoot 'install-transaction.json'
$marker=Join-Path $PSScriptRoot 'last-install-status.txt'
function Save-Transaction([string]$status) {
 $files=@(foreach($row in $rows){@{path=$row.Rel;oldSha256=$row.Old;newSha256=$row.Hash;state=$row.State}})
 $bytes=[Text.Encoding]::UTF8.GetBytes((@{status=$status;files=$files}|ConvertTo-Json -Depth 5 -Compress))
 $temp=$journal+'.'+[guid]::NewGuid().ToString('N')
 $s=[IO.File]::Open($temp,'CreateNew','Write','None')
 try{$s.Write($bytes,0,$bytes.Length);$s.Flush($true)}finally{$s.Dispose()}
 if([IO.File]::Exists($journal)){[IO.File]::Replace($temp,$journal,$temp+".prev");[IO.File]::Delete($temp+".prev")}else{[IO.File]::Move($temp,$journal)}
}
if([IO.File]::Exists($journal)){
 $last=[IO.File]::ReadAllText($journal)|ConvertFrom-Json
 if($last.status -notin @('installed','rolled_back')){
  # Interrupted helpers never authorize a new swap until every original
  # is independently verified. A manual recovery can unblock the next run.
  $verified=$last.files.Count -gt 0
  foreach($file in $last.files){
   try{
    $target=[IO.Path]::GetFullPath((Join-Path $installRoot $file.path))
    if(!$target.StartsWith(($installRoot+'\'),[StringComparison]::OrdinalIgnoreCase)){throw 'Invalid path'}
    if($file.oldSha256){if((Read-Digest $target) -ne $file.oldSha256){$verified=$false}}
    elseif(Test-Path -LiteralPath $target){$verified=$false}
   }catch{$verified=$false}
  }
  if(!$verified){[IO.File]::WriteAllText($marker,'recovery_required');exit 4}
 }
}
$prepared=$false
try {
 Assert-Physical $stagedRoot
 Assert-Physical $installRoot
 $sums = Join-Path $stagedRoot 'SHA256SUMS.txt'
 Assert-Physical $sums
 if ((Read-Digest $sums) -ne $ExpectedManifest) { throw 'Manifest mismatch' }
 $expected = @{'SHA256SUMS.txt'=$ExpectedManifest}
 foreach($line in [IO.File]::ReadAllLines($sums)) {
  if (!$line.Trim()) { continue }
  if ($line -notmatch '^([a-fA-F0-9]{64})\s+\*?(.+)$') { throw 'Invalid checksum' }
  $rel = $Matches[2].Replace('/','\')
  $hash = $Matches[1]
  if ($expected.ContainsKey($rel) -or [IO.Path]::IsPathRooted($rel) -or $rel.Contains(':') -or ($rel -split '\\') -contains '..') { throw 'Invalid path' }
  $expected[$rel]=$hash
 }
 if ((Read-Digest $sums) -ne $ExpectedManifest) { throw 'Manifest changed' }
 $files = @(Get-ChildItem -LiteralPath $stagedRoot -Force -Recurse)
 $count = 0
 foreach($f in $files){
  Assert-Physical $f.FullName
  if ($f.PSIsContainer) { continue }
  $count++
  $rel = $f.FullName.Substring($stagedRoot.Length+1)
  if (!$expected.ContainsKey($rel) -or (Read-Digest $f.FullName) -ne $expected[$rel]) { throw 'Unlisted or altered file' }
  $dest = [IO.Path]::GetFullPath((Join-Path $installRoot $rel))
  if (!$dest.StartsWith(($installRoot+'\'),[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid path' }
  $cursor = $dest
  while($cursor.Length -gt $installRoot.Length){
   if (Test-Path -LiteralPath $cursor) { Assert-Physical $cursor }
   $cursor = [IO.Path]::GetDirectoryName($cursor)
  }
  if ((Test-Path -LiteralPath "$dest.old") -or (Test-Path -LiteralPath $dest -PathType Container)) { throw 'Existing backup or directory' }
  $old=if([IO.File]::Exists($dest)){Read-Digest $dest}else{$null}
  [void]$rows.Add(@{ Rel=$rel;Old=$old;State="prepared"; Src=$f.FullName; Dest=$dest; Temp=($dest+'.'+[guid]::NewGuid().ToString('N')+'.part'); Hash=$expected[$rel] })
 }
 if ($count -ne $expected.Count) { throw 'Missing file' }
 Save-Transaction "prepared"
 $prepared=$true
 foreach ($row in $rows) {
  $dir = [IO.Path]::GetDirectoryName($row.Dest)
  [void][IO.Directory]::CreateDirectory($dir)
  [IO.File]::Copy($row.Src,$row.Temp,$false)
  if ((Read-Digest $row.Temp) -ne $row.Hash) { throw 'Copy checksum mismatch' }
 }
 foreach ($row in $rows) {
  if ([IO.File]::Exists($row.Dest)) {
   [IO.File]::Move($row.Dest,$row.Dest+'.old')
   [void]$backups.Add($row.Dest)
   $row.State="backed_up"; Save-Transaction "applying"
  }
  [IO.File]::Move($row.Temp,$row.Dest)
  [void]$placed.Add($row.Dest)
  $row.State="placed"; Save-Transaction "applying"
 }
 foreach($row in $rows){if ((Read-Digest $row.Dest) -ne $row.Hash){throw 'Post-install checksum mismatch'}}
 Save-Transaction 'installed'
 if ($Relaunch -eq '1') {
  Start-Process -FilePath (Join-Path $installRoot 'LumaBrowse.exe') -WorkingDirectory $installRoot -ArgumentList @('--updated-from',$OldVersion)
 }
} catch {
 $result='recovery_required'
 if ($prepared) {
  foreach($target in $backups){
   try{
    $item=$rows | Where-Object {$_.Dest -eq $target} | Select-Object -First 1
    if((Read-Digest ($target+'.old')) -ne $item.Old){continue}
    [IO.File]::Copy($target+'.old',$target,$true)
   }catch{}
  }
  foreach($row in $rows){
   if(!$row.Old -and $placed.Contains($row.Dest)){
    try{if((Read-Digest $row.Dest) -eq $row.Hash){[IO.File]::Delete($row.Dest)}}catch{}
   }
   try{
    $valid=if($row.Old){(Read-Digest $row.Dest) -eq $row.Old}else{!(Test-Path -LiteralPath $row.Dest)}
    $row.State=if($valid){'restored'}else{'recovery_required'}
   }catch{$row.State='recovery_required'}
  }
  if($rows.Count -gt 0 -and !($rows | Where-Object {$_.State -ne 'restored'})){$result='rolled_back'}
  try{Save-Transaction $result}catch{$result='recovery_required'}
  if($result -eq 'rolled_back'){foreach($target in $backups){Remove-Item -LiteralPath ($target+'.old') -Force -ErrorAction SilentlyContinue}}
 }
 [IO.File]::WriteAllText($marker,$result)
 exit 2
} finally {
 foreach ($row in $rows) { Remove-Item -LiteralPath $row.Temp -Force -ErrorAction SilentlyContinue }
}
foreach ($target in $backups) { Remove-Item -LiteralPath ($target+'.old') -Force -ErrorAction SilentlyContinue }
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'last-install-status.txt'),'installed')
"#;

fn spawn_portable_swap_helper(
    data_dir: &Path,
    install_dir: &Path,
    staged_root: &Path,
    expected: &str,
    relaunch: bool,
) -> Result<()> {
    if !is_dir_writable(install_dir) {
        return Err("安装目录无写入权限".into());
    }
    verify_pending(staged_root, expected)?;
    let updates_dir = data_dir.join("updates");
    fs::create_dir_all(&updates_dir)?;
    let script_path = updates_dir.join(format!("apply-{}.ps1", uuid::Uuid::new_v4()));
    fs::write(&script_path, APPLY_UPDATE_PS1.as_bytes())?;
    let pid = std::process::id().to_string();
    use std::os::windows::process::CommandExt;
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法访问系统目录")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    std::process::Command::new(shell)
        .env_remove("PSModulePath")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .args(["-ParentPid", &pid, "-InstallDir"])
        .arg(install_dir)
        .arg("-StagedDir")
        .arg(staged_root)
        .args([
            "-OldVersion",
            env!("CARGO_PKG_VERSION"),
            "-ExpectedManifest",
            expected,
            "-Relaunch",
            if relaunch { "1" } else { "0" },
        ])
        .creation_flags(0x0800_0000)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}

fn verify_pending(root: &Path, expected: &str) -> Result<()> {
    reject_link(root)?;
    if !sha256_file(&root.join("SHA256SUMS.txt"))?.eq_ignore_ascii_case(expected)
        || locate_and_verify_extracted_package(root)? != root
    {
        return Err("待安装清单已改变，请重新下载".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader as StdBufReader};
    use std::net::TcpListener;
    use zip::write::SimpleFileOptions;

    fn temp_test_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "luma-updater-test-{prefix}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sha256_bytes(data: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(data);
        let d = h.finalize();
        use std::fmt::Write as _;
        let mut out = String::with_capacity(64);
        for b in d {
            let _ = write!(out, "{b:02x}");
        }
        out
    }

    fn build_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let cursor = std::io::Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(cursor);
        let opts = SimpleFileOptions::default();
        for (name, bytes) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(bytes).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    fn build_valid_portable_zip(nested_dir: Option<&str>, tamper_exe_in_zip: bool) -> Vec<u8> {
        let exe_bytes = b"MZ-FAKE-LUMABROWSE-V330-BINARY-CONTENT";
        let ctl_bytes = b"MZ-FAKE-LUMACTL-V330-BINARY-CONTENT";
        let wv_bytes = b"MZ-FAKE-WEBVIEW2LOADER-V330-DLL";
        let lic_bytes = b"MIT License LumaBrowse";

        let sums = format!(
            "{}  LumaBrowse.exe\n{}  lumactl.exe\n{}  WebView2Loader.dll\n{}  LICENSE.txt\n",
            sha256_bytes(exe_bytes),
            sha256_bytes(ctl_bytes),
            sha256_bytes(wv_bytes),
            sha256_bytes(lic_bytes),
        );

        let actual_exe: &[u8] = if tamper_exe_in_zip {
            b"MZ-TAMPERED-EVIL-BINARY-PAYLOAD-999999"
        } else {
            exe_bytes
        };

        let prefix = nested_dir.map(|d| format!("{d}/")).unwrap_or_default();
        let p_exe = format!("{prefix}LumaBrowse.exe");
        let p_ctl = format!("{prefix}lumactl.exe");
        let p_wv = format!("{prefix}WebView2Loader.dll");
        let p_lic = format!("{prefix}LICENSE.txt");
        let p_sums = format!("{prefix}SHA256SUMS.txt");

        build_test_zip(&[
            (&p_exe, actual_exe),
            (&p_ctl, ctl_bytes),
            (&p_wv, wv_bytes),
            (&p_lic, lic_bytes),
            (&p_sums, sums.as_bytes()),
        ])
    }

    type MockRoute = (String, u16, Vec<(String, String)>, Vec<u8>);

    fn spawn_mock_http_server(routes: Vec<MockRoute>) -> (u16, Arc<AtomicBool>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();

        std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        let mut reader = StdBufReader::new(stream.try_clone().unwrap());
                        let mut req_line = String::new();
                        let _ = reader.read_line(&mut req_line);
                        // Drain headers
                        loop {
                            let mut h = String::new();
                            if reader.read_line(&mut h).unwrap_or(0) == 0
                                || h == "\r\n"
                                || h == "\n"
                            {
                                break;
                            }
                        }
                        let req_path = req_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                        if let Some((_, status, headers, body)) =
                            routes.iter().find(|(p, _, _, _)| *p == req_path)
                        {
                            let mut head = format!(
                                "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n",
                                body.len()
                            );
                            for (k, v) in headers {
                                head.push_str(&format!("{k}: {v}\r\n"));
                            }
                            head.push_str("\r\n");
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(body);
                            let _ = stream.flush();
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found",
                            );
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        (port, stop)
    }

    #[test]
    fn semver_comparison_handles_numeric_v_prefix_and_prerelease() {
        assert_eq!(compare_semver("3.2.0", "3.1.0"), CmpOrdering::Greater);
        assert_eq!(compare_semver("3.10.0", "3.2.0"), CmpOrdering::Greater);
        assert_eq!(compare_semver("v3.2.0", "3.2.0"), CmpOrdering::Equal);
        assert_eq!(compare_semver("V3.2.0", "v3.2.0"), CmpOrdering::Equal);
        assert_eq!(
            compare_semver("3.3.0-preview", "3.2.0"),
            CmpOrdering::Greater
        );
        assert_eq!(
            compare_semver("3.3.0", "3.3.0-preview"),
            CmpOrdering::Greater
        );
        assert_eq!(
            compare_semver("3.3.0-beta.2", "3.3.0-beta.10"),
            CmpOrdering::Less
        );
        assert_eq!(compare_semver("3.1.9", "3.2.0"), CmpOrdering::Less);
    }

    #[test]
    fn url_whitelist_allows_official_https_and_blocks_spoofed_or_http() {
        // Allowed official production URLs
        assert!(validate_update_url(PRIMARY_MANIFEST_URL, false).is_ok());
        assert!(validate_update_url(FALLBACK_GITHUB_RELEASE_URL, false).is_ok());
        assert!(
            validate_update_url(
                "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.2.0/LumaBrowse-v3.2.0-Windows-x64.zip",
                false
            )
            .is_ok()
        );
        assert!(
            validate_update_url(
                "https://objects.githubusercontent.com/github-production-release-asset/123",
                false
            )
            .is_ok()
        );
        assert!(
            validate_update_url(
                "https://release-assets.githubusercontent.com/github-production-release-asset/456",
                false
            )
            .is_ok()
        );

        // Blocked in production
        assert!(
            validate_update_url(
                "http://github.com/Ararataki-number-one/LumaBrowse/releases/latest",
                false
            )
            .is_err()
        );
        assert!(validate_update_url("http://127.0.0.1:8080/latest.json", false).is_err());
        assert!(
            validate_update_url(
                "https://github.com/evil/repo/releases/download/v1/x.zip",
                false
            )
            .is_err()
        );
        assert!(
            validate_update_url(
                "https://raw.githubusercontent.com/evil/LumaBrowse/main/latest.json",
                false
            )
            .is_err()
        );
        assert!(validate_update_url("https://evil.com/LumaBrowse.zip", false).is_err());
        assert!(
            validate_update_url(
                "https://github.com.evil.com/Ararataki-number-one/LumaBrowse/a.zip",
                false
            )
            .is_err()
        );
        assert!(
            validate_update_url(
                "https://github.com/Ararataki-number-one/LumaBrowse/../../evil/repo/a.zip",
                false
            )
            .is_err()
        );

        // Loopback test mode ONLY permits http://127.0.0.1:<port>
        assert!(validate_update_url("http://127.0.0.1:18888/latest.json", true).is_ok());
        assert!(validate_update_url("http://evil.com/latest.json", true).is_err());
    }

    #[tokio::test]
    async fn updater_does_not_starve_reactor() -> Result<()> {
        let large = std::env::var_os("LUMA_PERF_RUST").is_some();
        let mut exe = vec![
            0u8;
            if large {
                100 * 1024 * 1024
            } else {
                1024 * 1024
            }
        ];
        getrandom::fill(&mut exe).map_err(|_| "fixture")?;
        let sums = format!(
            "{}  LumaBrowse.exe\n{}  lumactl.exe\n{}  WebView2Loader.dll\n",
            sha256_bytes(&exe),
            sha256_bytes(b"ctl"),
            sha256_bytes(b"dll")
        );
        let zip = build_test_zip(&[
            ("LumaBrowse.exe", &exe),
            ("lumactl.exe", b"ctl"),
            ("WebView2Loader.dll", b"dll"),
            ("SHA256SUMS.txt", sums.as_bytes()),
        ]);
        drop(exe);
        let hash = sha256_bytes(&zip);
        let len = zip.len() as u64;
        let (port, stop) = spawn_mock_http_server(vec![("/test.zip".into(), 200, vec![], zip)]);
        let root = temp_test_dir("reactor");
        let manifest = UpdateManifest {
            version: "9.1.2".into(),
            tag: "v9.1.2".into(),
            published_at: String::new(),
            notes: String::new(),
            download_url: format!("http://127.0.0.1:{port}/test.zip"),
            sha256: hash,
            size_bytes: len,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let work = download_and_verify_update(&root, &manifest, true, cancel.clone(), |_| {});
        tokio::pin!(work);
        let mut timer = tokio::time::interval(Duration::from_millis(10));
        let mut delays = vec![];
        loop {
            tokio::select! {res=&mut work=>{res?;break},t=timer.tick()=>delays.push(t.elapsed().as_micros())}
        }
        delays.sort_unstable();
        if delays.len() >= 100 {
            let p99 = delays[(delays.len() * 99).div_ceil(100) - 1];
            println!(
                "PERF updater_bytes={len} samples={} delay_p99_us={p99}",
                delays.len()
            );
            assert!(p99 <= 25000)
        }
        cancel.store(true, Ordering::Release);
        assert!(
            download_and_verify_update(&root, &manifest, true, cancel, |_| {})
                .await
                .is_err()
        );
        assert_eq!(fs::read_dir(root.join("updates/staging"))?.count(), 0);
        stop.store(true, Ordering::Release);
        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
    #[tokio::test]
    async fn loopback_manifest_download_redirect_and_dual_verification_pass() {
        let zip_bytes = build_valid_portable_zip(Some("LumaBrowse-v3.3.0-Windows-x64"), false);
        let zip_sha = sha256_bytes(&zip_bytes);
        let manifest_placeholder = Arc::new(Mutex::new(Vec::new()));

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let manifest = UpdateManifest {
            version: "3.3.0".into(),
            tag: "v3.3.0".into(),
            published_at: "2026-12-26T00:00:00Z".into(),
            notes: "Test release notes".into(),
            download_url: format!("http://127.0.0.1:{port}/download-redirect"),
            sha256: zip_sha,
            size_bytes: zip_bytes.len() as u64,
        };
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        *manifest_placeholder.lock().unwrap() = manifest_bytes.clone();

        // Bind concrete port using spawn_mock_http_server and update URL to real port
        let (real_port, stop) = {
            let zip_clone = zip_bytes.clone();
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let p = listener.local_addr().unwrap().port();
            let m = UpdateManifest {
                download_url: format!("http://127.0.0.1:{p}/download-redirect"),
                ..manifest.clone()
            };
            let m_bytes = serde_json::to_vec(&m).unwrap();
            drop(listener);
            // Reuse helper (re-bind ephemeral; use relative redirect to avoid port race!)
            let _ = m_bytes;
            spawn_mock_http_server(vec![
                (
                    "/download-redirect".into(),
                    302,
                    vec![(
                        "Location".into(),
                        "/assets/LumaBrowse-v3.3.0-Windows-x64.zip".into(),
                    )],
                    Vec::new(),
                ),
                (
                    "/assets/LumaBrowse-v3.3.0-Windows-x64.zip".into(),
                    200,
                    vec![("Content-Type".into(), "application/zip".into())],
                    zip_clone,
                ),
            ])
        };

        // Also test manifest fetch directly against a second server with exact real_port download_url
        let final_manifest = UpdateManifest {
            download_url: format!("http://127.0.0.1:{real_port}/download-redirect"),
            ..manifest
        };
        let (m_port, m_stop) = spawn_mock_http_server(vec![(
            "/latest.json".into(),
            200,
            vec![("Content-Type".into(), "application/json".into())],
            serde_json::to_vec(&final_manifest).unwrap(),
        )]);

        let fetched =
            fetch_update_manifest(Some(&format!("http://127.0.0.1:{m_port}/latest.json")))
                .await
                .expect("manifest fetch must succeed");
        assert_eq!(fetched.version, "3.3.0");

        let data_dir = temp_test_dir("valid");
        let cancel = Arc::new(AtomicBool::new(false));
        let mut stages = Vec::new();
        let staged_root = download_and_verify_update(&data_dir, &fetched, true, cancel, |p| {
            stages.push(p.stage);
        })
        .await
        .expect("dual-verified download & extraction must succeed");

        assert!(staged_root.join("LumaBrowse.exe").is_file());
        assert!(staged_root.join("lumactl.exe").is_file());
        assert!(staged_root.join("WebView2Loader.dll").is_file());
        assert!(stages.iter().any(|s| s == "verifying"));

        stop.store(true, Ordering::Relaxed);
        m_stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn tampered_zip_sha256_is_rejected_and_temp_files_deleted() {
        let zip_bytes = build_valid_portable_zip(None, false);
        let (port, stop) =
            spawn_mock_http_server(vec![("/pkg.zip".into(), 200, vec![], zip_bytes.clone())]);
        let manifest = UpdateManifest {
            version: "3.3.1".into(),
            tag: "v3.3.1".into(),
            published_at: String::new(),
            notes: String::new(),
            download_url: format!("http://127.0.0.1:{port}/pkg.zip"),
            sha256: "0".repeat(64),
            size_bytes: zip_bytes.len() as u64,
        };
        let data_dir = temp_test_dir("bad-zip-sha");
        let res = download_and_verify_update(
            &data_dir,
            &manifest,
            true,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .await;
        assert!(res.is_err(), "tampered ZIP SHA-256 must be rejected");
        let staging = data_dir.join("updates").join("staging");
        assert!(!staging.join("3.3.1.zip").exists());
        assert!(!staging.join("3.3.1.zip.part").exists());
        assert!(!staging.join("extracted-3.3.1").exists());
        stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn zipslip_archive_is_rejected_and_staging_wiped() {
        let evil_zip = build_test_zip(&[("../../evil.txt", b"pwned")]);
        let evil_sha = sha256_bytes(&evil_zip);
        let (port, stop) =
            spawn_mock_http_server(vec![("/evil.zip".into(), 200, vec![], evil_zip.clone())]);
        let manifest = UpdateManifest {
            version: "3.3.2".into(),
            tag: "v3.3.2".into(),
            published_at: String::new(),
            notes: String::new(),
            download_url: format!("http://127.0.0.1:{port}/evil.zip"),
            sha256: evil_sha,
            size_bytes: evil_zip.len() as u64,
        };
        let data_dir = temp_test_dir("zipslip");
        let res = download_and_verify_update(
            &data_dir,
            &manifest,
            true,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .await;
        assert!(res.is_err(), "ZipSlip archive must be rejected");
        assert!(!data_dir.join("evil.txt").exists());
        assert!(!data_dir.join("updates").join("evil.txt").exists());
        assert!(
            !data_dir
                .join("updates")
                .join("staging")
                .join("extracted-3.3.2")
                .exists()
        );
        stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn tampered_internal_binary_mismatching_sha256sums_is_rejected() {
        let tampered_zip = build_valid_portable_zip(Some("LumaBrowse-v3.3.3-Windows-x64"), true);
        let outer_sha = sha256_bytes(&tampered_zip);
        let (port, stop) = spawn_mock_http_server(vec![(
            "/tampered.zip".into(),
            200,
            vec![],
            tampered_zip.clone(),
        )]);
        let manifest = UpdateManifest {
            version: "3.3.3".into(),
            tag: "v3.3.3".into(),
            published_at: String::new(),
            notes: String::new(),
            download_url: format!("http://127.0.0.1:{port}/tampered.zip"),
            sha256: outer_sha,
            size_bytes: tampered_zip.len() as u64,
        };
        let data_dir = temp_test_dir("bad-inner");
        let res = download_and_verify_update(
            &data_dir,
            &manifest,
            true,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .await;
        assert!(
            res.is_err(),
            "tampered internal LumaBrowse.exe mismatching SHA256SUMS.txt must be rejected"
        );
        assert!(
            !data_dir
                .join("updates")
                .join("staging")
                .join("extracted-3.3.3")
                .exists()
        );
        stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn helper_verifies_rollback_and_retains_locked_backup() -> Result<()> {
        use std::os::windows::process::CommandExt;
        for locked in [false, true] {
            let root = temp_test_dir("helper-lock");
            let install = root.join("install");
            let stage = root.join("stage");
            fs::create_dir_all(&install)?;
            fs::create_dir_all(&stage)?;
            fs::write(install.join("sample"), b"old")?;
            fs::write(stage.join("sample"), b"new")?;
            let sums = stage.join("SHA256SUMS.txt");
            fs::write(&sums, format!("{}  sample\n", sha256_bytes(b"new")))?;
            let script = root.join("apply.ps1");
            let hook = if locked {
                r#"$held=[IO.File]::Open((Join-Path $installRoot 'sample'),'Open','Read','Read'); throw 'simulated failure'"#
            } else {
                "throw 'simulated failure'"
            };
            fs::write(
                &script,
                APPLY_UPDATE_PS1.replace("Save-Transaction 'installed'", hook),
            )?;
            let output = std::process::Command::new("powershell.exe")
                .env_remove("PSModulePath")
                .creation_flags(0x08000000)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(script)
                .args(["-ParentPid", "2147483647", "-InstallDir"])
                .arg(&install)
                .arg("-StagedDir")
                .arg(stage)
                .args([
                    "-OldVersion",
                    "1",
                    "-ExpectedManifest",
                    &sha256_file(&sums)?,
                    "-Relaunch",
                    "0",
                ])
                .output()?;
            assert_eq!(
                output.status.code(),
                Some(2),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let expected = if locked {
                "recovery_required"
            } else {
                "rolled_back"
            };
            assert_eq!(
                fs::read_to_string(root.join("last-install-status.txt"))?,
                expected
            );
            let j: Value =
                serde_json::from_slice(&fs::read(root.join("install-transaction.json"))?)?;
            assert_eq!(j["status"], expected);
            assert_eq!(
                fs::read(install.join(if locked { "sample.old" } else { "sample" }))?,
                b"old"
            );
            let _ = fs::remove_dir_all(root);
        }
        Ok(())
    }
    #[test]
    fn atomic_swap_succeeds_with_cleanup_and_rolls_back_byte_for_byte_on_error() {
        let root = temp_test_dir("atomic-swap");
        let install_dir = root.join("install");
        let staged_dir = root.join("staged");
        fs::create_dir_all(&install_dir).unwrap();
        fs::create_dir_all(&staged_dir).unwrap();

        let old_exe = b"OLD-V320-LUMABROWSE-EXE";
        let old_ctl = b"OLD-V320-LUMACTL-EXE";
        let old_wv = b"OLD-V320-WEBVIEW2-DLL";
        fs::write(install_dir.join("LumaBrowse.exe"), old_exe).unwrap();
        fs::write(install_dir.join("lumactl.exe"), old_ctl).unwrap();
        fs::write(install_dir.join("WebView2Loader.dll"), old_wv).unwrap();

        let new_exe = b"NEW-V330-LUMABROWSE-EXE-UPGRADED";
        let new_ctl = b"NEW-V330-LUMACTL-EXE-UPGRADED";
        let new_wv = b"NEW-V330-WEBVIEW2-DLL-UPGRADED";
        fs::write(staged_dir.join("LumaBrowse.exe"), new_exe).unwrap();
        fs::write(staged_dir.join("lumactl.exe"), new_ctl).unwrap();
        fs::write(staged_dir.join("WebView2Loader.dll"), new_wv).unwrap();
        let sums = format!(
            "{}  LumaBrowse.exe\n{}  lumactl.exe\n{}  WebView2Loader.dll\n",
            sha256_bytes(new_exe),
            sha256_bytes(new_ctl),
            sha256_bytes(new_wv),
        );
        fs::write(staged_dir.join("SHA256SUMS.txt"), sums).unwrap();

        // 1. Mid-swap error on the 2nd file MUST rollback every single original binary byte-for-byte!
        let mut count = 0usize;
        let fail_res = apply_staged_files_atomic_with_hook(&install_dir, &staged_dir, |_| {
            count += 1;
            if count == 2 {
                return Err("simulated mid-swap disk IO error".into());
            }
            Ok(())
        });
        assert!(fail_res.is_err());
        assert_eq!(
            fs::read(install_dir.join("LumaBrowse.exe")).unwrap(),
            old_exe
        );
        assert_eq!(fs::read(install_dir.join("lumactl.exe")).unwrap(), old_ctl);
        assert_eq!(
            fs::read(install_dir.join("WebView2Loader.dll")).unwrap(),
            old_wv
        );
        assert!(!install_dir.join("LumaBrowse.exe.old").exists());

        // 2. Clean swap succeeds + creates backups removed individually by their owner
        let backups = apply_staged_files_atomic(&install_dir, &staged_dir).expect("atomic swap");
        assert_eq!(backups.len(), 3);
        assert_eq!(
            fs::read(install_dir.join("LumaBrowse.exe")).unwrap(),
            new_exe
        );
        assert_eq!(fs::read(install_dir.join("lumactl.exe")).unwrap(), new_ctl);
        assert_eq!(
            fs::read(install_dir.join("WebView2Loader.dll")).unwrap(),
            new_wv
        );
        assert!(install_dir.join("LumaBrowse.exe.old").is_file());

        for file in backups {
            fs::remove_file(file).unwrap()
        }
        assert!(!install_dir.join("LumaBrowse.exe.old").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn optional_exit_queue_rejects_changed_manifest_and_unlisted_files() {
        let root = temp_test_dir("exit-guard");
        let zip = root.join("fixture.zip");
        fs::write(&zip, build_valid_portable_zip(None, false)).unwrap();
        let staged = root.join("staged");
        extract_update_zip_safe(&zip, &staged).unwrap();
        let manager = UpdaterManager::new();
        assert!(!manager.install_pending(&root, &root, false).unwrap());
        let sum = staged.join("SHA256SUMS.txt");
        let expected = sha256_file(&sum).unwrap();
        verify_pending(&staged, &expected).unwrap();
        fs::write(staged.join("unlisted.ini"), b"unexpected").unwrap();
        assert!(verify_pending(&staged, &expected).is_err());
        fs::remove_file(staged.join("unlisted.ini")).unwrap();
        let original = fs::read_to_string(&sum).unwrap();
        fs::write(&sum, format!("{original}\n")).unwrap();
        assert!(verify_pending(&staged, &expected).is_err());
        manager.set_install_on_exit(true);
        assert!(!manager.install_pending(&root, &root, false).unwrap());
        let _ = fs::remove_dir_all(root);
    }
}
