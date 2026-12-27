//! LumaPocket Sync v2.0 standardized `SyncedEnvPayload` (`lumapocket.env.v2`),
//! strict cross-platform normalization (Cookies / Vault 2FA / Desktop 46-item fingerprint invariance),
//! and standard `age 0.13` + gzip `.lpenv` offline bundle export / diff preview / import.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::str::FromStr;

use age::secrecy::SecretString;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::accounts::{PlatformAccount, decode_base32, extract_totp_secret};
use crate::browser::cookies::CookieItem;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::{
    BookmarkItem, Library, Profile, ProfileConfig, label, multiline_note, new_sync_uuid, now,
    now_ms,
};
use crate::network::address::{proxy_parts, valid};
use crate::sync::node::SyncResult;

pub type CloudWorkbenchBundle = super::workbench_sync::WorkbenchSyncPayload;
pub const ENV_SCHEMA_V2: &str = "lumapocket.env.v2";
pub const BUNDLE_SCHEMA_V2: &str = "lumapocket.bundle.v2";
pub const MAX_SYNC_COOKIES: usize = 2000;
pub const MAX_LPENV_RAW_JSON_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_LPENV_GZIP_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_LPENV_CIPHERTEXT_BYTES: usize = 48 * 1024 * 1024;
pub const MAX_LPENV_BYTES: usize = MAX_LPENV_CIPHERTEXT_BYTES;
struct LimitedWriter(usize, zeroize::Zeroizing<Vec<u8>>);
impl LimitedWriter {
    fn new(limit: usize) -> Self {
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
pub(super) fn bundle_bytes(bundle: &LpenvBundle) -> SyncResult<zeroize::Zeroizing<Vec<u8>>> {
    let mut out = LimitedWriter::new(MAX_LPENV_RAW_JSON_BYTES);
    serde_json::to_writer(&mut out, bundle)?;
    Ok(out.1)
}
pub fn read_bundle(path: &str) -> SyncResult<Vec<u8>> {
    let mut out = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_LPENV_BYTES as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() > MAX_LPENV_BYTES {
        return Err("lpenv_ciphertext_limit".into());
    }
    Ok(out)
}
const CONFLICT_SUFFIX: &str = "（冲突副本）";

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

/// Normalizes a cookie `sameSite` value to lowercase `lax | strict | none | unspecified`.
pub fn normalize_same_site(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lax" => "lax".to_owned(),
        "strict" => "strict".to_owned(),
        "none" | "no_restriction" => "none".to_owned(),
        _ => "unspecified".to_owned(),
    }
}

/// Normalizes cookies strictly per `SYNC_PROTOCOL_V2.md §4.2`:
/// - `sameSite` lowercase `lax | strict | none | unspecified`
/// - `sameSite == "none"` forces `secure = true`
/// - `hostOnly == true` strips leading `.`
/// - Deduplicates by `(name, cleanDomain.to_lowercase(), hostOnly, path)`
/// - Caps at `2000` cookies per environment (preferring non-expired / newest expiry)
pub fn normalize_synced_cookies(raw: Vec<SyncedCookie>) -> Vec<SyncedCookie> {
    let now_secs = now() as f64;
    let mut dedup: HashMap<(String, String, bool, String), (usize, SyncedCookie)> =
        HashMap::with_capacity(raw.len().min(MAX_SYNC_COOKIES));

    for (order_idx, mut c) in raw.into_iter().enumerate() {
        let name = c.name.trim().to_owned();
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_|~\x60".contains(&b))
        {
            continue;
        }
        let clean_domain = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
        if clean_domain.is_empty()
            || clean_domain.len() > 253
            || clean_domain.contains('%')
            || clean_domain.chars().any(char::is_control)
        {
            continue;
        }
        let path = if c.path.trim().is_empty() {
            "/".to_owned()
        } else {
            c.path.trim().to_owned()
        };
        if !path.starts_with('/')
            || path.contains([';', '\\'])
            || c.value.contains(';')
            || path
                .chars()
                .chain(c.value.chars())
                .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        {
            continue;
        }

        let same_site = normalize_same_site(&c.same_site);
        let secure = if same_site == "none" { true } else { c.secure };
        let expires = c.expires.filter(|v| v.is_finite() && *v > 0.0);

        c.name = name;
        c.domain = clean_domain;
        c.path = path;
        c.same_site = same_site;
        c.secure = secure;
        c.expires = expires;

        let key = (
            c.name.clone(),
            c.domain.clone(),
            c.host_only,
            c.path.clone(),
        );
        dedup.insert(key, (order_idx, c));
    }

    let mut entries: Vec<(usize, SyncedCookie)> = dedup.into_values().collect();
    if entries.len() > MAX_SYNC_COOKIES {
        // Prefer non-expired (session or expires > now) first, then highest expiry / newest insertion.
        entries.sort_by(|(idx_a, a), (idx_b, b)| {
            let a_live = a.expires.is_none_or(|e| e > now_secs);
            let b_live = b.expires.is_none_or(|e| e > now_secs);
            b_live
                .cmp(&a_live)
                .then_with(|| {
                    let ea = a.expires.unwrap_or(f64::MAX);
                    let eb = b.expires.unwrap_or(f64::MAX);
                    eb.total_cmp(&ea)
                })
                .then_with(|| idx_b.cmp(idx_a))
        });
        entries.truncate(MAX_SYNC_COOKIES);
    } else {
        entries.sort_by_key(|(idx, _)| *idx);
    }

    entries.into_iter().map(|(_, c)| c).collect()
}

/// Converts LumaBrowse's internal `CookieItem` to cross-platform `SyncedCookie`.
pub fn cookie_item_to_synced(item: &CookieItem) -> SyncedCookie {
    let trimmed = item.domain.trim();
    let host_only = !trimmed.starts_with('.');
    let clean_domain = trimmed.trim_start_matches('.').to_ascii_lowercase();
    let same_site = normalize_same_site(&item.same_site);
    let secure = if same_site == "none" {
        true
    } else {
        item.secure
    };
    SyncedCookie {
        name: item.name.clone(),
        value: item.value.clone(),
        domain: clean_domain,
        host_only,
        path: if item.path.is_empty() {
            "/".to_owned()
        } else {
            item.path.clone()
        },
        expires: item.expires.filter(|v| v.is_finite() && *v > 0.0),
        http_only: item.http_only,
        secure,
        same_site,
    }
}

/// Converts a normalized `SyncedCookie` into LumaBrowse's internal `CookieItem` (for CDP/staging).
pub fn synced_cookie_to_item(c: &SyncedCookie) -> Option<CookieItem> {
    let clean = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
    if clean.is_empty() {
        return None;
    }
    let domain = if c.host_only || clean.parse::<std::net::IpAddr>().is_ok() {
        clean
    } else {
        format!(".{clean}")
    };
    let same_site = match normalize_same_site(&c.same_site).as_str() {
        "none" => "none".to_owned(),
        "strict" => "strict".to_owned(),
        _ => "lax".to_owned(),
    };
    let mut item = CookieItem {
        name: c.name.clone(),
        value: c.value.clone(),
        domain,
        path: if c.path.is_empty() {
            "/".to_owned()
        } else {
            c.path.clone()
        },
        expires: c.expires.filter(|v| v.is_finite() && *v > 0.0),
        http_only: c.http_only,
        secure: if same_site == "none" { true } else { c.secure },
        same_site,
    };
    item.normalize().ok()?;
    Some(item)
}

/// Extracts and normalizes a TOTP secret to uppercase whitespace-free Base32.
/// Returns `Ok(String::new())` for empty input.
pub fn normalize_totp_for_sync(raw: &str) -> SyncResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let cleaned = extract_totp_secret(trimmed)?;
    decode_base32(&cleaned)?;
    Ok(cleaned)
}

