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
pub(crate) use transport::{BridgeGuard, build_updater_http_client};
mod archive;
mod cleanup;
mod download;
mod entries;
#[cfg(test)]
mod fuzz;
mod helper;
mod integrity;
mod manager;
mod manifest;
mod policy;
#[cfg(test)]
mod regressions;
mod swap;
#[cfg(test)]
mod tests;
mod transport;
mod types;
mod version;
pub use archive::{extract_update_zip_safe, locate_and_verify_extracted_package};
pub use download::download_and_verify_update;
pub use integrity::{parse_sha256sums, sha256_file};
pub use manager::UpdaterManager;
pub use manifest::fetch_update_manifest;
pub use policy::validate_update_url;
pub use swap::{apply_staged_files_atomic, is_dir_writable};
pub use types::{
    AppUpdateStatus, FALLBACK_GITHUB_RELEASE_URL, PRIMARY_MANIFEST_URL, UpdateDownloadProgress,
    UpdateManifest, UpdaterEventEmitter,
};
pub use version::{compare_semver, parse_updated_from_arg, test_manifest_url_override};
