use crate::core::model::BookmarkItem;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type CloudWorkbenchBundle = crate::sync::workbench_sync::WorkbenchSyncPayload;
pub const ENV_SCHEMA_V2: &str = "lumapocket.env.v2";
pub const BUNDLE_SCHEMA_V2: &str = "lumapocket.bundle.v2";
pub const MAX_SYNC_COOKIES: usize = 2000;
pub const MAX_LPENV_RAW_JSON_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_LPENV_GZIP_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_LPENV_CIPHERTEXT_BYTES: usize = 48 * 1024 * 1024;
pub const MAX_LPENV_BYTES: usize = MAX_LPENV_CIPHERTEXT_BYTES;
pub(super) const CONFLICT_SUFFIX: &str = "（冲突副本）";

/// Standardized cross-platform environment payload shared by online RPC and offline `.lpenv`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedEnvPayload {
    pub schema: String,
    pub sync_uuid: String,
    pub revision: u64,
    pub updated_at_ms: i64,
    pub identity: SyncedIdentity,
    pub fingerprints: SyncedFingerprints,
    #[serde(default)]
    pub cookies: Vec<SyncedCookie>,
    #[serde(default)]
    pub vault: Vec<SyncedVaultEntry>,
    #[serde(default)]
    pub bookmarks: Vec<BookmarkItem>,
    #[serde(default)]
    pub network: SyncedNetwork,
    #[serde(default)]
    pub tabs: SyncedTabs,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedIdentity {
    pub name: String,
    pub group: String,
    pub note: String,
    pub tags: Vec<String>,
    pub color: u8,
    pub favorite: bool,
    pub home_url: String,
    pub startup_pages: Vec<String>,
    pub restore_tabs: bool,
    pub page_zoom_percent: u16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedFingerprints {
    pub shared_policy: SharedFingerprintPolicy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mobile: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SharedFingerprintPolicy {
    pub timezone_mode: String,
    pub timezone: String,
    pub language_mode: String,
    pub languages: Vec<String>,
    pub geolocation_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo: Option<SyncedGeoCoords>,
    pub webrtc_policy: String,
    pub do_not_track: String,
    pub protections: SyncedProtections,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedGeoCoords {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedProtections {
    pub canvas: bool,
    pub webgl: bool,
    pub audio: bool,
    pub client_rects: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub host_only: bool,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<f64>,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: String,
}

impl Default for SyncedCookie {
    fn default() -> Self {
        Self {
            name: String::new(),
            value: String::new(),
            domain: String::new(),
            host_only: false,
            path: "/".to_owned(),
            expires: None,
            http_only: false,
            secure: false,
            same_site: "unspecified".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedVaultEntry {
    pub id: String,
    pub title: String,
    pub url: String,
    pub domain: String,
    pub username: String,
    pub password: String,
    pub totp_secret: String,
    pub note: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedNetwork {
    pub prefer_pc_tunnel: bool,
    pub fallback_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard: Option<StandardProxySpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mihomo: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_hint: Option<GeoHint>,
}

impl Drop for StandardProxySpec {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.password.zeroize();
        self.username.zeroize();
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StandardProxySpec {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct GeoHint {
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub last_exit_ip: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedTabs {
    pub active_index: usize,
    pub urls: Vec<String>,
}

/// Offline `.lpenv` bundle schema wrapped by gzip + `age`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LpenvBundle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_quota_pool: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vault: Vec<SyncedVaultEntry>,
    pub schema: String,
    pub exported_at_ms: i64,
    pub environments: Vec<SyncedEnvPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench: Option<CloudWorkbenchBundle>,
}

/// Module selection flags for `env.pull` and `.lpenv` export.
#[derive(Debug, Clone, Copy)]
pub struct PullModules {
    pub cookies: bool,
    pub vault: bool,
    pub bookmarks: bool,
    pub network: bool,
    pub tabs: bool,
}

impl PullModules {
    pub fn all() -> Self {
        Self {
            cookies: true,
            vault: true,
            bookmarks: true,
            network: true,
            tabs: true,
        }
    }

    pub fn from_list(list: Option<&[String]>) -> Self {
        let Some(items) = list.filter(|v| !v.is_empty()) else {
            return Self::all();
        };
        let mut m = Self {
            cookies: false,
            vault: false,
            bookmarks: false,
            network: false,
            tabs: false,
        };
        for raw in items {
            match raw.trim().to_ascii_lowercase().as_str() {
                "cookies" | "cookie" => m.cookies = true,
                "vault" | "accounts" | "2fa" => m.vault = true,
                "bookmarks" | "bookmark" => m.bookmarks = true,
                "network" | "proxy" => m.network = true,
                "tabs" | "tab" => m.tabs = true,
                "all" => return Self::all(),
                _ => {}
            }
        }
        m
    }
}

/// Result summary for vault merge operations.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultMergeStats {
    pub added: usize,
    pub updated: usize,
    pub deleted: usize,
    pub conflicts: usize,
    pub ignored_stale: usize,
}

/// Non-destructive preview of an `.lpenv` bundle prior to import.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LpenvPreviewEnv {
    pub sync_uuid: String,
    pub name: String,
    pub group: String,
    pub action: String, // "new" | "update"
    pub existing_profile_id: Option<u32>,
    pub existing_name: Option<String>,
    pub cookie_count: usize,
    pub vault_count: usize,
    pub bookmark_count: usize,
    pub tab_count: usize,
    pub has_proxy: bool,
    pub has_desktop_fingerprint: bool,
    pub has_mobile_fingerprint: bool,
    pub desktop_fingerprint_preserved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LpenvPreviewReport {
    pub schema: String,
    pub exported_at_ms: i64,
    pub total_environments: usize,
    pub new_count: usize,
    pub update_count: usize,
    pub environments: Vec<LpenvPreviewEnv>,
}

/// Commit summary returned after importing an `.lpenv` bundle.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LpenvImportReport {
    pub created_profiles: usize,
    pub updated_profiles: usize,
    pub cookies_staged: usize,
    pub bookmarks_added: usize,
    pub vault: VaultMergeStats,
    pub profile_ids: Vec<u32>,
}

/// Result of merging a pushed/imported `SyncedEnvPayload` into an existing profile.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvMergeSummary {
    pub sync_uuid: String,
    pub profile_id: u32,
    pub revision: u64,
    pub added_cookies: usize,
    pub updated_cookies: usize,
    pub total_cookies: usize,
    pub bookmarks_added: usize,
    pub vault: VaultMergeStats,
    pub desktop_fingerprint_preserved: bool,
}