fn domain_from_url(url_str: &str) -> String {
    url::Url::parse(url_str)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_default()
}

fn make_conflict_title(base: &str) -> String {
    let clean = base.trim();
    if clean.ends_with(CONFLICT_SUFFIX) {
        return clean.chars().take(40).collect();
    }
    let suffix_chars = CONFLICT_SUFFIX.chars().count();
    let max_prefix = 40usize.saturating_sub(suffix_chars);
    let prefix: String = clean.chars().take(max_prefix).collect();
    format!("{prefix}{CONFLICT_SUFFIX}")
}

/// Converts a local `PlatformAccount` to cross-platform `SyncedVaultEntry`.
pub fn account_to_synced_vault(acc: &PlatformAccount) -> SyncedVaultEntry {
    let totp =
        normalize_totp_for_sync(&acc.totp_secret).unwrap_or_else(|_| acc.totp_secret.clone());
    SyncedVaultEntry {
        id: acc.id.clone(),
        title: acc.platform.clone(),
        url: acc.url.clone(),
        domain: domain_from_url(&acc.url),
        username: acc.username.clone(),
        password: acc.password.clone(),
        totp_secret: totp,
        note: acc.note.clone(),
        updated_at_ms: acc.effective_updated_ms(),
        deleted: false,
    }
}

