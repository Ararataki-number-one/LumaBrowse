use super::types::{MAX_SYNC_COOKIES, SyncedCookie};
use crate::browser::cookies::CookieItem;
use crate::core::model::now;
use std::collections::HashMap;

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
