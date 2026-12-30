use super::cookies::{normalize_synced_cookies, synced_cookie_to_item};
use super::export::proxy_string_from_standard;
use super::types::{ENV_SCHEMA_V2, EnvMergeSummary, SyncedEnvPayload, VaultMergeStats};
use super::vault::merge_vault_entries;
use crate::browser::cookies::CookieItem;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::{
    BookmarkItem, Library, Profile, ProfileConfig, label, multiline_note, new_sync_uuid, now,
};
use crate::network::address::valid;
use crate::sync::node::SyncResult;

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
    lib.next_id = pid.checked_add(1).ok_or("没有可用的窗口编号")?;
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
