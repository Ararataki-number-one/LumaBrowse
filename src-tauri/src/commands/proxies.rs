use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{
    context::AppState,
    model::{DeduplicateRoutesReport, ProfileView, RouteView, label},
};
use crate::network::{
    address::{ParsedProxyPreview, same_route},
    probe::{self, ProbeResult},
    proxy_bridge::BridgeSnapshot,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteInput {
    pub id: Option<String>,
    pub name: String,
    pub address: String,
    pub note: Option<String>,
    pub group: Option<String>,
}

#[tauri::command]
pub fn list_routes(state: State<'_, Arc<AppState>>) -> Vec<RouteView> {
    state
        .library
        .read()
        .or_recover()
        .routes
        .iter()
        .map(|r| r.view())
        .collect()
}

#[tauri::command]
pub async fn save_route(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input: RouteInput,
) -> Result<RouteView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let route = state
            .library
            .write()
            .or_recover()
            .save_route(
                input.id.as_deref(),
                &input.name,
                &input.address,
                input.note.as_deref().unwrap_or(""),
                input.group.as_deref().unwrap_or(""),
            )
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_route");
        Ok(route.view())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_routes(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Vec<String>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.library.write().or_recover().delete_routes(&ids);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_routes");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn deduplicate_routes(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<DeduplicateRoutesReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let report = state.library.write().or_recover().deduplicate_routes();
        if report.removed > 0 {
            state.persist().map_err(err)?;
            state.emit_state_changed(Some(&app), "deduplicate_routes");
            state.log_activity(
                Some(&app),
                "success",
                format!("代理池一键去重完成：合并移除 {} 条重复节点", report.removed),
                format!(
                    "保留 {} 条最优线路，无损重绑 {} 个窗口",
                    report.kept, report.remapped_profiles
                ),
            );
        }
        Ok(report)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn batch_update_route_group(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Vec<String>,
    group: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let clean_group = label(&group, 30, false).map_err(err)?;
        let target_set: std::collections::HashSet<String> = ids.into_iter().collect();
        let mut updated = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            for r in &mut lib.routes {
                if target_set.contains(&r.id) {
                    r.group = clean_group.clone();
                    updated += 1;
                }
            }
        }
        if updated > 0 {
            state.persist().map_err(err)?;
            state.emit_state_changed(Some(&app), "batch_update_route_group");
        }
        Ok(updated)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn smart_parse_proxies(raw_text: String) -> Result<Vec<ParsedProxyPreview>, String> {
    tokio::task::spawn_blocking(move || crate::network::address::smart_parse_proxies(&raw_text))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn batch_import_routes(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    raw_text: String,
    group: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let count = state
            .library
            .write()
            .or_recover()
            .batch_import_routes(&raw_text, &group)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "batch_import_routes");
        state.log_activity(
            Some(&app),
            "success",
            format!("已批量导入 {count} 条代理 IP"),
            "",
        );
        Ok(count)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn assign_proxies_to_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_ids: Vec<u32>,
    route_ids: Vec<String>,
    distinct: bool,
    sync_geo: bool,
    fastest_healthy: Option<bool>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let use_fastest = fastest_healthy.unwrap_or(false);
        if profile_ids.is_empty() || (!use_fastest && route_ids.is_empty()) {
            return Err("请选择至少一个窗口与一条代理 IP".into());
        }
        let maintenance = state.cache_gate.reserve();
        let mut running = state.running_ids();
        running.extend(state.opening_profiles.lock().or_recover().iter().copied());
        let mut assigned = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            let bound_addrs: std::collections::HashSet<String> = lib
                .profiles
                .iter()
                .filter(|p| p.trashed == 0 && !p.archived && !p.config.proxy.is_empty())
                .map(|p| p.config.proxy.clone())
                .collect();
            let mut routes: Vec<_> = if route_ids.is_empty() {
                lib.routes.clone()
            } else {
                route_ids
                    .iter()
                    .filter_map(|rid| lib.routes.iter().find(|r| &r.id == rid).cloned())
                    .collect()
            };
            if routes.is_empty() {
                return Err("未找到所选代理线路".into());
            }
            if use_fastest {
                routes.retain(|r| r.last_error.is_empty());
                if routes.is_empty() {
                    return Err(
                        "所选代理线路均处于异常/超时状态，已拦截分配（不会静默分配失效代理）"
                            .into(),
                    );
                }
                // Prefer unbound healthy probed routes with lowest latency first
                routes.sort_by_key(|r| {
                    let bound_rank: u8 = u8::from(bound_addrs.contains(&r.address));
                    let probed_rank: u8 = u8::from(r.last_latency_ms.is_none());
                    let lat = r.last_latency_ms.unwrap_or(u64::MAX / 2);
                    (bound_rank, probed_rank, lat, r.created)
                });
            }
            if distinct {
                let mut seen = std::collections::HashSet::new();
                routes.retain(|route| seen.insert(route.address.clone()));
            }
            if distinct && routes.len() < profile_ids.len() {
                return Err(if use_fastest {
                    format!(
                        "独享最优选路模式下仅剩 {} 条健康可用代理，不足以分配给 {} 个窗口",
                        routes.len(),
                        profile_ids.len()
                    )
                } else {
                    "独享分配模式需要代理数量不少于窗口数量".into()
                });
            }
            for (idx, &pid) in profile_ids.iter().enumerate() {
                if running.contains(&pid) {
                    continue;
                }
                let route = &routes[idx % routes.len()];
                if let Ok(p) = lib.get_mut(pid)
                    && p.trashed == 0
                    && !p.archived
                {
                    p.config.proxy = route.address.clone();
                    if sync_geo && route.last_error.is_empty() {
                        if !route.timezone.is_empty() {
                            p.config.fingerprint.timezone_mode = "custom".into();
                            p.config.fingerprint.timezone = route.timezone.clone();
                        }
                        if !route.country_code.is_empty() {
                            p.config.fingerprint.language_mode = "custom".into();
                            p.config.fingerprint.languages =
                                probe::languages_for_country(&route.country_code);
                        }
                    }
                    p.bump_sync_revision();
                    assigned += 1;
                }
            }
        }
        drop(maintenance);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "assign_proxies");
        Ok(assigned)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn probe_proxies(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    route_ids: Vec<String>,
) -> Result<Vec<ProbeResult>, String> {
    let targets: Vec<(String, String)> = {
        let lib = state.library.read().or_recover();
        if route_ids.is_empty() {
            lib.routes
                .iter()
                .map(|r| (r.id.clone(), r.address.clone()))
                .collect()
        } else {
            let mut seen = std::collections::HashSet::new();
            route_ids
                .iter()
                .filter(|rid| seen.insert(rid.as_str()))
                .filter_map(|rid| {
                    lib.routes
                        .iter()
                        .find(|r| &r.id == rid)
                        .map(|r| (r.id.clone(), r.address.clone()))
                })
                .collect()
        }
    };
    let total = targets.len();
    // Keep at most six live futures; dropping the request drops all probes.
    // Keep input order for callers that match result indices to table rows.
    use futures_util::StreamExt;
    let mut probes = futures_util::stream::iter(targets)
        .map(|(rid, addr)| async move {
            let res = probe::probe_proxy(&addr, 12).await;
            (rid, addr, res)
        })
        .buffered(6);
    let mut results = Vec::with_capacity(total);
    while let Some((rid, addr, res)) = probes.next().await {
        if let Some(route) = state
            .library
            .write()
            .or_recover()
            .routes
            .iter_mut()
            .find(|r| r.id == rid && r.address == addr && r.last_checked_at <= res.at)
        {
            route.record_probe(&res);
        }
        let _ = app.emit(
            "proxy-probe-progress",
            json!({
                "addressKey": res.address_key,
                "done": results.len() + 1,
                "total": total,
                "result": res,
            }),
        );
        results.push(res);
    }
    let writer = state.inner().clone();
    tokio::task::spawn_blocking(move || writer.persist())
        .await
        .map_err(err)?
        .map_err(err)?;
    state.emit_state_changed(Some(&app), "probe_proxies");
    Ok(results)
}

#[tauri::command]
pub async fn probe_local_network() -> ProbeResult {
    probe::probe_proxy("", 10).await
}

#[tauri::command]
pub async fn probe_proxy_address(proxy: String) -> Result<ProbeResult, String> {
    let trimmed = proxy.trim();
    if trimmed.is_empty() {
        return Ok(probe::probe_proxy("", 10).await);
    }
    let (_, normalized) = crate::network::address::normalize_proxy_line(trimmed).map_err(err)?;
    Ok(probe::probe_proxy(&normalized, 12).await)
}

#[tauri::command]
pub async fn sync_route_geo_to_bound_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    route_id: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let maintenance = state.cache_gate.reserve();
        let mut running = state.running_ids();
        running.extend(state.opening_profiles.lock().or_recover().iter().copied());
        let mut updated = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            let route = lib
                .routes
                .iter()
                .find(|r| r.id == route_id)
                .cloned()
                .ok_or("找不到指定代理线路")?;
            if !route.last_error.is_empty()
                || (route.timezone.is_empty() && route.country_code.is_empty())
            {
                return Err("该线路尚未探测到地区或时区信息，请先执行测速".into());
            }
            let langs = if route.country_code.is_empty() {
                Vec::new()
            } else {
                probe::languages_for_country(&route.country_code)
            };
            for p in &mut lib.profiles {
                if p.archived || p.trashed != 0 || running.contains(&p.id) {
                    continue;
                }
                if !same_route(&p.config.proxy, &route.address) {
                    continue;
                }
                if !route.timezone.is_empty() {
                    p.config.fingerprint.timezone_mode = "custom".into();
                    p.config.fingerprint.timezone = route.timezone.clone();
                }
                if !langs.is_empty() {
                    p.config.fingerprint.language_mode = "custom".into();
                    p.config.fingerprint.languages = langs.clone();
                }
                p.bump_sync_revision();
                updated += 1;
            }
        }
        drop(maintenance);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "sync_route_geo");
        state.log_activity(
            Some(&app),
            "success",
            format!("已同步代理地理指纹至 {updated} 个绑定窗口"),
            "",
        );
        Ok(updated)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn hot_swap_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    proxy_or_route_id: String,
    is_route_id: bool,
) -> Result<BridgeSnapshot, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let actual_proxy = if is_route_id {
            if proxy_or_route_id.is_empty() || proxy_or_route_id.eq_ignore_ascii_case("direct") {
                String::new()
            } else {
                state
                    .library
                    .read()
                    .or_recover()
                    .routes
                    .iter()
                    .find(|r| r.id == proxy_or_route_id)
                    .map(|r| r.address.clone())
                    .ok_or("找不到指定代理线路")?
            }
        } else if proxy_or_route_id.eq_ignore_ascii_case("direct") {
            String::new()
        } else {
            proxy_or_route_id
        };
        state
            .hot_swap_proxy(Some(&app), profile_id, &actual_proxy)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn sync_profile_geo_from_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<ProfileView, String> {
    if state.running_ids().contains(&profile_id) {
        return Err("请先关闭窗口后再同步代理时区与语言".into());
    }
    let before = {
        let lib = state.library.read().or_recover();
        lib.get(profile_id).map_err(err)?.config.clone()
    };
    let probe_res = probe::probe_proxy(&before.proxy, 12).await;
    if !probe_res.ok {
        return Err(if probe_res.error.is_empty() {
            "代理出口探测失败".into()
        } else {
            probe_res.error
        });
    }
    let writer = state.inner().clone();
    let view = tokio::task::spawn_blocking(move || {
        let view = apply_geo_probe(&writer, profile_id, &before, &probe_res)?;
        writer.persist().map_err(err)?;
        Ok::<_, String>(view)
    })
    .await
    .map_err(err)??;
    state.emit_state_changed(Some(&app), "sync_profile_geo");
    Ok(view)
}

