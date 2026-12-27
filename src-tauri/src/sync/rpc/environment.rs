use super::dto::EnvHandoffParams;
use super::dto::EnvListItem;
use super::dto::EnvPullParams;
use super::session_io::emit_sync_updated;
use super::session_io::harvest_profile_cookies_and_tabs;
use super::session_io::receive_cookies;
use crate::browser::cdp;
use crate::browser::cookies;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now;
use crate::core::model::now_ms;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use crate::sync::payload::PullModules;
use crate::sync::payload::SyncedEnvPayload;
use crate::sync::payload::apply_env_payload_to_existing_profile;
use crate::sync::payload::build_env_payload;
use crate::sync::payload::profile_geo_hint;
use serde_json::Value;
use serde_json::json;

pub(super) fn handle_env_list(state: &AppState, id: String) -> RpcResponse {
    let sessions = state.sessions.lock().or_recover().clone();
    let Ok(lib) = state.library.read() else {
        return RpcResponse::err(id, "internal_error", "library lock poisoned");
    };
    let mut items = Vec::new();
    for p in lib
        .profiles
        .iter()
        .filter(|p| !p.archived && p.trashed == 0 && p.sync_to_phone)
    {
        let session = sessions.get(&p.id);
        let running = session.is_some();
        let active_urls = session
            .map(|s| {
                s.tabs
                    .lock()
                    .or_recover()
                    .iter()
                    .filter(|t| {
                        cdp::is_user_visible_tab_url(&t.url)
                            && !crate::browser::dashboard::is_dashboard_url(&t.url)
                    })
                    .map(|t| t.url.clone())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                if !running && p.last_tabs.is_empty() {
                    p.startup_urls()
                } else {
                    p.last_tabs.clone()
                }
            });
        items.push(EnvListItem {
            sync_uuid: p.sync_uuid.clone(),
            profile_id: p.id,
            revision: p.sync_revision.max(1),
            running,
            name: p.config.name.clone(),
            group: p.config.group.clone(),
            color: p.color,
            favorite: p.favorite,
            geo_hint: profile_geo_hint(&lib, p),
            active_urls,
            updated_at_ms: (p.modified as i64).saturating_mul(1000),
            bookmarks_count: p.bookmarks.len(),
            has_proxy: !p.config.proxy.is_empty(),
        });
    }

    RpcResponse::ok(
        id,
        json!({
            "environments": items,
            "count": items.len(),
            "serverNowMs": now_ms(),
        }),
    )
}

pub(super) fn handle_env_pull(state: &AppState, id: String, params: Value) -> RpcResponse {
    let parsed: EnvPullParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let modules = PullModules::from_list(parsed.modules.as_deref());

    let profile_id = {
        let Ok(lib) = state.library.read() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        match lib.find_by_sync_uuid(&parsed.sync_uuid) {
            Some(p) if !p.archived && p.trashed == 0 && p.sync_to_phone => p.id,
            Some(_) => {
                return RpcResponse::err(
                    id,
                    "sync_disabled",
                    "Requested profile is not enabled for phone sync",
                );
            }
            None => return RpcResponse::err(id, "not_found", "Unknown syncUuid"),
        }
    };

    let (_, harvested_cookies, harvested_tabs) = if modules.cookies || modules.tabs {
        harvest_profile_cookies_and_tabs(state, profile_id)
    } else {
        (false, Vec::new(), Vec::new())
    };

    let payload = {
        let Ok(lib) = state.library.read() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        let Ok(profile) = lib.get(profile_id) else {
            return RpcResponse::err(id, "not_found", "Profile disappeared during pull");
        };
        build_env_payload(&lib, profile, &harvested_cookies, &harvested_tabs, modules)
    };

    match serde_json::to_value(payload) {
        Ok(val) => RpcResponse::ok(
            id,
            Value::Object(serde_json::Map::from_iter([("payload".into(), val)])),
        ),
        Err(e) => RpcResponse::err(id, "serialize_error", e.to_string()),
    }
}

pub(super) fn parse_env_push_params(mut params: Value) -> Result<(SyncedEnvPayload, bool), String> {
    if let Some(obj) = params.as_object_mut() {
        let handoff = obj.get("handoff").and_then(Value::as_bool).unwrap_or(false);
        if let Some(payload_val) = obj.remove("payload") {
            let payload: SyncedEnvPayload =
                serde_json::from_value(payload_val).map_err(|e| e.to_string())?;
            return Ok((payload, handoff));
        }
        let payload: SyncedEnvPayload =
            serde_json::from_value(params).map_err(|e| e.to_string())?;
        return Ok((payload, handoff));
    }
    Err("env.push expects JSON object parameters".into())
}

