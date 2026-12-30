use super::cookies::{cookie_item_to_synced, normalize_synced_cookies};
use super::types::{
    ENV_SCHEMA_V2, GeoHint, PullModules, SharedFingerprintPolicy, StandardProxySpec, SyncedCookie,
    SyncedEnvPayload, SyncedFingerprints, SyncedGeoCoords, SyncedIdentity, SyncedNetwork,
    SyncedProtections, SyncedTabs,
};
use super::vault::account_to_synced_vault;
use crate::browser::cookies::CookieItem;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::{Library, Profile, new_sync_uuid, now_ms};
use crate::network::address::proxy_parts;

/// Stop collecting environment DTOs as soon as their serialized payloads
/// alone exceed the shared JSON limit. The final writer still accounts for
/// the envelope, separators, vault and optional workbench contents.
pub(crate) struct EnvironmentBudget(usize);

impl Default for EnvironmentBudget {
    fn default() -> Self {
        Self(super::types::MAX_LPENV_RAW_JSON_BYTES)
    }
}

impl EnvironmentBudget {
    pub(crate) fn account(&mut self, env: &SyncedEnvPayload) -> serde_json::Result<()> {
        serde_json::to_writer(self, env)
    }
}

impl std::io::Write for EnvironmentBudget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or(std::io::ErrorKind::FileTooLarge)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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

pub(super) fn proxy_string_from_standard(spec: &StandardProxySpec) -> Option<String> {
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