fn apply_geo_probe(
    state: &AppState,
    id: u32,
    before: &crate::core::model::ProfileConfig,
    result: &ProbeResult,
) -> Result<ProfileView, String> {
    let mut next = before.clone();
    crate::browser::env_audit::plan_geo_alignment(id, &mut next, result, "live_probe")
        .map_err(err)?;
    // This narrower command only syncs time, language and location.
    next.fingerprint
        .webrtc
        .clone_from(&before.fingerprint.webrtc);
    state.with_cache_access(|busy| {
        if busy.contains(&id) {
            return Err("探测期间窗口已启动，未更新配置".into());
        }
        let mut lib = state.library.write().or_recover();
        let p = lib.get_mut(id).map_err(err)?;
        if p.archived || p.trashed != 0 || p.config != *before {
            return Err("探测期间配置已变更，请重新探测".into());
        }
        if p.config != next {
            p.config = next;
            p.bump_sync_revision();
        }
        Ok(p.view())
    })
}

#[tauri::command]
pub fn get_bridge_snapshot(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Option<BridgeSnapshot> {
    state
        .sessions
        .lock()
        .or_recover()
        .get(&profile_id)
        .and_then(|s| s.bridge.as_ref().map(|b| b.snapshot()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_never_identifies_routes_by_mask_or_host_substring() {
        let selected = "http://first:one@fixture.invalid:80";
        for other in [
            "http://second:two@fixture.invalid:80",
            "http://first:one@fixture.invalid:8080",
            "socks5://first:one@fixture.invalid:80",
            "http://fixture.invalid:80",
        ] {
            assert!(!same_route(other, selected));
        }
        assert!(same_route(selected, selected));
        assert!(!same_route("", ""));
    }

    #[test]
    fn probe_respects_location_denial_and_rejects_changed_profiles() -> crate::core::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let probe = ProbeResult {
            ok: true,
            ip: "192.0.2.7".into(),
            timezone: "Asia/Tokyo".into(),
            country_code: "JP".into(),
            latitude: Some(35.),
            longitude: Some(139.),
            ..Default::default()
        };
        for restricted in [false, true] {
            let (id, before) = {
                let mut lib = state.library.write().or_recover();
                let p = &mut lib.profiles[0];
                p.config.restricted = restricted;
                let fp = &mut p.config.fingerprint;
                fp.geolocation_mode = if restricted { "prompt" } else { "block" }.into();
                fp.webrtc = "real".into();
                fp.timezone = "UTC".into();
                (p.id, p.config.clone())
            };
            state.opening_profiles.lock().or_recover().insert(id);
            assert!(apply_geo_probe(&state, id, &before, &probe).is_err());
            state.opening_profiles.lock().or_recover().remove(&id);
            let after = apply_geo_probe(&state, id, &before, &probe)?
                .config
                .fingerprint;
            assert_eq!(after.geolocation_mode, before.fingerprint.geolocation_mode);
            assert_eq!(after.geo_latitude, before.fingerprint.geo_latitude);
            assert_eq!(after.geo_longitude, before.fingerprint.geo_longitude);
            assert_eq!(after.webrtc, "real");
            assert_eq!(after.timezone, "Asia/Tokyo");
            assert!(apply_geo_probe(&state, id, &before, &probe).is_err());
        }
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}