pub(super) fn handle_env_push(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: String,
    params: Value,
) -> RpcResponse {
    let (payload, handoff) = match parse_env_push_params(params) {
        Ok(v) => v,
        Err(e) => return RpcResponse::err(id, "invalid_params", e),
    };

    let (mut summary, cookie_items) = {
        let Ok(mut lib) = state.library.write() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        let profile_id = match lib.find_by_sync_uuid(&payload.sync_uuid) {
            Some(p) if !p.archived && p.trashed == 0 && p.sync_to_phone => p.id,
            Some(_) => {
                return RpcResponse::err(
                    id,
                    "sync_disabled",
                    "Target profile is not enabled for phone sync",
                );
            }
            None => return RpcResponse::err(id, "not_found", "Unknown syncUuid"),
        };
        match apply_env_payload_to_existing_profile(&mut lib, profile_id, &payload, true, handoff) {
            Ok(res) => res,
            Err(e) => return RpcResponse::err(id, "merge_failed", e.to_string()),
        }
    };

    let mut received = match receive_cookies(state, summary.profile_id, &cookie_items) {
        Ok(n) => n,
        Err(e) => return RpcResponse::err(id, "cookie_apply_failed", e),
    };
    received.skipped += payload.cookies.len().saturating_sub(cookie_items.len());
    summary.total_cookies = received.count();

    if let Err(e) = state.persist() {
        return RpcResponse::err(id, "persist_failed", e.to_string());
    }

    state.log_activity(
        None,
        "info",
        format!("已接收手机端环境同步（窗口 #{}）", summary.profile_id),
        format!(
            "Cookie {} 条 · 书签 +{} · 账号合并 +{}/~{}/冲突 {}",
            summary.total_cookies,
            summary.bookmarks_added,
            summary.vault.added,
            summary.vault.updated,
            summary.vault.conflicts
        ),
    );
    emit_sync_updated(emitter, "sync_env_push");

    match serde_json::to_value(summary) {
        Ok(mut val) => {
            val["cookieDelivery"] = json!(received);
            RpcResponse::ok(id, val)
        }
        Err(e) => RpcResponse::err(id, "serialize_error", e.to_string()),
    }
}

pub(super) fn handle_env_handoff_acquire(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: EnvHandoffParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let close_desktop = parsed.close_desktop.unwrap_or(true);
    let modules = PullModules::from_list(parsed.modules.as_deref());

    let profile_id = {
        let Ok(lib) = state.library.read() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        match lib.find_by_sync_uuid(&parsed.sync_uuid) {
            Some(p) if !p.archived && p.trashed == 0 && p.sync_to_phone => p.id,
            Some(_) => {
                return RpcResponse::err(
                    id,
                    "sync_disabled",
                    "Requested profile is not enabled for phone sync",
                );
            }
            None => return RpcResponse::err(id, "not_found", "Unknown syncUuid"),
        }
    };

    let desktop_was_running = state.running_ids().contains(&profile_id);
    // 1. Harvest live CDP cookies & open tabs BEFORE closing desktop browser!
    let (_, harvested_cookies, harvested_tabs) =
        harvest_profile_cookies_and_tabs(state, profile_id);

    // Stage harvested cookies & save tabs defensively so nothing is lost on close
    if !harvested_cookies.is_empty() {
        let _ = cookies::stage_pending(&state.data_dir, profile_id, &harvested_cookies);
    }

    let payload = {
        let Ok(mut lib) = state.library.write() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        if let Ok(p) = lib.get_mut(profile_id) {
            if !harvested_tabs.is_empty() {
                p.last_tabs = harvested_tabs.clone();
            }
            p.phone_handoff_pending = true;
            p.last_synced_from_phone_at = Some(now());
            p.modified = now();
        }
        let Ok(profile) = lib.get(profile_id) else {
            return RpcResponse::err(id, "not_found", "Profile not found");
        };
        build_env_payload(&lib, profile, &harvested_cookies, &harvested_tabs, modules)
    };

    let mut desktop_closed = false;
    if desktop_was_running && close_desktop {
        desktop_closed = state.close_profile(None, profile_id).is_ok();
    }
    let _ = state.persist();

    state.log_activity(
        None,
        "info",
        format!("手机端已接力窗口 #{profile_id}"),
        if desktop_closed {
            "已自动导出实时 Cookie 并安全关闭电脑端防撞号"
        } else if desktop_was_running {
            "镜像模式接力（电脑窗口保持运行）"
        } else {
            "已下发离线环境快照"
        },
    );
    emit_sync_updated(emitter, "sync_handoff_acquire");

    RpcResponse::ok(
        id,
        json!({
            "desktopWasRunning": desktop_was_running,
            "desktopClosed": desktop_closed,
            "payload": payload,
        }),
    )
}
