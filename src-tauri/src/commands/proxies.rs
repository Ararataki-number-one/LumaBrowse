use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{
    context::AppState,
    model::{DeduplicateRoutesReport, ProfileView, RouteView, label, now},
};
use crate::network::{
    address::ParsedProxyPreview,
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
        let running = state.running_ids();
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
                if let Ok(p) = lib.get_mut(pid) {
                    p.config.proxy = route.address.clone();
                    if sync_geo {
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
                    p.modified = now();
                    assigned += 1;
                }
            }
        }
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
            route_ids
                .iter()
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
    let sem = Arc::new(tokio::sync::Semaphore::new(6));
    let mut handles = Vec::with_capacity(total);
    for (rid, addr) in targets {
        let permit = sem.clone().acquire_owned().await.map_err(err)?;
        handles.push(tokio::spawn(async move {
            let _p = permit;
            let res = probe::probe_proxy(&addr, 12).await;
            (rid, res)
        }));
    }

    let mut results = Vec::with_capacity(total);
    for (done_idx, h) in handles.into_iter().enumerate() {
        if let Ok((rid, res)) = h.await {
            {
                let mut lib = state.library.write().or_recover();
                if let Some(route) = lib.routes.iter_mut().find(|r| r.id == rid) {
                    route.last_checked_at = res.at;
                    route.last_error = res.error.clone();
                    route.record_probe_latency(res.ok, res.ms);
                    if res.ok {
                        route.last_ip = res.ip.clone();
                        route.last_latency_ms = Some(res.ms);
                        if !res.country.is_empty() {
                            route.country = res.country.clone();
                        }
                        if !res.country_code.is_empty() {
                            route.country_code = res.country_code.clone();
                        }
                        if !res.city.is_empty() {
                            route.city = res.city.clone();
                        }
                        if !res.timezone.is_empty() {
                            route.timezone = res.timezone.clone();
                        }
                        if !res.asn.is_empty() {
                            route.asn = res.asn.clone();
                        }
                        if !res.isp.is_empty() {
                            route.isp = res.isp.clone();
                        }
                    } else {
                        route.last_latency_ms = None;
                    }
                }
            }
            let _ = app.emit(
                "proxy-probe-progress",
                json!({
                    "addressKey": res.address_key,
                    "done": done_idx + 1,
                    "total": total,
                    "result": res,
                }),
            );
            results.push(res);
        }
    }
    let writer = state.inner().clone();
    let _ = tokio::task::spawn_blocking(move || writer.persist()).await;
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
        let running = state.running_ids();
        let mut updated = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            let route = lib
                .routes
                .iter()
                .find(|r| r.id == route_id)
                .cloned()
                .ok_or("找不到指定代理线路")?;
            if route.timezone.is_empty() && route.country_code.is_empty() {
                return Err("该线路尚未探测到地区或时区信息，请先执行测速".into());
            }
            let route_view = route.view();
            let langs = if route.country_code.is_empty() {
                Vec::new()
            } else {
                probe::languages_for_country(&route.country_code)
            };
            for p in &mut lib.profiles {
                if p.archived || running.contains(&p.id) {
                    continue;
                }
                let p_disp = crate::network::address::proxy_display(&p.config.proxy);
                let matched = p.config.proxy == route.address
                    || (!route_view.address_display.is_empty()
                        && p_disp == route_view.address_display)
                    || (!route_view.host_port.is_empty() && p_disp.contains(&route_view.host_port));
                if !matched {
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
                p.modified = now();
                updated += 1;
            }
        }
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
    let proxy = {
        let lib = state.library.read().or_recover();
        lib.get(profile_id).map_err(err)?.config.proxy.clone()
    };
    let probe_res = probe::probe_proxy(&proxy, 12).await;
    if !probe_res.ok {
        return Err(if probe_res.error.is_empty() {
            "代理出口探测失败".into()
        } else {
            probe_res.error
        });
    }
    let view = {
        let mut lib = state.library.write().or_recover();
        let p = lib.get_mut(profile_id).map_err(err)?;
        if !probe_res.timezone.is_empty() {
            p.config.fingerprint.timezone_mode = "custom".into();
            p.config.fingerprint.timezone = probe_res.timezone.clone();
        }
        if !probe_res.languages.is_empty() {
            p.config.fingerprint.language_mode = "custom".into();
            p.config.fingerprint.languages = probe_res.languages.clone();
        }
        if let (Some(lat), Some(lon)) = (probe_res.latitude, probe_res.longitude) {
            p.config.fingerprint.geolocation_mode = "custom".into();
            p.config.fingerprint.geo_latitude = lat;
            p.config.fingerprint.geo_longitude = lon;
        }
        p.modified = now();
        p.view()
    };
    let writer = state.inner().clone();
    tokio::task::spawn_blocking(move || writer.persist())
        .await
        .map_err(err)?
        .map_err(err)?;
    state.emit_state_changed(Some(&app), "sync_profile_geo");
    Ok(view)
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
