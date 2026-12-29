use crate::browser::{
    cdp,
    cookies::{self, CookieItem, ProfileCookiesView},
};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieTransferReport {
    pub source_id: u32,
    pub source_live: bool,
    pub total_source_cookies: usize,
    pub matched_count: usize,
    pub live_synced_targets: usize,
    pub queued_offline_targets: usize,
    pub target_ids: Vec<u32>,
    pub domain_filters: Vec<String>,
}

fn parse_domain_filters(raw: Option<&str>) -> Vec<String> {
    let Some(text) = raw else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for token in text.split([',', '，', ';', '；', '\n', '\r', ' ', '\t']) {
        let mut s = token.trim().to_ascii_lowercase();
        if s.is_empty() {
            continue;
        }
        if let Some(rest) = s.strip_prefix("https://") {
            s = rest.to_owned();
        } else if let Some(rest) = s.strip_prefix("http://") {
            s = rest.to_owned();
        }
        let s = s.trim_start_matches('.').trim_end_matches('/').to_owned();
        if !s.is_empty() && seen.insert(s.clone()) {
            out.push(s);
        }
    }
    out
}

fn cookie_matches_filters(cookie: &CookieItem, filters: &[String]) -> bool {
    if filters.is_empty() {
        return true;
    }
    let dom = cookie
        .domain
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let path = if cookie.path.is_empty() {
        "/"
    } else {
        cookie.path.as_str()
    };
    filters.iter().any(|f| {
        if let Some((host_part, path_part)) = f.split_once('/') {
            let host_part = host_part.trim_start_matches('.');
            let want_path = format!("/{path_part}");
            let host_ok = host_part.is_empty()
                || dom == host_part
                || dom.ends_with(&format!(".{host_part}"))
                || (!host_part.contains('.') && dom.contains(host_part));
            let path_ok = path == want_path
                || path.starts_with(&format!("{want_path}/"))
                || path.starts_with(&want_path);
            host_ok && path_ok
        } else if f.contains('.') {
            dom == *f || dom.ends_with(&format!(".{f}"))
        } else {
            dom.contains(f.as_str())
        }
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieParsePreview {
    pub format: String,
    pub count: usize,
    pub domains: Vec<(String, usize)>,
    pub sample_names: Vec<String>,
}

#[tauri::command]
pub async fn preview_import_cookies(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    raw_text: String,
    default_domain: String,
) -> Result<CookieParsePreview, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let fallback_domain = if default_domain.trim().is_empty() {
            state
                .library
                .read()
                .or_recover()
                .get(profile_id)
                .map(|p| p.config.home.clone())
                .unwrap_or_default()
        } else {
            default_domain
        };
        let (format, items) = cookies::parse(&raw_text, &fallback_domain).map_err(err)?;
        Ok(CookieParsePreview {
            format,
            count: items.len(),
            domains: cookies::domain_summary(&items),
            sample_names: items.iter().take(6).map(|c| c.name.clone()).collect(),
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn list_profile_cookies(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<ProfileCookiesView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let port = state
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|s| s.cdp_port);
        if let Some(p) = port {
            let items = cdp::get_cookies(p).map_err(err)?;
            Ok(cookies::view_from_items(profile_id, true, &items))
        } else {
            let items = cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default();
            Ok(cookies::view_from_items(profile_id, false, &items))
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_profile_cookies(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    raw_text: String,
    default_domain: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let fallback_domain = if default_domain.trim().is_empty() {
            state
                .library
                .read()
                .or_recover()
                .get(profile_id)
                .map(|p| p.config.home.clone())
                .unwrap_or_default()
        } else {
            default_domain
        };
        let (_, items) = cookies::parse(&raw_text, &fallback_domain).map_err(err)?;
        let port = state
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|s| s.cdp_port);
        let count = if let Some(p) = port {
            let _guard = cookies::lock_queues(std::iter::once(profile_id));
            cdp::set_cookies(p, &items).map_err(err)?
        } else {
            let received =
                cookies::stage_pending(&state.data_dir, profile_id, &items).map_err(err)?;
            state.log_activity(
                Some(&app),
                "info",
                "Cookie 暂存",
                format!(
                    "新增 {} · 替换 {} · 跳过 {} · 失败 {}",
                    received.accepted, received.replaced, received.skipped, received.failed
                ),
            );
            received.count()
        };
        if count > 0 {
            if let Ok(mut lib) = state.library.write()
                && let Ok(prof) = lib.get_mut(profile_id)
            {
                prof.bump_sync_revision();
            }
            let _ = state.persist();
        }
        state.log_activity(
            Some(&app),
            "success",
            format!("已为窗口 #{profile_id} 导入 {count} 条 Cookie"),
            if port.is_some() {
                "实时 CDP 注入"
            } else {
                "DPAPI 暂存，下次打开自动写入"
            },
        );
        Ok(count)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn export_profile_cookies(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    format: String,
    dest_path: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let port = state
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|s| s.cdp_port);
        let items = if let Some(p) = port {
            cdp::get_cookies(p).map_err(err)?
        } else {
            cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default()
        };
        let output = match format.as_str() {
            "netscape" => cookies::to_netscape(&items),
            _ => cookies::to_json(&items),
        };
        fs::write(&dest_path, output).map_err(err)?;
        Ok(items.len())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn clear_profile_cookies(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let port = state
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|s| s.cdp_port);
        if let Some(p) = port {
            cdp::clear_cookies(p).map_err(err)?;
        }
        cookies::clear_pending(&state.data_dir, profile_id);
        if let Ok(mut lib) = state.library.write()
            && let Ok(prof) = lib.get_mut(profile_id)
        {
            prof.bump_sync_revision();
        }
        let _ = state.persist();
        state.log_activity(
            Some(&app),
            "info",
            format!("已清空窗口 #{profile_id} Cookie"),
            "",
        );
        Ok(())
    })
    .await
    .map_err(err)?
}

/// Transfers cookies from `source_id` (live CDP or offline DPAPI staged queue) to one or more
/// `target_ids` (live CDP injection when running, DPAPI pending staging when offline), with
/// optional comma-separated domain/path filtering. Cookie plaintext values NEVER leave Rust
/// memory/loopback CDP and are NEVER written to logs or returned to the frontend.
#[tauri::command]
pub async fn copy_cookies_between_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    source_id: u32,
    target_ids: Vec<u32>,
    domain_filter: Option<String>,
) -> Result<CookieTransferReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut clean_targets = Vec::new();
        let mut seen_targets = HashSet::new();
        {
            let lib = state.library.read().or_recover();
            lib.get(source_id).map_err(err)?;
            for tid in target_ids {
                if tid == source_id || !seen_targets.insert(tid) {
                    continue;
                }
                let target = lib.get(tid).map_err(err)?;
                if target.trashed > 0 || target.archived {
                    continue;
                }
                clean_targets.push(tid);
            }
        }
        if clean_targets.is_empty() {
            return Err("请至少选择一个有效的目标窗口（不能仅包含源窗口本身）".into());
        }

        let source_port = state
            .sessions
            .lock()
            .or_recover()
            .get(&source_id)
            .and_then(|s| s.cdp_port);
        let (source_live, all_items) = if let Some(port) = source_port {
            (true, cdp::get_cookies(port).map_err(err)?)
        } else {
            let pending = cookies::read_pending(&state.data_dir, source_id).unwrap_or_default();
            if pending.is_empty() {
                return Err(
                    "源窗口当前未运行且无离线暂存 Cookie；请先打开源窗口（实时读取 CDP）或先导入 Cookie 后再跨窗同步"
                        .into(),
                );
            }
            (false, pending)
        };

        if all_items.is_empty() {
            return Err("源窗口当前没有任何可同步的 Cookie".into());
        }

        let filters = parse_domain_filters(domain_filter.as_deref());
        let matched: Vec<CookieItem> = all_items
            .iter()
            .filter(|c| cookie_matches_filters(c, &filters))
            .cloned()
            .collect();
        if matched.is_empty() {
            return Err(format!(
                "未匹配到符合域名筛选条件的 Cookie（源窗口共 {} 条）",
                all_items.len()
            ));
        }

        let mut live_synced_targets = 0usize;
        let mut queued_offline_targets = 0usize;
        for &tid in &clean_targets {
            let tport = state
                .sessions
                .lock()
                .or_recover()
                .get(&tid)
                .and_then(|s| s.cdp_port);
            if let Some(port) = tport {
                let _guard = cookies::lock_queues(std::iter::once(tid));
                cdp::set_cookies(port, &matched).map_err(err)?;
                live_synced_targets += 1;
            } else {
                let r = cookies::stage_pending(&state.data_dir, tid, &matched).map_err(err)?;
                if r.count() != matched.len() {
                    return Err(format!(
                        "窗口 #{tid} 新增 {}，替换 {}，跳过 {}，失败 {}",
                        r.accepted, r.replaced, r.skipped, r.failed
                    ));
                }
                queued_offline_targets += 1;
            }
            if let Ok(mut lib) = state.library.write()
                && let Ok(prof) = lib.get_mut(tid)
            {
                prof.bump_sync_revision();
            }
        }
        let _ = state.persist();

        let filter_note = if filters.is_empty() {
            "全域名".to_owned()
        } else {
            format!("筛选：{}", filters.join(", "))
        };
        state.log_activity(
            Some(&app),
            "success",
            format!(
                "已从窗口 #{source_id} 跨窗同步 {} 条 Cookie 至 {} 个窗口",
                matched.len(),
                clean_targets.len()
            ),
            format!(
                "{filter_note} · 实时 CDP 注入 {live_synced_targets} 个 / 离线 DPAPI 暂存 {queued_offline_targets} 个"
            ),
        );

        Ok(CookieTransferReport {
            source_id,
            source_live,
            total_source_cookies: all_items.len(),
            matched_count: matched.len(),
            live_synced_targets,
            queued_offline_targets,
            target_ids: clean_targets,
            domain_filters: filters,
        })
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_cookie(name: &str, domain: &str, path: &str, value: &str) -> CookieItem {
        CookieItem {
            name: name.into(),
            value: value.into(),
            domain: domain.into(),
            path: path.into(),
            expires: None,
            http_only: true,
            secure: false,
            same_site: "Lax".into(),
        }
    }

    #[test]
    fn cookie_domain_filter_matching_and_zero_plaintext() {
        let filters = parse_domain_filters(Some(".shop.test, https://127.0.0.1/vip , amazon"));
        assert_eq!(filters, vec!["shop.test", "127.0.0.1/vip", "amazon"]);

        let c_shop = mk_cookie("sid", ".sub.shop.test", "/", "SUPER_SECRET_SHOP_VAL");
        let c_evil = mk_cookie("sid", "evil-shop.test", "/", "EVIL_VAL");
        let c_vip = mk_cookie("vip", "127.0.0.1", "/vip/cart", "VIP_SECRET_TOKEN");
        let c_root = mk_cookie("pub", "127.0.0.1", "/public", "PUB_VAL");
        let c_amz = mk_cookie("amz", ".sellercentral.amazon.co.jp", "/", "AMZ_SECRET");

        assert!(cookie_matches_filters(&c_shop, &filters));
        assert!(!cookie_matches_filters(&c_evil, &filters));
        assert!(cookie_matches_filters(&c_vip, &filters));
        assert!(!cookie_matches_filters(&c_root, &filters));
        assert!(cookie_matches_filters(&c_amz, &filters));

        // Verify report serialization contains zero cookie value fields
        let report = CookieTransferReport {
            source_id: 1,
            source_live: true,
            total_source_cookies: 5,
            matched_count: 3,
            live_synced_targets: 1,
            queued_offline_targets: 0,
            target_ids: vec![2],
            domain_filters: filters,
        };
        let serialized = serde_json::to_string(&report).unwrap();
        assert!(!serialized.contains("SUPER_SECRET"));
        assert!(!serialized.contains("VIP_SECRET"));
        assert!(!serialized.contains("AMZ_SECRET"));
    }
}
