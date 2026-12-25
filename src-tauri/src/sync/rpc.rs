//! Phase 1 `/lumapocket/rpc/1` JSON-RPC 2.0 handlers for LumaPocket Sync v2.0:
//! - `env.list`
//! - `env.pull`
//! - `env.push`
//! - `env.handoff_acquire`
//! - `vault.sync`
//!
//! (`device.info` is served natively by `sync::node`.)

use std::sync::Arc;
use std::time::Duration;

use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browser::{
    cdp,
    cookies::{self, CookieItem},
};
use crate::core::model::{now, now_ms};
use crate::core::state::AppState;
use crate::sync::SyncEventEmitter;
use crate::sync::node::{RpcMethodHandler, RpcRequest, RpcResponse};
use crate::sync::payload::{
    GeoHint, PullModules, SyncedEnvPayload, SyncedVaultEntry, account_to_synced_vault,
    apply_env_payload_to_existing_profile, build_env_payload, merge_vault_entries,
    profile_geo_hint,
};

/// Summary item returned by `env.list`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvListItem {
    pub sync_uuid: String,
    pub profile_id: u32,
    pub revision: u64,
    pub running: bool,
    pub name: String,
    pub group: String,
    pub color: u8,
    pub favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_hint: Option<GeoHint>,
    pub active_urls: Vec<String>,
    pub updated_at_ms: i64,
    pub bookmarks_count: usize,
    pub has_proxy: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnvPullParams {
    sync_uuid: String,
    #[serde(default)]
    modules: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnvHandoffParams {
    sync_uuid: String,
    #[serde(default)]
    close_desktop: Option<bool>,
    #[serde(default)]
    modules: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultSyncParams {
    #[serde(default, alias = "entries")]
    items: Vec<SyncedVaultEntry>,
    #[serde(default)]
    since_ms: Option<i64>,
}

/// Unpacks an `env.pull` RPC result, compatibly accepting BOTH the canonical
/// `{ "payload": SyncedEnvPayload }` wrapper and a legacy bare `SyncedEnvPayload`.
pub fn unpack_env_pull_result(result: Value) -> Result<SyncedEnvPayload, serde_json::Error> {
    let payload_val = result.get("payload").cloned().unwrap_or(result);
    serde_json::from_value(payload_val)
}

/// Harvests live CDP cookies and active tab URLs when the profile is running,
/// falling back cleanly to DPAPI pending cookies and saved `last_tabs` when stopped.
pub fn harvest_profile_cookies_and_tabs(
    state: &AppState,
    profile_id: u32,
) -> (bool, Vec<CookieItem>, Vec<String>) {
    let cdp_port = state
        .sessions
        .lock()
        .ok()
        .and_then(|s| s.get(&profile_id).and_then(|b| b.cdp_port));

    if let Some(port) = cdp_port {
        let live_cookies = cdp::get_cookies(port).unwrap_or_else(|_| {
            cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default()
        });
        let live_tabs = cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
            .map(|targets| {
                targets
                    .into_iter()
                    .filter(|t| {
                        cdp::is_user_visible_tab_url(&t.url)
                            && !t.url.trim().is_empty()
                            && !crate::browser::dashboard::is_dashboard_url(&t.url)
                    })
                    .map(|t| t.url)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        return (true, live_cookies, live_tabs);
    }

    let pending = cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default();
    let saved_tabs = state
        .library
        .read()
        .ok()
        .and_then(|lib| lib.get(profile_id).ok().map(|p| p.last_tabs.clone()))
        .unwrap_or_default();
    (false, pending, saved_tabs)
}

/// Applies normalized cookies to a profile (live CDP injection if running, else DPAPI pending staging).
pub fn apply_cookies_to_profile(
    state: &AppState,
    profile_id: u32,
    items: &[CookieItem],
) -> Result<usize, String> {
    if items.is_empty() {
        return Ok(0);
    }
    let cdp_port = state
        .sessions
        .lock()
        .ok()
        .and_then(|s| s.get(&profile_id).and_then(|b| b.cdp_port));
    if let Some(port) = cdp_port {
        cdp::set_cookies(port, items).map_err(|e| e.to_string())
    } else {
        cookies::stage_pending(&state.data_dir, profile_id, items).map_err(|e| e.to_string())?;
        Ok(items.len())
    }
}

fn emit_sync_updated(emitter: Option<&SyncEventEmitter>, reason: &str) {
    if let Some(emit) = emitter {
        emit("state-changed", json!({ "reason": reason }));
        emit("sync-state-changed", json!({ "reason": reason }));
    }
}

/// Builds the `/lumapocket/rpc/1` Phase 1 method dispatcher wired to `AppState`.
pub fn build_phase1_rpc_handler(
    state: Arc<AppState>,
    emitter: Option<SyncEventEmitter>,
) -> RpcMethodHandler {
    Arc::new(move |remote_id: EndpointId, req: RpcRequest| {
        let state = state.clone();
        let emitter = emitter.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                dispatch_rpc_blocking(&state, emitter.as_ref(), remote_id, req)
            })
            .await
            .ok()
            .flatten()
        })
    })
}