/// Merges incoming vault/2FA entries into `Library` with tombstone & conflict-copy protection:
/// - `totpSecret` normalized to uppercase whitespace-free Base32
/// - `deleted: true` tombstones prevent resurrection of older versions
/// - On password/TOTP conflict for the same `id`, NEVER drops a secret: keeps newer entry as
///   primary and preserves older entry as `<title>（冲突副本）`!
pub fn merge_vault_entries(
    lib: &mut Library,
    incoming: &[SyncedVaultEntry],
    bind_profile_id: Option<u32>,
) -> VaultMergeStats {
    let mut stats = VaultMergeStats::default();
    let now_ts_ms = now_ms();

    for raw_entry in incoming {
        let id = raw_entry.id.trim().to_owned();
        if id.is_empty() {
            continue;
        }
        let incoming_ts_ms = if raw_entry.updated_at_ms > 0 {
            raw_entry.updated_at_ms
        } else {
            now_ts_ms
        };

        if raw_entry.deleted {
            let entry_tomb = lib
                .deleted_accounts
                .entry(id.clone())
                .or_insert(incoming_ts_ms);
            if incoming_ts_ms > *entry_tomb {
                *entry_tomb = incoming_ts_ms;
            }
            if let Some(pos) = lib.accounts.iter().position(|a| a.id == id) {
                if incoming_ts_ms >= lib.accounts[pos].effective_updated_ms() {
                    lib.accounts.remove(pos);
                    stats.deleted += 1;
                } else {
                    stats.ignored_stale += 1;
                }
            }
            continue;
        }

        // Tombstone guard: prevent resurrecting deleted accounts from older replicas.
        if let Some(&tomb_ms) = lib.deleted_accounts.get(&id)
            && tomb_ms >= incoming_ts_ms
        {
            stats.ignored_stale += 1;
            continue;
        }

        let clean_totp = normalize_totp_for_sync(&raw_entry.totp_secret).unwrap_or_default();
        let clean_title = label(
            if raw_entry.title.trim().is_empty() {
                if raw_entry.domain.trim().is_empty() {
                    "已同步账号"
                } else {
                    raw_entry.domain.trim()
                }
            } else {
                raw_entry.title.trim()
            },
            40,
            true,
        )
        .unwrap_or_else(|_| "已同步账号".to_owned());
        let clean_user = label(
            if raw_entry.username.trim().is_empty() {
                "unknown"
            } else {
                raw_entry.username.trim()
            },
            160,
            true,
        )
        .unwrap_or_else(|_| "unknown".to_owned());
        let clean_url = if !raw_entry.url.trim().is_empty() && valid(raw_entry.url.trim()) {
            raw_entry.url.trim().to_owned()
        } else if !raw_entry.domain.trim().is_empty() {
            let candidate = format!("https://{}", raw_entry.domain.trim());
            if valid(&candidate) {
                candidate
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let clean_note = label(raw_entry.note.trim(), 180, false).unwrap_or_default();
        let clean_pass: String = raw_entry
            .password
            .chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect();

        if let Some(pos) = lib.accounts.iter().position(|a| a.id == id) {
            let local = lib.accounts[pos].clone();
            let local_ms = local.effective_updated_ms();

            let pass_conflict = !local.password.is_empty()
                && !clean_pass.is_empty()
                && local.password != clean_pass;
            let totp_conflict = !local.totp_secret.is_empty()
                && !clean_totp.is_empty()
                && local.totp_secret != clean_totp;
            let secret_wiped = (!local.password.is_empty() && clean_pass.is_empty())
                || (!local.totp_secret.is_empty() && clean_totp.is_empty());

            let incoming_acc = PlatformAccount {
                id: id.clone(),
                profile_id: bind_profile_id.unwrap_or(local.profile_id),
                platform: clean_title,
                url: clean_url,
                username: clean_user,
                password: clean_pass,
                totp_secret: clean_totp,
                note: clean_note,
                updated: (incoming_ts_ms / 1000).max(1) as u64,
                updated_ms: incoming_ts_ms,
            };

            if pass_conflict || totp_conflict || secret_wiped {
                // NEVER silently drop a password or 2FA secret!
                let (primary, mut loser) = if incoming_ts_ms >= local_ms {
                    (incoming_acc, local)
                } else {
                    (local, incoming_acc)
                };
                lib.accounts[pos] = primary;
                loser.id = format!("conflict-{}", new_sync_uuid());
                loser.platform = make_conflict_title(&loser.platform);
                loser.updated = now();
                loser.updated_ms = now_ts_ms;
                // Avoid duplicate identical conflict copies on repeated syncs.
                let already_saved = lib.accounts.iter().any(|existing| {
                    existing.platform == loser.platform
                        && existing.username == loser.username
                        && existing.password == loser.password
                        && existing.totp_secret == loser.totp_secret
                });
                if !already_saved && lib.accounts.len() < crate::accounts::MAX_ACCOUNTS {
                    lib.accounts.push(loser);
                }
                lib.deleted_accounts.remove(&id);
                stats.conflicts += 1;
            } else if incoming_ts_ms > local_ms {
                lib.accounts[pos] = incoming_acc;
                lib.deleted_accounts.remove(&id);
                stats.updated += 1;
            } else {
                stats.ignored_stale += 1;
            }
        } else {
            if lib.accounts.len() >= crate::accounts::MAX_ACCOUNTS {
                continue;
            }
            lib.deleted_accounts.remove(&id);
            let mut acc = PlatformAccount {
                id,
                profile_id: bind_profile_id.unwrap_or(0),
                platform: clean_title,
                url: clean_url,
                username: clean_user,
                password: clean_pass,
                totp_secret: clean_totp,
                note: clean_note,
                updated: (incoming_ts_ms / 1000).max(1) as u64,
                updated_ms: incoming_ts_ms,
            };
            if acc.normalize().is_ok() {
                acc.updated_ms = incoming_ts_ms;
                lib.accounts.push(acc);
                stats.added += 1;
            }
        }
    }

    stats
}

/// Extracts `GeoHint` for a profile by checking its bound `Route` (if any) and fingerprint timezone.
pub fn profile_geo_hint(lib: &Library, profile: &Profile) -> Option<GeoHint> {
    if !profile.config.proxy.is_empty()
        && let Some(route) = lib
            .routes
            .iter()
            .find(|r| r.address == profile.config.proxy)
        && (!route.country_code.is_empty()
            || !route.city.is_empty()
            || !route.timezone.is_empty()
            || !route.last_ip.is_empty())
    {
        return Some(GeoHint {
            country_code: route.country_code.clone(),
            city: route.city.clone(),
            timezone: if route.timezone.is_empty() {
                profile.config.fingerprint.timezone.clone()
            } else {
                route.timezone.clone()
            },
            last_exit_ip: route.last_ip.clone(),
        });
    }
    if !profile.config.fingerprint.timezone.is_empty() {
        return Some(GeoHint {
            country_code: String::new(),
            city: String::new(),
            timezone: profile.config.fingerprint.timezone.clone(),
            last_exit_ip: String::new(),
        });
    }
    None
}

fn shared_policy_from_fp(fp: &FingerprintConfig) -> SharedFingerprintPolicy {
    SharedFingerprintPolicy {
        timezone_mode: fp.timezone_mode.clone(),
        timezone: fp.timezone.clone(),
        language_mode: fp.language_mode.clone(),
        languages: fp.languages.clone(),
        geolocation_mode: fp.geolocation_mode.clone(),
        geo: Some(SyncedGeoCoords {
            latitude: fp.geo_latitude,
            longitude: fp.geo_longitude,
            accuracy: fp.geo_accuracy,
        }),
        webrtc_policy: fp.webrtc.clone(),
        do_not_track: fp.do_not_track.clone(),
        protections: SyncedProtections {
            canvas: fp.canvas != "off",
            webgl: fp.webgl_image != "off" || fp.webgl_metadata != "off",
            audio: fp.audio != "off",
            client_rects: fp.client_rects != "off",
        },
    }
}

fn network_from_profile(lib: &Library, profile: &Profile) -> SyncedNetwork {
    let standard = proxy_parts(&profile.config.proxy)
        .ok()
        .flatten()
        .map(|parts| StandardProxySpec {
            scheme: parts.scheme.clone(),
            host: parts.host.clone(),
            port: parts.port,
            username: parts.credentials.as_ref().map(|(u, _)| u.clone()),
            password: parts.credentials.as_ref().map(|(_, p)| p.clone()),
        });
    let fallback_mode = if standard.is_some() {
        "standard".to_owned()
    } else {
        "direct".to_owned()
    };
    SyncedNetwork {
        prefer_pc_tunnel: true,
        fallback_mode,
        standard,
        mihomo: None,
        geo_hint: profile_geo_hint(lib, profile),
    }
}

fn proxy_string_from_standard(spec: &StandardProxySpec) -> Option<String> {
    let scheme = spec.scheme.trim().to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "socks5")
        || spec.host.trim().is_empty()
        || spec.port == 0
    {
        return None;
    }
    let host = if spec.host.contains(':') && !spec.host.starts_with('[') {
        format!("[{}]", spec.host.trim())
    } else {
        spec.host.trim().to_owned()
    };
    let raw = match (&spec.username, &spec.password) {
        (Some(u), Some(p)) if !u.is_empty() && !p.is_empty() => {
            format!(
                "{scheme}://{}:{}@{host}:{}",
                url::form_urlencoded::byte_serialize(u.as_bytes()).collect::<String>(),
                url::form_urlencoded::byte_serialize(p.as_bytes()).collect::<String>(),
                spec.port
            )
        }
        _ => format!("{scheme}://{host}:{}", spec.port),
    };
    crate::network::address::proxy_arg(&raw).ok()?;
    Some(raw)
}

/// Builds a standardized `SyncedEnvPayload` (`lumapocket.env.v2`) from a desktop `Profile`.
pub fn build_env_payload(
    lib: &Library,
    profile: &Profile,
    raw_cookies: &[CookieItem],
    active_urls: &[String],
    modules: PullModules,
) -> SyncedEnvPayload {
    let sync_uuid = if profile.sync_uuid.trim().is_empty() {
        new_sync_uuid()
    } else {
        profile.sync_uuid.clone()
    };
    let cookies = if modules.cookies {
        let converted: Vec<SyncedCookie> = raw_cookies.iter().map(cookie_item_to_synced).collect();
        normalize_synced_cookies(converted)
    } else {
        Vec::new()
    };

    let vault = if modules.vault {
        lib.accounts
            .iter()
            .filter(|a| a.profile_id == profile.id)
            .map(account_to_synced_vault)
            .collect()
    } else {
        Vec::new()
    };

    let bookmarks = if modules.bookmarks {
        profile.bookmarks_list()
    } else {
        Vec::new()
    };

    let network = if modules.network {
        network_from_profile(lib, profile)
    } else {
        SyncedNetwork::default()
    };

    let tabs = if modules.tabs {
        let urls = if !active_urls.is_empty() {
            active_urls.to_vec()
        } else if !profile.last_tabs.is_empty() {
            profile.last_tabs.clone()
        } else {
            profile.startup_urls()
        };
        SyncedTabs {
            active_index: profile.active_tab.min(urls.len().saturating_sub(1)),
            urls,
        }
    } else {
        SyncedTabs::default()
    };

    let desktop_fp = serde_json::to_value(&profile.config.fingerprint).ok();

    SyncedEnvPayload {
        schema: ENV_SCHEMA_V2.to_owned(),
        sync_uuid,
        revision: profile.sync_revision.max(1),
        updated_at_ms: (profile.modified as i64).saturating_mul(1000).max(now_ms()),
        identity: SyncedIdentity {
            name: profile.config.name.clone(),
            group: profile.config.group.clone(),
            note: profile.config.note.clone(),
            tags: profile.config.tags.clone(),
            color: profile.color,
            favorite: profile.favorite,
            home_url: profile.config.home.clone(),
            startup_pages: profile.config.pages.clone(),
            restore_tabs: profile.config.restore,
            page_zoom_percent: profile.config.zoom,
        },
        fingerprints: SyncedFingerprints {
            shared_policy: shared_policy_from_fp(&profile.config.fingerprint),
            desktop: desktop_fp,
            mobile: profile.mobile_fingerprint.clone(),
        },
        cookies,
        vault,
        bookmarks,
        network,
        tabs,
    }
}

/// Applies an incoming `SyncedEnvPayload` onto an EXISTING desktop profile.
///
/// **CRITICAL INVARIANT**: Desktop's 46-item `profile.config.fingerprint` is NEVER overwritten
/// or mutated (0 bytes changed!). Only `mobile_fingerprint`, bookmarks, tabs, metadata (for
/// offline `.lpenv` updates), and vault entries are merged, and normalized `CookieItem`s are
/// returned for live CDP injection or DPAPI staging.
pub fn apply_env_payload_to_existing_profile(
    lib: &mut Library,
    profile_id: u32,
    payload: &SyncedEnvPayload,
    from_phone: bool,
    handoff: bool,
) -> SyncResult<(EnvMergeSummary, Vec<CookieItem>)> {
    if payload.schema != ENV_SCHEMA_V2 {
        return Err(format!("不支持的环境同步协议版本：{}", payload.schema).into());
    }

    let normalized_cookies = normalize_synced_cookies(payload.cookies.clone());
    let cookie_items: Vec<CookieItem> = normalized_cookies
        .iter()
        .filter_map(synced_cookie_to_item)
        .collect();

    let vault_stats = merge_vault_entries(lib, &payload.vault, Some(profile_id));

    let group_to_ensure = if !from_phone && !payload.identity.group.trim().is_empty() {
        label(&payload.identity.group, 30, false).ok()
    } else {
        None
    };

    let (sync_uuid, revision, bookmarks_added) = {
        let profile = lib.get_mut(profile_id)?;
        profile.ensure_sync_uuid();

        // Store mobile fingerprint opaquely; NEVER touch desktop 46-item `profile.config.fingerprint`!
        if let Some(ref mob) = payload.fingerprints.mobile {
            profile.mobile_fingerprint = Some(mob.clone());
        }

        // Merge bookmarks cleanly
        let bm_added = if !payload.bookmarks.is_empty() {
            let valid_bms: Vec<BookmarkItem> = payload
                .bookmarks
                .iter()
                .filter(|b| valid(b.url.trim()))
                .cloned()
                .collect();
            profile.merge_bookmarks(&valid_bms).unwrap_or(0)
        } else {
            0
        };

        // Update tabs if provided
        let clean_tabs: Vec<String> = payload
            .tabs
            .urls
            .iter()
            .map(|u| u.trim().to_owned())
            .filter(|u| valid(u))
            .take(crate::core::model::MAX_TABS)
            .collect();
        if !clean_tabs.is_empty() {
            profile.active_tab = payload.tabs.active_index.min(clean_tabs.len() - 1);
            profile.last_tabs = clean_tabs;
        }

        // For offline `.lpenv` updates, also apply safe identity metadata updates
        if !from_phone {
            if let Ok(clean_name) = label(&payload.identity.name, 40, true) {
                profile.config.name = clean_name;
            }
            if let Some(ref g) = group_to_ensure {
                profile.config.group = if g == "默认项目" {
                    String::new()
                } else {
                    g.clone()
                };
            }
            if let Ok(clean_note) = multiline_note(&payload.identity.note, 400) {
                profile.config.note = clean_note;
            }
            if !payload.identity.home_url.trim().is_empty()
                && valid(payload.identity.home_url.trim())
            {
                profile.config.home = payload.identity.home_url.trim().to_owned();
            }
            if profile.config.proxy.is_empty()
                && let Some(ref std_proxy) = payload.network.standard
                && let Some(proxy_str) = proxy_string_from_standard(std_proxy)
            {
                profile.config.proxy = proxy_str;
            }
            profile.color = payload.identity.color.min(7);
            profile.favorite = payload.identity.favorite;
        }

        profile.sync_revision = profile
            .sync_revision
            .max(payload.revision)
            .saturating_add(1);
        profile.modified = now();
        if from_phone {
            profile.last_synced_from_phone_at = Some(now());
            if handoff || !cookie_items.is_empty() || !payload.tabs.urls.is_empty() {
                profile.phone_handoff_pending = true;
            }
        }
        (profile.sync_uuid.clone(), profile.sync_revision, bm_added)
    };

    if let Some(g) = group_to_ensure {
        lib.ensure_group(&g);
    }

    let summary = EnvMergeSummary {
        sync_uuid,
        profile_id,
        revision,
        added_cookies: cookie_items.len(),
        updated_cookies: 0,
        total_cookies: cookie_items.len(),
        bookmarks_added,
        vault: vault_stats,
        desktop_fingerprint_preserved: true,
    };
    Ok((summary, cookie_items))
}

/// Creates a brand-new desktop `Profile` from an imported `.lpenv` `SyncedEnvPayload`.
pub fn create_profile_from_env_payload(
    lib: &mut Library,
    payload: &SyncedEnvPayload,
) -> SyncResult<(u32, Vec<CookieItem>, usize, VaultMergeStats)> {
    if payload.schema != ENV_SCHEMA_V2 {
        return Err(format!("不支持的环境同步协议版本：{}", payload.schema).into());
    }
    if lib.profiles.len() >= crate::core::model::MAX_PROFILES {
        return Err(format!("最多支持 {} 个窗口", crate::core::model::MAX_PROFILES).into());
    }

    let mut config = ProfileConfig::default();
    let raw_name = if payload.identity.name.trim().is_empty() {
        "导入的互通环境"
    } else {
        payload.identity.name.trim()
    };
    config.name = label(raw_name, 40, true).unwrap_or_else(|_| "导入的互通环境".to_owned());
    config.group = label(&payload.identity.group, 30, false).unwrap_or_default();
    if config.group == "默认项目" {
        config.group.clear();
    }
    config.note = multiline_note(&payload.identity.note, 400).unwrap_or_default();
    config.tags = payload
        .identity
        .tags
        .iter()
        .filter_map(|t| label(t, 16, false).ok())
        .filter(|t| !t.is_empty())
        .take(crate::core::model::MAX_TAGS)
        .collect();
    if !payload.identity.home_url.trim().is_empty() && valid(payload.identity.home_url.trim()) {
        config.home = payload.identity.home_url.trim().to_owned();
    }
    config.pages = payload
        .identity
        .startup_pages
        .iter()
        .map(|u| u.trim().to_owned())
        .filter(|u| valid(u))
        .take(8)
        .collect();
    config.restore = payload.identity.restore_tabs;
    if (50..=200).contains(&payload.identity.page_zoom_percent) {
        config.zoom = payload.identity.page_zoom_percent;
    }
    if let Some(ref std_proxy) = payload.network.standard
        && let Some(proxy_str) = proxy_string_from_standard(std_proxy)
    {
        config.proxy = proxy_str;
    }

    // Only apply `desktop` fingerprint when creating a brand-new profile!
    if let Some(ref desktop_val) = payload.fingerprints.desktop
        && let Ok(mut fp) = serde_json::from_value::<FingerprintConfig>(desktop_val.clone())
        && fp.normalize().is_ok()
    {
        config.fingerprint = fp;
    } else {
        let mut fp = FingerprintConfig::generate(Some("windows"), None, "all", None);
        let sp = &payload.fingerprints.shared_policy;
        if !sp.timezone.is_empty() && crate::browser::fingerprint::valid_timezone(&sp.timezone) {
            fp.timezone_mode = if sp.timezone_mode == "system" {
                "system".into()
            } else {
                "custom".into()
            };
            fp.timezone = sp.timezone.clone();
        }
        let valid_langs: Vec<String> = sp
            .languages
            .iter()
            .filter(|l| crate::browser::fingerprint::valid_language(l))
            .cloned()
            .collect();
        if !valid_langs.is_empty() {
            fp.language_mode = "custom".into();
            fp.languages = valid_langs;
        }
        if matches!(sp.webrtc_policy.as_str(), "disabled" | "replace" | "real") {
            fp.webrtc = sp.webrtc_policy.clone();
        }
        let _ = fp.normalize();
        config.fingerprint = fp;
    }
    config.normalize()?;

    let pid = lib.next_id;
    lib.next_id += 1;
    let ts = now();
    let sync_uuid = if uuid::Uuid::parse_str(payload.sync_uuid.trim()).is_ok()
        && lib.find_by_sync_uuid(payload.sync_uuid.trim()).is_none()
    {
        payload.sync_uuid.trim().to_owned()
    } else {
        new_sync_uuid()
    };

    let clean_tabs: Vec<String> = payload
        .tabs
        .urls
        .iter()
        .map(|u| u.trim().to_owned())
        .filter(|u| valid(u))
        .take(crate::core::model::MAX_TABS)
        .collect();
    let active_tab = if clean_tabs.is_empty() {
        0
    } else {
        payload.tabs.active_index.min(clean_tabs.len() - 1)
    };

    let group_name = config.group.clone();
    let mut profile = Profile {
        id: pid,
        config,
        color: payload.identity.color.min(7),
        favorite: payload.identity.favorite,
        last_tabs: clean_tabs,
        active_tab,
        created: ts,
        modified: ts,
        sync_uuid,
        sync_to_phone: true,
        sync_revision: payload.revision.max(1),
        mobile_fingerprint: payload.fingerprints.mobile.clone(),
        last_synced_from_phone_at: None,
        phone_handoff_pending: false,
        ..Default::default()
    };

    let valid_bms: Vec<BookmarkItem> = payload
        .bookmarks
        .iter()
        .filter(|b| valid(b.url.trim()))
        .cloned()
        .collect();
    let bm_added = if !valid_bms.is_empty() {
        profile.merge_bookmarks(&valid_bms).unwrap_or(0)
    } else {
        0
    };

    lib.profiles.push(profile);
    lib.ensure_group(&group_name);

    let normalized_cookies = normalize_synced_cookies(payload.cookies.clone());
    let cookie_items: Vec<CookieItem> = normalized_cookies
        .iter()
        .filter_map(synced_cookie_to_item)
        .collect();
    let vault_stats = merge_vault_entries(lib, &payload.vault, Some(pid));

    Ok((pid, cookie_items, bm_added, vault_stats))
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
pub(super) fn encrypt_lpenv_json(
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
    if compressed.len() > MAX_LPENV_GZIP_BYTES {
        return Err("lpenv_gzip_limit: 超过 32 MiB".into());
    }

    let gz = GzDecoder::new(compressed.as_slice());
    let mut json_bytes = zeroize::Zeroizing::new(Vec::new());
    gz.take(MAX_LPENV_RAW_JSON_BYTES as u64 + 1)
        .read_to_end(&mut json_bytes)?;
    if json_bytes.len() > MAX_LPENV_RAW_JSON_BYTES {
        return Err("lpenv_json_limit: 超过 32 MiB".into());
    }

    let mut bundle: LpenvBundle =
        serde_json::from_slice(&json_bytes).map_err(|e| format!(".lpenv JSON 格式无效：{e}"))?;
    if bundle.schema != BUNDLE_SCHEMA_V2 {
        return Err(format!("不支持的 .lpenv 版本：{}", bundle.schema).into());
    }
    for env in &mut bundle.environments {
        if env.schema != ENV_SCHEMA_V2 {
            return Err(format!("不支持的环境载荷版本：{}", env.schema).into());
        }
        env.cookies = normalize_synced_cookies(std::mem::take(&mut env.cookies));
    }
    Ok(bundle)
}

/// Produces a non-destructive Diff preview for an `.lpenv` bundle against the local `Library`.
pub fn preview_lpenv_bundle(lib: &Library, bundle: &LpenvBundle) -> LpenvPreviewReport {
    let mut new_count = 0usize;
    let mut update_count = 0usize;
    let mut envs = Vec::with_capacity(bundle.environments.len());

    for env in &bundle.environments {
        let existing = lib.find_by_sync_uuid(&env.sync_uuid);
        let (action, existing_profile_id, existing_name, preserved) = match existing {
            Some(p) => {
                update_count += 1;
                (
                    "update".to_owned(),
                    Some(p.id),
                    Some(p.config.name.clone()),
                    true,
                )
            }
            None => {
                new_count += 1;
                ("new".to_owned(), None, None, false)
            }
        };

        envs.push(LpenvPreviewEnv {
            sync_uuid: env.sync_uuid.clone(),
            name: env.identity.name.clone(),
            group: env.identity.group.clone(),
            action,
            existing_profile_id,
            existing_name,
            cookie_count: env.cookies.len(),
            vault_count: env.vault.len(),
            bookmark_count: env.bookmarks.len(),
            tab_count: env.tabs.urls.len(),
            has_proxy: env.network.standard.is_some(),
            has_desktop_fingerprint: env.fingerprints.desktop.is_some(),
            has_mobile_fingerprint: env.fingerprints.mobile.is_some(),
            desktop_fingerprint_preserved: preserved,
        });
    }

    LpenvPreviewReport {
        schema: bundle.schema.clone(),
        exported_at_ms: bundle.exported_at_ms,
        total_environments: envs.len(),
        new_count,
        update_count,
        environments: envs,
    }
}

/// Staged cookies per imported profile `(profile_id, cookies)`.
pub type StagedProfileCookies = Vec<(u32, Vec<CookieItem>)>;

/// Applies selected environments from a decrypted `LpenvBundle` into `Library` and returns
/// `(LpenvImportReport, StagedProfileCookies)` for cookie staging/injection.
pub fn commit_lpenv_bundle(
    lib: &mut Library,
    bundle: &LpenvBundle,
    selected_uuids: &[String],
) -> SyncResult<(LpenvImportReport, StagedProfileCookies)> {
    let filter: HashSet<String> = selected_uuids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut report = LpenvImportReport::default();
    let mut cookies_per_profile: Vec<(u32, Vec<CookieItem>)> = Vec::new();

    for env in &bundle.environments {
        if !filter.is_empty() && !filter.contains(&env.sync_uuid.to_ascii_lowercase()) {
            continue;
        }
        if let Some(existing_id) = lib.find_by_sync_uuid(&env.sync_uuid).map(|p| p.id) {
            let (merge_summary, cookie_items) =
                apply_env_payload_to_existing_profile(lib, existing_id, env, false, false)?;
            report.updated_profiles += 1;
            report.bookmarks_added += merge_summary.bookmarks_added;
            report.vault.added += merge_summary.vault.added;
            report.vault.updated += merge_summary.vault.updated;
            report.vault.deleted += merge_summary.vault.deleted;
            report.vault.conflicts += merge_summary.vault.conflicts;
            report.vault.ignored_stale += merge_summary.vault.ignored_stale;
            report.profile_ids.push(existing_id);
            if !cookie_items.is_empty() {
                report.cookies_staged += cookie_items.len();
                cookies_per_profile.push((existing_id, cookie_items));
            }
        } else {
            let (new_id, cookie_items, bm_added, v_stats) =
                create_profile_from_env_payload(lib, env)?;
            report.created_profiles += 1;
            report.bookmarks_added += bm_added;
            report.vault.added += v_stats.added;
            report.vault.updated += v_stats.updated;
            report.vault.deleted += v_stats.deleted;
            report.vault.conflicts += v_stats.conflicts;
            report.vault.ignored_stale += v_stats.ignored_stale;
            report.profile_ids.push(new_id);
            if !cookie_items.is_empty() {
                report.cookies_staged += cookie_items.len();
                cookies_per_profile.push((new_id, cookie_items));
            }
        }
    }

    Ok((report, cookies_per_profile))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounded_writers_reject_next_byte() {
        for limit in [
            MAX_LPENV_RAW_JSON_BYTES,
            MAX_LPENV_GZIP_BYTES,
            MAX_LPENV_CIPHERTEXT_BYTES,
        ] {
            let mut w = LimitedWriter::new(limit);
            w.write_all(&vec![0; limit - 1]).unwrap();
            w.write_all(&[1]).unwrap();
            assert!(w.write_all(&[2]).is_err());
            assert_eq!(w.1.len(), limit);
        }
    }
    use super::*;

    #[test]
    fn cookie_normalization_rules_samesite_hostonly_dedup_and_2000_cap() {
        let mut raw = vec![
            SyncedCookie {
                name: "sid".into(),
                value: "v1".into(),
                domain: ".Example.COM".into(),
                host_only: true,
                path: "".into(),
                expires: Some(2_000_000_000.0),
                http_only: true,
                secure: false,
                same_site: "None".into(), // must force secure = true!
            },
            SyncedCookie {
                name: "sid".into(),
                value: "v2_newer".into(),
                domain: "example.com".into(),
                host_only: true,
                path: "/".into(),
                expires: Some(2_000_000_100.0),
                http_only: true,
                secure: false,
                same_site: "NO_RESTRICTION".into(),
            },
            SyncedCookie {
                name: "sub".into(),
                value: "domain_cookie".into(),
                domain: ".shop.example.com".into(),
                host_only: false,
                path: "/cart".into(),
                expires: None,
                http_only: false,
                secure: false,
                same_site: "Strict".into(),
            },
        ];

        let norm = normalize_synced_cookies(raw.clone());
        assert_eq!(norm.len(), 2);
        let sid = norm.iter().find(|c| c.name == "sid").unwrap();
        assert_eq!(sid.value, "v2_newer");
        assert_eq!(sid.domain, "example.com"); // leading dot stripped!
        assert!(sid.host_only);
        assert_eq!(sid.same_site, "none");
        assert!(sid.secure, "SameSite=None MUST force secure=true");
        assert_eq!(sid.path, "/");

        // Verify 2000-cookie cap prefers non-expired cookies over expired ones (200 expired + 2050 live)
        raw.clear();
        for i in 0..2250 {
            raw.push(SyncedCookie {
                name: format!("c_{i}"),
                value: format!("val_{i}"),
                domain: "cap.example.com".into(),
                host_only: true,
                path: "/".into(),
                expires: if i < 200 {
                    Some(100.0) // expired in 1970
                } else {
                    Some((now() as f64) + 86_400.0 + i as f64)
                },
                http_only: false,
                secure: true,
                same_site: "lax".into(),
            });
        }
        let capped = normalize_synced_cookies(raw);
        assert_eq!(capped.len(), MAX_SYNC_COOKIES);
        assert!(
            capped.iter().all(|c| c.expires.unwrap_or(f64::MAX) > 100.0),
            "2000-cap must evict expired cookies before live ones"
        );
    }

    #[test]
    fn vault_merge_totp_normalization_conflict_copy_and_tombstone() {
        let mut lib = Library::empty();
        lib.save_account(
            PlatformAccount {
                id: "acc-001".into(),
                profile_id: 1,
                platform: "Amazon US".into(),
                url: "https://sellercentral.amazon.com/".into(),
                username: "ops@example.com".into(),
                password: "OldPassword#111".into(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                note: "主账号".into(),
                updated: 1_700_000_000,
                updated_ms: 1_700_000_000_000,
            },
            false,
            false,
        )
        .unwrap();
        // Force deterministic older timestamp
        lib.accounts[0].updated = 1_700_000_000;
        lib.accounts[0].updated_ms = 1_700_000_000_000;

        // Incoming newer entry with DIFFERENT password + otpauth:// TOTP secret -> MUST create conflict copy!
        let incoming = vec![
            SyncedVaultEntry {
                id: "acc-001".into(),
                title: "Amazon US".into(),
                url: "https://sellercentral.amazon.com/".into(),
                domain: "sellercentral.amazon.com".into(),
                username: "ops@example.com".into(),
                password: "NewPassword#222".into(),
                totp_secret: "otpauth://totp/Amazon:ops?secret=jbsw-y3dp-ehpk-3pxp".into(),
                note: "手机端修改".into(),
                updated_at_ms: 1_800_000_000_000,
                deleted: false,
            },
            SyncedVaultEntry {
                id: "acc-del".into(),
                title: "Deleted".into(),
                url: String::new(),
                domain: String::new(),
                username: "gone".into(),
                password: String::new(),
                totp_secret: String::new(),
                note: String::new(),
                updated_at_ms: 1_800_000_000_000,
                deleted: true,
            },
        ];

        let stats = merge_vault_entries(&mut lib, &incoming, Some(1));
        assert_eq!(stats.conflicts, 1);
        assert_eq!(
            lib.accounts.len(),
            2,
            "conflict copy must preserve old password"
        );
        let primary = lib.accounts.iter().find(|a| a.id == "acc-001").unwrap();
        assert_eq!(primary.password, "NewPassword#222");
        assert_eq!(primary.totp_secret, "JBSWY3DPEHPK3PXP");

        let conflict = lib
            .accounts
            .iter()
            .find(|a| a.platform.contains("冲突副本"))
            .expect("must create conflict copy entry");
        assert_eq!(conflict.password, "OldPassword#111");
        assert_eq!(conflict.totp_secret, "JBSWY3DPEHPK3PXP");

        // Tombstone prevents resurrecting `acc-del` with an older timestamp
        let stale_resurrect = vec![SyncedVaultEntry {
            id: "acc-del".into(),
            title: "Zombie".into(),
            username: "zombie@test.com".into(),
            password: "pw".into(),
            updated_at_ms: 1_750_000_000_000,
            deleted: false,
            ..Default::default()
        }];
        let tomb_stats = merge_vault_entries(&mut lib, &stale_resurrect, None);
        assert_eq!(tomb_stats.ignored_stale, 1);
        assert!(lib.accounts.iter().all(|a| a.id != "acc-del"));
    }

    #[test]
    fn desktop_46_item_fingerprint_zero_byte_mutation_on_phone_push() {
        let mut lib = Library::seed_defaults();
        let profile_id = lib.profiles[0].id;
        lib.profiles[0].sync_to_phone = true;
        let orig_fp_json = serde_json::to_string(&lib.profiles[0].config.fingerprint).unwrap();

        let mut payload = build_env_payload(&lib, &lib.profiles[0], &[], &[], PullModules::all());
        // Simulate phone modifying desktop field maliciously/accidentally & attaching mobile fp
        payload.fingerprints.desktop = Some(serde_json::json!({
            "os": "android",
            "userAgent": "EvilPhoneOverwrite/1.0",
            "seed": 999999
        }));
        payload.fingerprints.mobile = Some(serde_json::json!({
            "androidModel": "OPPO Find X8",
            "userAgent": "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36"
        }));
        payload.tabs.urls = vec!["https://example.com/mobile-tab".into()];

        let (summary, _) =
            apply_env_payload_to_existing_profile(&mut lib, profile_id, &payload, true, true)
                .unwrap();
        assert!(summary.desktop_fingerprint_preserved);
        let after_fp_json = serde_json::to_string(&lib.profiles[0].config.fingerprint).unwrap();
        assert_eq!(
            orig_fp_json, after_fp_json,
            "desktop 46-item fingerprint MUST be 100% byte-identical after phone push!"
        );
        assert_eq!(
            lib.profiles[0].mobile_fingerprint.as_ref().unwrap()["androidModel"],
            "OPPO Find X8"
        );
        assert!(lib.profiles[0].phone_handoff_pending);
    }

    #[test]
    fn profile_migration_and_clone_uuid_isolation() {
        let mut lib = Library::empty();
        // Legacy profile without sync_uuid
        lib.profiles.push(Profile {
            id: 1,
            config: ProfileConfig {
                name: "Legacy".into(),
                ..Default::default()
            },
            sync_uuid: String::new(),
            sync_to_phone: true,
            ..Default::default()
        });
        lib.next_id = 2;
        assert!(lib.ensure_sync_uuids());
        let orig_uuid = lib.profiles[0].sync_uuid.clone();
        assert!(uuid::Uuid::parse_str(&orig_uuid).is_ok());

        let cloned = lib.clone_profile(1).unwrap();
        assert!(uuid::Uuid::parse_str(&cloned.sync_uuid).is_ok());
        assert_ne!(
            cloned.sync_uuid, orig_uuid,
            "cloned profile must get fresh sync_uuid"
        );
        assert!(
            !cloned.sync_to_phone,
            "cloned profile must default sync_to_phone=false"
        );
    }

    #[test]
    fn lpenv_age_passphrase_and_x25519_export_preview_import_roundtrip() -> SyncResult<()> {
        let mut src_lib = Library::seed_defaults();
        let pid = src_lib.profiles[0].id;
        src_lib.profiles[0].config.name = "美区主力-01".into();
        src_lib.profiles[0].config.proxy = "socks5://ops:ProxyPass!9@203.0.113.10:1080".into();
        src_lib.profiles[0].sync_to_phone = true;
        src_lib.profiles[0].mobile_fingerprint = Some(serde_json::json!({ "device": "Pixel 9" }));
        src_lib.profiles[0]
            .set_bookmarks(vec![BookmarkItem {
                title: "后台".into(),
                url: "https://example.com/admin".into(),
            }])
            .unwrap();
        src_lib
            .save_account(
                PlatformAccount {
                    id: "acc-lpenv-1".into(),
                    profile_id: pid,
                    platform: "Shopify".into(),
                    url: "https://admin.shopify.com/".into(),
                    username: "boss@shop.test".into(),
                    password: "ShopSuperSecret!42".into(),
                    totp_secret: "JBSWY3DPEHPK3PXP".into(),
                    note: "主力店".into(),
                    updated: now(),
                    updated_ms: now_ms(),
                },
                false,
                false,
            )
            .unwrap();

        let src_cookies = vec![CookieItem {
            name: "session_id".into(),
            value: "cookie_secret_val".into(),
            domain: ".example.com".into(),
            path: "/".into(),
            expires: Some((now() as f64) + 3600.0),
            http_only: true,
            secure: false,
            same_site: "none".into(),
        }];

        let payload = build_env_payload(
            &src_lib,
            &src_lib.profiles[0],
            &src_cookies,
            &["https://example.com/dashboard".into()],
            PullModules::all(),
        );
        let bundle = LpenvBundle {
            ai_quota_pool: None,
            vault: vec![],
            workbench: None,
            schema: BUNDLE_SCHEMA_V2.into(),
            exported_at_ms: now_ms(),
            environments: vec![payload],
        };

        // 1. Passphrase scrypt roundtrip + wrong passphrase rejection
        let bytes = encrypt_lpenv_bundle(&bundle, Some("StrongPass!2026"), None, false)?;
        assert!(bytes.starts_with(b"age-encryption.org/v1\n"));
        assert!(decrypt_lpenv_bundle(&bytes, Some("WrongPass"), None).is_err());

        let decoded = decrypt_lpenv_bundle(&bytes, Some("StrongPass!2026"), None)?;
        assert_eq!(decoded.environments.len(), 1);
        assert!(decoded.environments[0].cookies[0].secure); // SameSite=none forced secure=true

        // Preview against empty target library -> action == "new"
        let mut dst_lib = Library::empty();
        let preview_new = preview_lpenv_bundle(&dst_lib, &decoded);
        assert_eq!(preview_new.new_count, 1);
        assert_eq!(preview_new.update_count, 0);
        assert_eq!(preview_new.environments[0].action, "new");

        let (imp_report, staged_cookies) = commit_lpenv_bundle(&mut dst_lib, &decoded, &[])?;
        assert_eq!(imp_report.created_profiles, 1);
        assert_eq!(imp_report.cookies_staged, 1);
        assert_eq!(imp_report.vault.added, 1);
        assert_eq!(staged_cookies.len(), 1);
        assert_eq!(dst_lib.profiles[0].config.name, "美区主力-01");
        assert_eq!(
            dst_lib.profiles[0].config.proxy,
            "socks5://ops:ProxyPass%219@203.0.113.10:1080"
        );

        // Preview again against dst_lib -> action == "update" + desktop_fingerprint_preserved == true
        let preview_upd = preview_lpenv_bundle(&dst_lib, &decoded);
        assert_eq!(preview_upd.update_count, 1);
        assert!(preview_upd.environments[0].desktop_fingerprint_preserved);

        // 2. X25519 armored roundtrip
        #[allow(deprecated)]
        let id_x = age::x25519::Identity::generate();
        let pub_x = id_x.to_public().to_string();
        use age::secrecy::ExposeSecret;
        let sec_x = id_x.to_string();
        let armored = encrypt_lpenv_bundle(&bundle, None, Some(&pub_x), true)?;
        assert!(armored.starts_with(b"-----BEGIN AGE ENCRYPTED FILE-----"));
        let decoded_x = decrypt_lpenv_bundle(&armored, None, Some(sec_x.expose_secret()))?;
        assert_eq!(
            decoded_x.environments[0].sync_uuid,
            bundle.environments[0].sync_uuid
        );

        Ok(())
    }
}
