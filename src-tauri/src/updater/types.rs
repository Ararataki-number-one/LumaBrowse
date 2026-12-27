use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

/// Transport-agnostic UI event callback so `crate::updater` never imports `tauri::AppHandle`.
pub type UpdaterEventEmitter = Arc<dyn Fn(&str, Value) + Send + Sync>;

pub const PRIMARY_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/Ararataki-number-one/LumaBrowse/main/updates/latest.json";
pub const FALLBACK_GITHUB_RELEASE_URL: &str =
    "https://api.github.com/repos/Ararataki-number-one/LumaBrowse/releases/latest";

pub(super) const OFFICIAL_REPO_PREFIX: &str = "/Ararataki-number-one/LumaBrowse/";
pub(super) const OFFICIAL_API_PREFIX: &str = "/repos/Ararataki-number-one/LumaBrowse/";
pub(super) const MAX_REDIRECT_HOPS: usize = 5;
pub(super) const MAX_MANIFEST_BYTES: usize = 512 * 1024;
pub(super) const MAX_ZIP_EXTRACTED_BYTES: u64 = 256 * 1024 * 1024;
pub(super) const MAX_ZIP_FILES: usize = 4_096;
pub(super) const REQUIRED_PACKAGE_FILES: &[&str] =
    &["LumaBrowse.exe", "lumactl.exe", "WebView2Loader.dll"];
pub(super) const UPDATE_USER_AGENT: &str = concat!("LumaBrowse/", env!("CARGO_PKG_VERSION"));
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