fn dispatch_rpc_blocking(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    _remote_id: EndpointId,
    req: RpcRequest,
) -> Option<RpcResponse> {
    match req.method.as_str() {
        "env.list" => Some(handle_env_list(state, req.id)),
        "env.pull" => Some(handle_env_pull(state, req.id, req.params)),
        "env.push" => Some(handle_env_push(state, emitter, req.id, req.params)),
        "env.handoff_acquire" => Some(handle_env_handoff_acquire(
            state, emitter, req.id, req.params,
        )),
        "vault.sync" => Some(handle_vault_sync(state, emitter, req.id, req.params)),
        _ => None,
    }
}

fn handle_env_list(state: &AppState, id: String) -> RpcResponse {
    let running_ids = state.running_ids();
    let active_tab_map: std::collections::HashMap<u32, Vec<String>> = {
        let mut map = std::collections::HashMap::new();
        if let Ok(sessions) = state.sessions.lock() {
            for (&pid, sess) in sessions.iter() {
                let urls: Vec<String> = sess
                    .tabs
                    .lock()
                    .map(|tabs| {
                        tabs.iter()
                            .filter(|t| {
                                cdp::is_user_visible_tab_url(&t.url)
                                    && !t.url.is_empty()
                                    && !crate::browser::dashboard::is_dashboard_url(&t.url)
                            })
                            .map(|t| t.url.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                map.insert(pid, urls);
            }
        }
        map
    };

    let Ok(lib) = state.library.read() else {
        return RpcResponse::err(id, "internal_error", "library lock poisoned");
    };

    let mut items = Vec::new();
    for p in &lib.profiles {
        if p.archived || p.trashed > 0 || !p.sync_to_phone {
            continue;
        }
        let running = running_ids.contains(&p.id);
        let active_urls = if running {
            active_tab_map
                .get(&p.id)
                .cloned()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| p.last_tabs.clone())
        } else if !p.last_tabs.is_empty() {
            p.last_tabs.clone()
        } else {
            p.startup_urls()
        };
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

fn handle_env_pull(state: &AppState, id: String, params: Value) -> RpcResponse {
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
        Ok(val) => RpcResponse::ok(id, json!({ "payload": val })),
        Err(e) => RpcResponse::err(id, "serialize_error", e.to_string()),
    }
}

fn parse_env_push_params(params: Value) -> Result<(SyncedEnvPayload, bool), String> {
    if let Some(obj) = params.as_object() {
        let handoff = obj.get("handoff").and_then(Value::as_bool).unwrap_or(false);
        if let Some(payload_val) = obj.get("payload") {
            let payload: SyncedEnvPayload =
                serde_json::from_value(payload_val.clone()).map_err(|e| e.to_string())?;
            return Ok((payload, handoff));
        }
        let payload: SyncedEnvPayload =
            serde_json::from_value(params).map_err(|e| e.to_string())?;
        return Ok((payload, handoff));
    }
    Err("env.push expects JSON object parameters".into())
}

fn handle_env_push(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: String,
    params: Value,
) -> RpcResponse {
    let (payload, handoff) = match parse_env_push_params(params) {
        Ok(v) => v,
        Err(e) => return RpcResponse::err(id, "invalid_params", e),
    };

    let (summary, cookie_items) = {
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

    if let Err(e) = apply_cookies_to_profile(state, summary.profile_id, &cookie_items) {
        return RpcResponse::err(id, "cookie_apply_failed", e);
    }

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
        Ok(val) => RpcResponse::ok(id, val),
        Err(e) => RpcResponse::err(id, "serialize_error", e.to_string()),
    }
}

fn handle_env_handoff_acquire(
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

fn handle_vault_sync(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: VaultSyncParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let since_ms = parsed.since_ms.unwrap_or(0);

    let (stats, server_items, server_now_ms) = {
        let Ok(mut lib) = state.library.write() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        let stats = merge_vault_entries(&mut lib, &parsed.items, None);
        let server_now_ms = now_ms();

        let mut out: Vec<SyncedVaultEntry> = lib
            .accounts
            .iter()
            .filter(|a| since_ms <= 0 || a.effective_updated_ms() >= since_ms)
            .map(account_to_synced_vault)
            .collect();

        for (del_id, &del_ms) in &lib.deleted_accounts {
            if since_ms <= 0 || del_ms >= since_ms {
                out.push(SyncedVaultEntry {
                    id: del_id.clone(),
                    updated_at_ms: del_ms,
                    deleted: true,
                    ..Default::default()
                });
            }
        }
        (stats, out, server_now_ms)
    };

    if stats.added > 0 || stats.updated > 0 || stats.deleted > 0 || stats.conflicts > 0 {
        if let Err(e) = state.persist() {
            return RpcResponse::err(id, "persist_failed", e.to_string());
        }
        emit_sync_updated(emitter, "sync_vault");
    }

    RpcResponse::ok(
        id,
        json!({
            "serverNowMs": server_now_ms,
            "items": server_items,
            "stats": stats,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::payload::ENV_SCHEMA_V2;

    #[test]
    fn vault_sync_params_accepts_canonical_items_and_legacy_entries_alias() {
        let entry_json = json!({
            "id": "vault-alias-1",
            "title": "Amazon",
            "url": "https://sellercentral.amazon.com/",
            "domain": "sellercentral.amazon.com",
            "username": "ops@example.com",
            "password": "Secret!123",
            "totpSecret": "JBSWY3DPEHPK3PXP",
            "note": "alias check",
            "updatedAtMs": 1_800_000_000_000_i64,
            "deleted": false
        });

        let canonical: VaultSyncParams = serde_json::from_value(json!({
            "sinceMs": 100,
            "items": [entry_json.clone()]
        }))
        .expect("canonical items must deserialize");
        assert_eq!(canonical.since_ms, Some(100));
        assert_eq!(canonical.items.len(), 1);
        assert_eq!(canonical.items[0].id, "vault-alias-1");

        let legacy: VaultSyncParams = serde_json::from_value(json!({
            "sinceMs": 200,
            "entries": [entry_json]
        }))
        .expect("legacy entries alias must deserialize");
        assert_eq!(legacy.since_ms, Some(200));
        assert_eq!(legacy.items.len(), 1);
        assert_eq!(legacy.items[0].id, "vault-alias-1");
        assert_eq!(legacy.items[0].totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn env_pull_unpack_accepts_wrapped_and_bare_payload() {
        let bare = json!({
            "schema": ENV_SCHEMA_V2,
            "syncUuid": "11111111-2222-3333-4444-555555555555",
            "revision": 3,
            "updatedAtMs": 1_800_000_000_000_i64,
            "identity": { "name": "Wrapped-Check" },
            "fingerprints": {}
        });

        let from_wrapped = unpack_env_pull_result(json!({ "payload": bare.clone() }))
            .expect("wrapped payload must unpack");
        assert_eq!(from_wrapped.schema, ENV_SCHEMA_V2);
        assert_eq!(from_wrapped.identity.name, "Wrapped-Check");

        let from_bare = unpack_env_pull_result(bare).expect("bare payload must also unpack");
        assert_eq!(from_bare.sync_uuid, "11111111-2222-3333-4444-555555555555");
        assert_eq!(from_bare.revision, 3);
    }
}
