//! `/lumapocket/rpc/1` JSON-RPC 2.0 handlers for LumaPocket Sync v2.0 (Phase 1 + Phase 2):
//! - Phase 1: `env.list`, `env.pull`, `env.push`, `env.handoff_acquire`, `vault.sync`
//! - Phase 2: `download.submit`, `download.status`, `file.offer`, `workbench.sync`, `inbox.send`, `tabs.list`
//!
//! (`device.info` is served natively by `sync::node`.)

use crate::core::RecoverLock;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use futures_util::{StreamExt, stream::FuturesUnordered};
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browser::{
    cdp,
    cookies::{self, CookieItem},
    dashboard,
};
use crate::core::model::{now, now_ms};
use crate::core::state::AppState;
use crate::extensions::hub::safe_component;
use crate::network::address::valid;
use crate::plugins::{
    cloud_drive,
    media_engine::MediaDownloadInput,
    registry::TransferRecord,
    transfers::{self, DirectDownloadInput},
};
use crate::sync::SyncEventEmitter;
use crate::sync::blob::{pull_blob_task, sanitize_received_filename};
use crate::sync::manager::InboxItem;
use crate::sync::node::{RpcMethodHandler, RpcRequest, RpcResponse, SyncNode};
use crate::sync::payload::{
    GeoHint, PullModules, SyncedEnvPayload, SyncedVaultEntry, account_to_synced_vault,
    apply_env_payload_to_existing_profile, build_env_payload, merge_vault_entries,
    profile_geo_hint,
};
use crate::sync::workbench_sync::{WorkbenchSyncPayload, merge_workbench_sync};

const MAX_INBOX_CONTENT_BYTES: usize = 64 * 1024;
const REMOTE_TABS_TIMEOUT: Duration = Duration::from_millis(2500);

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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadSubmitParams {
    kind: String,
    raw_text: String,
    #[serde(default)]
    sync_uuid: String,
    #[serde(default)]
    quality: String,
    #[serde(default)]
    auto_pull_back: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadStatusParams {
    #[serde(default)]
    task_id: String,
    #[serde(default)]
    limit: Option<usize>,
}

/// Queue task summary returned by `download.status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatusTask {
    pub task_id: String,
    pub source: String,
    pub title: String,
    pub status: String,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_text: String,
    pub eta_text: String,
    pub file_name: String,
    pub error: String,
    pub blob_ticket_id: String,
    pub sha256: String,
    pub sync_uuid: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileOfferParams {
    ticket_id: String,
    file_name: String,
    size_bytes: u64,
    sha256: String,
    #[serde(default)]
    #[allow(dead_code)]
    mime: String,
    #[serde(default)]
    target_scope: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InboxSendParams {
    #[serde(default)]
    id: String,
    #[serde(default)]
    scope: String,
    kind: String,
    content: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    created_at_ms: i64,
}

/// Live tab entry returned by `/lumapocket/rpc/1` `tabs.list`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedTabInfo {
    pub sync_uuid: String,
    pub env_name: String,
    pub title: String,
    pub url: String,
    pub active: bool,
}

/// Aggregated remote tab returned to Desktop `Ctrl+K` Command Palette.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemotePeerTab {
    pub peer_node_id: String,
    pub peer_name: String,
    pub sync_uuid: String,
    pub env_name: String,
    pub title: String,
    pub url: String,
    pub active: bool,
}

/// Unpacks an `env.pull` RPC result, compatibly accepting BOTH the canonical
/// `{ "payload": SyncedEnvPayload }` wrapper and a legacy bare `SyncedEnvPayload`.
pub fn unpack_env_pull_result(mut result: Value) -> Result<SyncedEnvPayload, serde_json::Error> {
    let payload_val = result
        .as_object_mut()
        .and_then(|m| m.remove("payload"))
        .unwrap_or(result);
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
    receive_cookies(state, profile_id, items).map(|r| r.count())
}
fn receive_cookies(
    state: &AppState,
    profile_id: u32,
    items: &[CookieItem],
) -> Result<cookies::Received, String> {
    if items.is_empty() {
        return Ok(Default::default());
    }
    let cdp_port = state
        .sessions
        .lock()
        .ok()
        .and_then(|s| s.get(&profile_id).and_then(|b| b.cdp_port));
    if let Some(port) = cdp_port {
        let _guard = cookies::lock_queues(std::iter::once(profile_id));
        cdp::set_cookies(port, items)
            .map(|accepted| cookies::Received {
                accepted,
                ..Default::default()
            })
            .map_err(|e| e.to_string())
    } else {
        cookies::stage_pending(&state.data_dir, profile_id, items).map_err(|e| e.to_string())
    }
}

fn emit_sync_updated(emitter: Option<&SyncEventEmitter>, reason: &str) {
    if let Some(emit) = emitter {
        emit("state-changed", json!({ "reason": reason }));
        emit("sync-state-changed", json!({ "reason": reason }));
    }
}

/// Builds the complete `/lumapocket/rpc/1` Phase 1 + Phase 2 method dispatcher wired to `AppState`.
pub fn build_rpc_handler(
    state: Arc<AppState>,
    emitter: Option<SyncEventEmitter>,
) -> RpcMethodHandler {
    Arc::new(move |remote_id: EndpointId, req: RpcRequest| {
        let state = state.clone();
        let emitter = emitter.clone();
        Box::pin(async move {
            match req.method.as_str() {
                "pc.control" if req.params["action"] == "health_check" => {
                    Some(health(&state, req.id, req.params).await)
                }
                "pc.control" if req.params["action"] == "open_url" => {
                    let result = open_url(&state, req.id, req.params).await;
                    if let Some(emit) = emitter {
                        emit(
                            "sync-pc-control-event",
                            json!({"action":"open_url","ok":result.ok,"message":if result.ok{"已打开链接"}else{"打开失败"},"atMs":now_ms()}),
                        );
                    }
                    Some(result)
                }
                "ai.quota_status" | "ai.switch_account" => {
                    let mut input = req.params;
                    if req.method == "ai.quota_status" {
                        input = json!({"action":"status","refresh":input["refresh"]==true})
                    } else if !matches!(
                        input["action"].as_str(),
                        Some(
                            "activate"
                                | "next_ready"
                                | "mark_cooldown"
                                | "clear_cooldown"
                                | "set_strategy"
                                | "refresh_all"
                        )
                    ) {
                        return Some(RpcResponse::err(req.id, "invalid_action", "不支持的操作"));
                    }
                    Some(match super::ai_quota::command(state, input, false).await {
                        Ok(v) => RpcResponse::ok(req.id, v),
                        Err(e) => RpcResponse::err(req.id, "ai_unavailable", e),
                    })
                }
                "download.submit" => Some(handle_download_submit(
                    &state,
                    emitter.as_ref(),
                    remote_id,
                    req.id,
                    req.params,
                )),
                "tabs.list" => Some(handle_tabs_list(&state, req.id).await),
                "file.offer" => Some(
                    handle_file_offer(&state, emitter.as_ref(), remote_id, req.id, req.params)
                        .await,
                ),
                _ => tokio::task::spawn_blocking(move || {
                    dispatch_rpc_blocking(&state, emitter.as_ref(), remote_id, req)
                })
                .await
                .ok()
                .flatten(),
            }
        })
    })
}

/// Backwards-compatible alias for [`build_rpc_handler`].
pub fn build_phase1_rpc_handler(
    state: Arc<AppState>,
    emitter: Option<SyncEventEmitter>,
) -> RpcMethodHandler {
    build_rpc_handler(state, emitter)
}

fn dispatch_rpc_blocking(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    req: RpcRequest,
) -> Option<RpcResponse> {
    match req.method.as_str() {
        "pc.control" => Some(pc_control(state, emitter, req.id, req.params)),
        "companion.apollo_info" => Some(RpcResponse::ok(req.id, state.sync.companions.apollo())),
        "env.list" => Some(handle_env_list(state, req.id)),
        "env.pull" => Some(handle_env_pull(state, req.id, req.params)),
        "env.push" => Some(handle_env_push(state, emitter, req.id, req.params)),
        "env.handoff_acquire" => Some(handle_env_handoff_acquire(
            state, emitter, req.id, req.params,
        )),
        "vault.sync" => Some(handle_vault_sync(state, emitter, req.id, req.params)),
        "download.status" => Some(handle_download_status(state, remote_id, req.id, req.params)),
        "workbench.sync" => Some(handle_workbench_sync(state, emitter, req.id, req.params)),
        "inbox.send" => Some(handle_inbox_send(
            state, emitter, remote_id, req.id, req.params,
        )),

        _ => None,
    }
}

pub(crate) fn public_label(s: &str) -> &str {
    if s.contains(['\\', '/', '@', '?', '=']) || s.chars().any(char::is_control) {
        "•••"
    } else {
        s
    }
}
fn public_origin(s: &str) -> Option<String> {
    let u = url::Url::parse(s).ok()?;
    (matches!(u.scheme(), "http" | "https") && !u.path().to_lowercase().contains("dashboard.html"))
        .then(|| u.origin().ascii_serialization())
}
pub(crate) async fn public_url(raw: &str) -> Option<String> {
    let u = crate::network::address::web_url(raw).ok()?;
    let host = u.host_str()?.trim_matches(['[', ']']);
    if !host.contains(['.', ':']) {
        return None;
    }
    if let Ok(std::net::IpAddr::V4(ip)) = host.parse()
        && (ip.is_documentation() || matches!(ip.octets(), [198, 18..=19, _, _]))
    {
        return None;
    }
    super::proxy_tunnel::validate_tunnel_target(host, u.port_or_known_default()?, false, false)
        .await
        .ok()?;
    Some(raw.to_owned())
}
pub(crate) async fn launch_url(state: &Arc<AppState>, pid: u32, raw: &str) -> bool {
    let Some(url) = public_url(raw).await else {
        return false;
    };
    let owner = state.clone();
    tokio::task::spawn_blocking(move || {
        let session = owner.sessions.lock().or_recover().get(&pid).cloned();
        match session {
            Some(win) => win
                .cdp_port
                .is_some_and(|port| cdp::create_tab(port, &url).is_ok()),
            None => owner
                .open_profile_with_urls(None, pid, Some(vec![url]))
                .is_ok(),
        }
    })
    .await
    .unwrap_or(false)
}
async fn open_url(state: &Arc<AppState>, id: String, p: Value) -> RpcResponse {
    let Some(key) = p["syncUuid"].as_str().filter(|s| !s.trim().is_empty()) else {
        return RpcResponse::err(id, "invalid_params", "需要同步环境");
    };
    let Ok((pid, _, uuid)) = resolve_synced_profile_for_rpc(state, key) else {
        return RpcResponse::err(id, "profile_not_found", "未授权的同步环境");
    };
    let raw = p["url"].as_str().unwrap_or_default();
    if !launch_url(state, pid, raw).await {
        return RpcResponse::err(id, "open_failed", "请检查公开网址与浏览器状态");
    }
    RpcResponse::ok(
        id,
        json!({"ok":true,"action":"open_url","profileId":pid,"syncUuid":uuid,"url":raw,"message":"已在电脑打开链接"}),
    )
}
fn pc_control(
    state: &Arc<AppState>,
    emit: Option<&SyncEventEmitter>,
    id: String,
    p: Value,
) -> RpcResponse {
    use crate::network::address::{mask_proxy, proxy_parts};
    let action = p["action"].as_str().unwrap_or_default();
    let mut result = json!({"ok":true,"action":action});
    let message = match action {
        "batch_group" => return batch_group(state, emit, id, &p),
        "status" => {
            let sessions = state.sessions.lock().or_recover().clone();
            let lib = state.library.read().or_recover();
            let profiles: Vec<_> = lib.profiles.iter()
            .filter(|x| !x.archived && x.trashed == 0)
            .map(|x| {
                let session = sessions.get(&x.id);
                let urls: Vec<_> = if let Some(s) = session {
                    s.tabs.lock().or_recover().iter().filter_map(|t|public_origin(&t.url)).collect()
                } else {
                    x.last_tabs.iter().filter_map(|s|public_origin(s)).collect()
                };
                json!({
                    "profileId": x.id, "syncUuid": x.sync_uuid,
                    "name": public_label(&x.config.name), "group": public_label(&x.config.group),
                    "running": session.is_some(), "syncToPhone": x.sync_to_phone,
                    "proxySummary": mask_proxy(&x.config.proxy), "tabCount": urls.len(),
                    "activeUrl": urls.first().map(String::as_str).unwrap_or("")
                })
            }).collect();
            let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "LumaBrowse".into());
            result = json!({"ok":true,"action":action,"hostName":public_label(&host),"runningCount":sessions.len(),"totalProfiles":profiles.len(),"profiles":profiles});
            "查看窗口状态"
        }
        "close_all" => {
            result["closedCount"] = json!(state.close_all_profiles(None));
            "关闭全部窗口"
        }
        "arrange_windows" => {
            let (layout, mode, label) = match p["layout"].as_str() {
                Some("cascade") => ("cascade", "cascade", "层叠排布窗口"),
                Some("tile") => ("tile", "split", "平铺窗口"),
                Some("vertical") => ("vertical", "vertical", "纵向排布窗口"),
                _ => ("grid", "grid", "网格排布窗口"),
            };
            let pids: Vec<_> = state
                .sessions
                .lock()
                .or_recover()
                .values()
                .map(|s| s.pid)
                .collect();
            result["arrangedCount"] = json!(crate::browser::win32_layout::arrange_process_windows(
                &pids, mode
            ));
            result["layout"] = json!(layout);
            label
        }
        "open_profile" | "close_profile" | "hot_swap_proxy" => {
            if !p["syncUuid"].is_null() && !p["syncUuid"].is_string() {
                return RpcResponse::err(id, "invalid_params", "无效的窗口标识");
            }
            let uuid = p["syncUuid"].as_str().unwrap_or("").trim();
            let found = {
                let lib = state.library.read().or_recover();
                lib.profiles
                    .iter()
                    .find(|x| {
                        !x.archived
                            && x.trashed == 0
                            && if uuid.is_empty() {
                                x.id > 0 && Some(x.id as u64) == p["profileId"].as_u64()
                            } else {
                                x.sync_uuid.eq_ignore_ascii_case(uuid)
                            }
                    })
                    .map(|x| (x.id, x.sync_uuid.clone()))
            };
            let Some((pid, key)) = found else {
                return RpcResponse::err(id, "profile_not_found", "未找到窗口");
            };
            result["profileId"] = json!(pid);
            result["syncUuid"] = json!(key);
            if action == "hot_swap_proxy" {
                let Some(proxy) = p["proxy"].as_str().filter(|s| proxy_parts(s).is_ok()) else {
                    return RpcResponse::err(id, "invalid_proxy", "代理格式无效");
                };
                if state.hot_swap_proxy(None, pid, proxy).is_err() {
                    return RpcResponse::err(id, "swap_failed", "请先启动已启用代理桥的窗口");
                }
                result["proxySummary"] = json!(mask_proxy(proxy));
                "切换窗口代理"
            } else {
                let open = action == "open_profile";
                if state.running_ids().contains(&pid) != open
                    && (if open {
                        state.open_profile(None, pid).map(|_| ())
                    } else {
                        state.close_profile(None, pid)
                    })
                    .is_err()
                {
                    return RpcResponse::err(id, "control_failed", "窗口操作失败");
                }
                result["running"] = json!(open);
                if open { "打开窗口" } else { "关闭窗口" }
            }
        }
        _ => return RpcResponse::err(id, "invalid_action", "不支持的操作"),
    };
    if action != "status" {
        result["message"] = json!(message);
        if let Some(f) = emit {
            f("state-changed", json!({"reason":"pc.control"}));
        }
    }
    let event = json!({"message":format!("手机遥控 · {message}"),"action":action,"atMs":now_ms()});
    let mut history = state.sync.companions.recent.lock().or_recover();
    history.push_front(event.clone());
    history.truncate(12);
    drop(history);
    if let Some(f) = emit {
        f("sync-pc-control-event", event);
    }
    RpcResponse::ok(id, result)
}

fn handle_env_list(state: &AppState, id: String) -> RpcResponse {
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
        Ok(val) => RpcResponse::ok(
            id,
            Value::Object(serde_json::Map::from_iter([("payload".into(), val)])),
        ),
        Err(e) => RpcResponse::err(id, "serialize_error", e.to_string()),
    }
}

fn parse_env_push_params(mut params: Value) -> Result<(SyncedEnvPayload, bool), String> {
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

fn resolve_synced_profile_for_rpc(
    state: &AppState,
    sync_uuid_raw: &str,
) -> Result<(u32, String, String), (&'static str, String)> {
    let trimmed = sync_uuid_raw.trim();
    if trimmed.is_empty() {
        return Ok((0, "本机网络（系统代理）".to_owned(), String::new()));
    }
    let lib = state
        .library
        .read()
        .map_err(|_| ("internal_error", "library lock poisoned".to_owned()))?;
    match lib.find_by_sync_uuid(trimmed) {
        Some(p) if !p.archived && p.trashed == 0 && p.sync_to_phone => {
            Ok((p.id, p.config.name.clone(), p.sync_uuid.clone()))
        }
        Some(_) => Err((
            "sync_disabled",
            "Target profile is not enabled for phone sync".to_owned(),
        )),
        None => Err(("not_found", "Unknown syncUuid".to_owned())),
    }
}

fn handle_download_submit(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: DownloadSubmitParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let raw_text = parsed.raw_text.trim();
    if raw_text.is_empty() {
        return RpcResponse::err(id, "invalid_params", "rawText must not be empty");
    }

    let (profile_id, _profile_name, resolved_sync_uuid) =
        match resolve_synced_profile_for_rpc(state, &parsed.sync_uuid) {
            Ok(v) => v,
            Err((code, msg)) => return RpcResponse::err(id, code, msg),
        };

    let kind = parsed.kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "video" => {
            let video_url = if valid(raw_text) {
                raw_text.to_owned()
            } else {
                let links = cloud_drive::parse_cloud_share_text(raw_text);
                match links
                    .into_iter()
                    .find(|l| valid(&l.clean_url))
                    .map(|l| l.clean_url)
                {
                    Some(u) => u,
                    None => {
                        return RpcResponse::err(
                            id,
                            "invalid_params",
                            "未识别到合法的视频页面链接（需要 http:// 或 https://）",
                        );
                    }
                }
            };
            let format_id = if parsed.quality.trim().is_empty() {
                "best".to_owned()
            } else {
                parsed.quality.trim().to_owned()
            };
            let input = MediaDownloadInput {
                url: video_url,
                title: None,
                profile_id,
                sync_uuid: Some(resolved_sync_uuid),
                format_id,
                quality_label: None,
                subtitles: None,
                save_dir: None,
            };
            match transfers::enqueue_media_for_peer(
                emitter.cloned(),
                state.clone(),
                input,
                Some((remote_id, parsed.auto_pull_back)),
            ) {
                Ok(rec) => RpcResponse::ok(
                    id,
                    json!({
                        "taskId": rec.id,
                        "status": rec.status,
                        "title": rec.title,
                    }),
                ),
                Err(e) => RpcResponse::err(id, "enqueue_failed", e.to_string()),
            }
        }
        "cloud" => {
            let links = cloud_drive::parse_cloud_share_text(raw_text);
            let direct_url = links
                .iter()
                .find(|l| l.supports_direct_download && valid(&l.clean_url))
                .map(|l| l.clean_url.clone())
                .or_else(|| {
                    if links.is_empty() && valid(raw_text) {
                        Some(raw_text.to_owned())
                    } else {
                        None
                    }
                });

            let Some(url) = direct_url else {
                if links.iter().any(|l| l.link_kind == "cloud_share") {
                    return RpcResponse::err(
                        id,
                        "direct_url_required",
                        "检测到网盘分享页面链接（非直链），远程代下仅支持 HTTP/HTTPS 直链或视频链接",
                    );
                }
                return RpcResponse::err(
                    id,
                    "invalid_params",
                    "未识别到可直链下载的 HTTP/HTTPS 地址，请提供直链或视频链接",
                );
            };

            let input = DirectDownloadInput {
                url,
                title: None,
                file_name: None,
                profile_id,
                sync_uuid: Some(resolved_sync_uuid),
                referer: None,
                user_agent: None,
                save_dir: None,
            };
            match transfers::enqueue_direct_for_peer(
                emitter.cloned(),
                state.clone(),
                input,
                Some((remote_id, parsed.auto_pull_back)),
            ) {
                Ok(rec) => RpcResponse::ok(
                    id,
                    json!({
                        "taskId": rec.id,
                        "status": rec.status,
                        "title": rec.title,
                    }),
                ),
                Err(e) => RpcResponse::err(id, "enqueue_failed", e.to_string()),
            }
        }
        _ => RpcResponse::err(
            id,
            "invalid_params",
            format!("Unsupported download kind: {}", parsed.kind),
        ),
    }
}

fn handle_download_status(
    state: &AppState,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: DownloadStatusParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let task_filter = parsed.task_id.trim().to_owned();
    let limit = parsed.limit.unwrap_or(20).clamp(1, 100);

    let records: Vec<TransferRecord> = {
        let Ok(wb) = state.workbench.read() else {
            return RpcResponse::err(id, "internal_error", "workbench lock poisoned");
        };
        if !task_filter.is_empty() {
            wb.transfer_history
                .iter()
                .filter(|r| r.id == task_filter)
                .cloned()
                .collect()
        } else {
            wb.transfer_history.iter().take(limit).cloned().collect()
        }
    };

    let missing: std::collections::HashSet<_> = records
        .iter()
        .filter(|r| r.sync_uuid.trim().is_empty() && r.profile_id > 0)
        .map(|r| r.profile_id)
        .collect();
    let profile_uuid_map: std::collections::HashMap<u32, String> = state
        .library
        .read()
        .map(|lib| {
            lib.profiles
                .iter()
                .filter(|p| missing.contains(&p.id))
                .map(|p| (p.id, p.sync_uuid.clone()))
                .collect()
        })
        .unwrap_or_default();

    let remote_id_str = remote_id.to_string();
    let ticket_store = state.sync.blob_tickets();
    let mut tasks = Vec::with_capacity(records.len());

    for rec in records {
        if !rec.submitted_by.is_empty() && rec.submitted_by != remote_id_str {
            continue;
        }
        let file_name = if !rec.file_name.trim().is_empty() {
            rec.file_name.clone()
        } else if !rec.output_path.trim().is_empty() {
            Path::new(&rec.output_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_owned()
        } else {
            String::new()
        };

        let sync_uuid = if !rec.sync_uuid.trim().is_empty() {
            rec.sync_uuid.clone()
        } else if rec.profile_id > 0 {
            profile_uuid_map
                .get(&rec.profile_id)
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };

        let (blob_ticket_id, sha256) = if rec.status == "completed"
            && !rec.output_path.trim().is_empty()
            && Path::new(&rec.output_path).is_file()
        {
            match ticket_store.mint_ticket(&remote_id_str, Path::new(&rec.output_path)) {
                Ok(ticket) => (ticket.ticket_id, ticket.sha256),
                Err(_) => (String::new(), String::new()),
            }
        } else {
            (String::new(), String::new())
        };

        let source = if rec.source == "video" {
            "video".to_owned()
        } else {
            "cloud".to_owned()
        };

        tasks.push(DownloadStatusTask {
            task_id: rec.id,
            source,
            title: rec.title,
            status: rec.status,
            percent: rec.percent,
            downloaded_bytes: rec.downloaded_bytes,
            total_bytes: rec.total_bytes.unwrap_or(0),
            speed_text: rec.speed_text,
            eta_text: rec.eta_text,
            file_name,
            error: rec.error,
            blob_ticket_id,
            sha256,
            sync_uuid,
        });
    }

    RpcResponse::ok(id, json!({ "tasks": tasks }))
}

async fn handle_file_offer(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: FileOfferParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let ticket_id = parsed.ticket_id.trim().to_owned();
    if ticket_id.is_empty() {
        return RpcResponse::err(id, "invalid_params", "ticketId must not be empty");
    }
    let expected_sha256 = parsed.sha256.trim().to_ascii_lowercase();
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return RpcResponse::err(
            id,
            "invalid_params",
            "sha256 must be a valid 64-character hex digest",
        );
    }

    let saved_name = sanitize_received_filename(&parsed.file_name);
    let raw_scope = parsed.target_scope.trim();
    let (dest_dir, profile_id, profile_name, sync_uuid, scope_label) =
        if raw_scope.is_empty() || raw_scope.eq_ignore_ascii_case("workbench") {
            let dir = match state.workbench.read() {
                Ok(wb) => wb.effective_download_dir(&state.data_dir),
                Err(_) => return RpcResponse::err(id, "internal_error", "workbench lock poisoned"),
            };
            (
                dir,
                0u32,
                "手机隔空快传 · 工作台".to_owned(),
                String::new(),
                "workbench".to_owned(),
            )
        } else {
            let (pid, pname, suuid) = match resolve_synced_profile_for_rpc(state, raw_scope) {
                Ok(v) => v,
                Err((code, msg)) => return RpcResponse::err(id, code, msg),
            };
            if !safe_component(&suuid) {
                return RpcResponse::err(id, "invalid_params", "Invalid targetScope syncUuid");
            }
            let dir = state.data_dir.join("transfers").join(&suuid);
            (
                dir,
                pid,
                format!("手机隔空快传 · {pname}"),
                suuid.clone(),
                suuid,
            )
        };

    if let Err(e) = tokio::fs::create_dir_all(&dest_dir).await {
        return RpcResponse::err(id, "io_error", format!("Failed to prepare dest dir: {e}"));
    }

    let Some(node) = state.sync.current_node() else {
        return RpcResponse::err(id, "node_not_ready", "Desktop sync node is not running");
    };

    let task_id = transfers::next_transfer_id("tr-airdrop");
    let rec = TransferRecord {
        submitted_by: remote_id.to_string(),
        auto_pull_back: false,
        id: task_id.clone(),
        source: "cloud".into(),
        title: saved_name.clone(),
        url: format!("iroh-blob://{remote_id}/{ticket_id}"),
        profile_id,
        profile_name,
        sync_uuid: sync_uuid.clone(),
        quality: "隔空快传".into(),
        format_id: String::new(),
        subtitles: false,
        file_name: saved_name.clone(),
        referer: String::new(),
        save_dir: dest_dir.display().to_string(),
        output_path: String::new(),
        status: "running".into(),
        percent: 0.0,
        downloaded_bytes: 0,
        total_bytes: Some(parsed.size_bytes),
        speed_bytes_per_sec: 0,
        speed_text: String::new(),
        eta_text: String::new(),
        error: String::new(),
        created_at: now(),
        updated_at: now(),
    };
    let (_, cancel) = transfers::register_external_transfer(state, emitter, rec);

    let state_bg = state.clone();
    let emitter_bg = emitter.cloned();
    let saved_name_bg = saved_name.clone();
    let task_id_bg = task_id.clone();

    tokio::spawn(async move {
        let peer_addr = node.resolve_peer_addr(remote_id).await;
        let state_prog = state_bg.clone();
        let emitter_prog = emitter_bg.clone();
        let task_id_prog = task_id_bg.clone();

        let res = pull_blob_task(
            node.endpoint(),
            peer_addr,
            &ticket_id,
            &dest_dir,
            &saved_name_bg,
            Some(&expected_sha256),
            Some(cancel.clone()),
            &task_id_bg,
            |prog| {
                let speed_text = transfers::format_speed(prog.speed_bytes_per_sec);
                let eta_text =
                    if prog.total_bytes > prog.downloaded_bytes && prog.speed_bytes_per_sec > 0 {
                        transfers::format_eta(
                            (prog.total_bytes - prog.downloaded_bytes) / prog.speed_bytes_per_sec,
                        )
                    } else {
                        String::new()
                    };
                transfers::update_external_transfer(
                    &state_prog,
                    emitter_prog.as_ref(),
                    &task_id_prog,
                    false,
                    |r| {
                        r.downloaded_bytes = prog.downloaded_bytes;
                        r.total_bytes = Some(prog.total_bytes);
                        r.percent = prog.percent;
                        r.speed_bytes_per_sec = prog.speed_bytes_per_sec;
                        r.speed_text = speed_text;
                        r.eta_text = eta_text;
                    },
                );
            },
        )
        .await;

        transfers::finish_external_transfer(&state_bg, &task_id_bg);

        match res {
            Ok(pull_res) => {
                let saved_path_str = pull_res.saved_path.display().to_string();
                transfers::update_external_transfer(
                    &state_bg,
                    emitter_bg.as_ref(),
                    &task_id_bg,
                    true,
                    |r| {
                        r.status = "completed".into();
                        r.percent = 100.0;
                        r.downloaded_bytes = pull_res.size_bytes;
                        r.total_bytes = Some(pull_res.size_bytes);
                        r.file_name = pull_res.file_name.clone();
                        r.output_path = saved_path_str.clone();
                        r.speed_bytes_per_sec = 0;
                        r.speed_text.clear();
                        r.eta_text.clear();
                        r.error.clear();
                    },
                );
                if let Some(ref emit) = emitter_bg {
                    emit(
                        "sync-file-received",
                        json!({
                            "taskId": task_id_bg,
                            "fileName": pull_res.file_name,
                            "savedPath": saved_path_str,
                            "sizeBytes": pull_res.size_bytes,
                            "sha256": pull_res.sha256,
                            "mime": pull_res.mime,
                            "targetScope": scope_label,
                            "syncUuid": sync_uuid,
                            "fromNodeId": remote_id.to_string(),
                            "resumed": pull_res.resumed_from_offset > 0,
                        }),
                    );
                }
                state_bg.log_activity_with_emitter(
                    emitter_bg.as_ref(),
                    "success",
                    format!("已接收手机隔空快传：{}", pull_res.file_name),
                    saved_path_str,
                );
            }
            Err(e) if e.to_string() == "CANCELLED" || cancel.load(Ordering::Acquire) => {
                transfers::update_external_transfer(
                    &state_bg,
                    emitter_bg.as_ref(),
                    &task_id_bg,
                    true,
                    |r| {
                        r.status = "cancelled".into();
                        r.speed_bytes_per_sec = 0;
                        r.speed_text.clear();
                        r.eta_text.clear();
                        r.error = "已取消接收".into();
                    },
                );
            }
            Err(e) => {
                let msg = e.to_string();
                transfers::update_external_transfer(
                    &state_bg,
                    emitter_bg.as_ref(),
                    &task_id_bg,
                    true,
                    |r| {
                        r.status = "failed".into();
                        r.speed_bytes_per_sec = 0;
                        r.speed_text.clear();
                        r.eta_text.clear();
                        r.error = msg.clone();
                    },
                );
                state_bg.log_activity_with_emitter(
                    emitter_bg.as_ref(),
                    "warn",
                    format!("手机隔空快传失败：{saved_name_bg}"),
                    msg,
                );
            }
        }
    });

    RpcResponse::ok(
        id,
        json!({
            "accepted": true,
            "autoPullStarted": true,
            "savedName": saved_name,
        }),
    )
}

fn handle_workbench_sync(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: String,
    params: Value,
) -> RpcResponse {
    let payload: WorkbenchSyncPayload = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let resp = match merge_workbench_sync(state, payload) {
        Ok(r) => r,
        Err(e) => return RpcResponse::err(id, "workbench_sync_failed", e.to_string()),
    };

    if let Some(emit) = emitter {
        emit(
            "sync-workbench-updated",
            json!({
                "serverNowMs": resp.server_now_ms,
                "stats": resp.stats,
            }),
        );
        emit("state-changed", json!({ "reason": "sync_workbench" }));
    }

    match serde_json::to_value(resp) {
        Ok(val) => RpcResponse::ok(id, val),
        Err(e) => RpcResponse::err(id, "serialize_error", e.to_string()),
    }
}

fn handle_inbox_send(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: InboxSendParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    if parsed.content.is_empty() {
        return RpcResponse::err(id, "invalid_params", "Inbox content must not be empty");
    }
    if parsed.content.len() > MAX_INBOX_CONTENT_BYTES {
        return RpcResponse::err(
            id,
            "payload_too_large",
            format!("Inbox content exceeds {MAX_INBOX_CONTENT_BYTES} bytes limit"),
        );
    }

    let kind = parsed.kind.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "url" | "text" | "totp") {
        return RpcResponse::err(
            id,
            "invalid_params",
            format!("Unsupported inbox kind: {}", parsed.kind),
        );
    }

    let scope = {
        let s = parsed.scope.trim();
        if s.is_empty() {
            "clipboard".to_owned()
        } else {
            s.to_owned()
        }
    };

    let (profile_id, profile_name) = if scope != "clipboard" {
        state
            .library
            .read()
            .ok()
            .and_then(|lib| {
                lib.find_by_sync_uuid(&scope)
                    .filter(|p| !p.archived && p.trashed == 0)
                    .map(|p| (Some(p.id), p.config.name.clone()))
            })
            .unwrap_or((None, String::new()))
    } else {
        (None, String::new())
    };

    let item_id = if parsed.id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        parsed.id.trim().chars().take(128).collect()
    };
    let created_at_ms = if parsed.created_at_ms > 0 {
        parsed.created_at_ms
    } else {
        now_ms()
    };
    let title = if parsed.title.trim().is_empty() {
        match kind.as_str() {
            "url" => "手机发来的链接".to_owned(),
            "totp" => "手机发来的验证码".to_owned(),
            _ => "手机发来的文本".to_owned(),
        }
    } else {
        parsed.title.trim().chars().take(120).collect()
    };

    // SECURITY / ANTI-COLLISION INVARIANT:
    // NEVER write to the Windows system clipboard here (especially when scope != "clipboard"!).
    // Deliver strictly to the bounded memory-only inbox ring (`<= 50`, zero disk persistence)
    // and emit `sync-inbox-received` so Desktop UI presents an explicit 1-click Toast action.
    let item = InboxItem {
        id: item_id,
        scope: scope.clone(),
        kind: kind.clone(),
        content: parsed.content,
        title: title.clone(),
        created_at_ms,
        from_node_id: remote_id.to_string(),
        profile_id,
        profile_name: profile_name.clone(),
        clipboard_written: false,
    };

    state.sync.push_inbox_item(item.clone());
    state.sync.events.publish(
        Some(remote_id),
        "inbox",
        "inbox_received",
        json!({"id":item.id}),
    );
    if let Some(emit) = emitter
        && let Ok(val) = serde_json::to_value(&item)
    {
        emit("sync-inbox-received", val);
    }

    // Never log raw `content` (protects TOTP/secret payloads from leaking into activity logs)
    let detail = if scope == "clipboard" {
        format!("类型：{kind} · 剪贴板收件箱")
    } else if !profile_name.is_empty() {
        format!("类型：{kind} · 定向至环境「{profile_name}」（未写入系统剪贴板）")
    } else {
        format!("类型：{kind} · 定向至环境 {scope}（未写入系统剪贴板）")
    };
    state.log_activity_with_emitter(emitter, "info", format!("收到手机投送：{title}"), detail);

    RpcResponse::ok(
        id,
        json!({
            "delivered": true,
            "scope": scope,
        }),
    )
}

fn is_syncable_tab_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("about:blank")
        || !cdp::is_user_visible_tab_url(trimmed)
        || dashboard::is_dashboard_url(trimmed)
    {
        return false;
    }
    if let Ok(parsed) = url::Url::parse(trimmed)
        && parsed
            .path()
            .to_ascii_lowercase()
            .ends_with("/dashboard.html")
        && matches!(
            parsed.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
        )
    {
        return false;
    }
    true
}

async fn handle_tabs_list(state: &AppState, id: String) -> RpcResponse {
    use futures_util::{StreamExt, stream};
    let running = state.sessions.lock().or_recover().clone();
    let targets: Vec<_> = {
        let Ok(lib) = state.library.read() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        let index: std::collections::HashMap<_, _> = lib
            .profiles
            .iter()
            .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
            .map(|p| (p.id, p))
            .collect();
        running
            .into_iter()
            .filter_map(|(pid, s)| Some((pid, index.get(&pid)?.sync_uuid.clone(), s)))
            .collect()
    };
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1800);
    let results = stream::iter(targets)
        .map(|(pid, uuid, s)| async move {
            let live = if let Some(port) = s.cdp_port {
                cdp::bounded_tabs(port, Duration::from_millis(600), deadline).await
            } else {
                None
            };
            (
                pid,
                uuid,
                live.unwrap_or_else(|| s.tabs.lock().or_recover().clone()),
            )
        })
        .buffered(8)
        .collect::<Vec<_>>()
        .await;
    let mut tabs = Vec::new();
    let Ok(lib) = state.library.read() else {
        return RpcResponse::err(id, "internal_error", "library lock poisoned");
    };
    let visible: std::collections::HashMap<_, _> = lib
        .profiles
        .iter()
        .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
        .map(|p| (p.id, p))
        .collect();
    for (pid, sync_uuid, targets) in results {
        let Some(p) = visible.get(&pid).filter(|p| p.sync_uuid == sync_uuid) else {
            continue;
        };
        let env_name = &p.config.name;
        let mut visible_idx = 0usize;
        for t in targets {
            if !is_syncable_tab_url(&t.url) {
                continue;
            }
            tabs.push(SyncedTabInfo {
                sync_uuid: sync_uuid.clone(),
                env_name: env_name.clone(),
                title: t.title,
                url: t.url,
                active: visible_idx == 0,
            });
            visible_idx += 1;
        }
    }

    RpcResponse::ok(id, json!({ "tabs": tabs }))
}

/// Queries `tabs.list` concurrently on all trusted peers with a crisp 2.5s per-peer timeout
/// so Desktop `Ctrl+K` can aggregate live PocketChat synced-browser tabs without blocking.
pub async fn fetch_remote_tabs_from_peers(node: &SyncNode) -> Vec<RemotePeerTab> {
    let peers = node.list_trusted_peers();
    if peers.is_empty() {
        return Vec::new();
    }

    let mut set = FuturesUnordered::new();

    for peer in peers {
        let Ok(peer_id) = EndpointId::from_str(peer.node_id.trim()) else {
            continue;
        };

        let peer_node_id = peer.node_id.clone();
        let peer_name = peer.name.clone();

        set.push(async move {
            let req = RpcRequest {
                id: format!("tabs-{}", uuid::Uuid::new_v4()),
                method: "tabs.list".to_owned(),
                params: json!({}),
            };
            let Ok(resp) = node.rpc_call(peer_id, &req, REMOTE_TABS_TIMEOUT).await else {
                return Vec::new();
            };
            if !resp.ok {
                return Vec::new();
            }
            let Some(mut result) = resp.result else {
                return Vec::new();
            };
            let tabs_val = result
                .as_object_mut()
                .and_then(|m| m.remove("tabs"))
                .unwrap_or(Value::Array(vec![]));
            let parsed: Vec<SyncedTabInfo> = serde_json::from_value(tabs_val).unwrap_or_default();
            parsed
                .into_iter()
                .filter(|t| is_syncable_tab_url(&t.url))
                .map(|t| RemotePeerTab {
                    peer_node_id: peer_node_id.clone(),
                    peer_name: peer_name.clone(),
                    sync_uuid: t.sync_uuid,
                    env_name: t.env_name,
                    title: t.title,
                    url: t.url,
                    active: t.active,
                })
                .collect()
        });
    }

    let mut all_tabs = Vec::new();
    while let Some(mut batch) = set.next().await {
        all_tabs.append(&mut batch);
    }
    all_tabs
}

async fn health(state: &AppState, id: String, input: Value) -> RpcResponse {
    use futures_util::{StreamExt, stream};
    let key = match input.get("syncUuid") {
        None => "",
        Some(Value::String(s)) => s.trim(),
        _ => return RpcResponse::err(id, "invalid_params", "环境标识无效"),
    };
    let limit = input["limit"].as_u64().unwrap_or(10).clamp(1, 10) as usize;
    let entries: Vec<_> = state
        .library
        .read()
        .or_recover()
        .profiles
        .iter()
        .filter(|p| {
            p.sync_to_phone
                && !p.archived
                && p.trashed == 0
                && (key.is_empty() || p.sync_uuid == key)
        })
        .take(limit)
        .map(|p| {
            (
                p.id,
                p.sync_uuid.clone(),
                public_label(&p.config.name).to_owned(),
                p.config.proxy.clone(),
            )
        })
        .collect();
    if !key.is_empty() && entries.is_empty() {
        return RpcResponse::err(id, "profile_not_found", "未找到已同步环境");
    }
    let results:Vec<Value>=stream::iter(entries).map(|(pid,uuid,name,proxy)|async move{
 let start=std::time::Instant::now();
 let summary=crate::network::address::mask_proxy(&proxy);
 let info=tokio::time::timeout(Duration::from_secs(4),crate::network::probe::probe_proxy(&proxy,4)).await;
 let latency=start.elapsed().as_millis().min(4000);
 let timeout=info.is_err();let info=info.unwrap_or_default();
 let exit=info.ip.parse::<std::net::IpAddr>().map(|v|v.to_string()).unwrap_or_default();
 let healthy=info.ok&&!exit.is_empty();
 let code=if healthy&&info.country_code.len()==2&&info.country_code.bytes().all(|b|b.is_ascii_alphabetic()){info.country_code.to_ascii_uppercase()}else{String::new()};
 json!({"profileId":pid,"syncUuid":uuid,"name":name,"proxySummary":summary,"healthy":healthy,"latencyMs":latency,"exitIp":if healthy{exit}else{String::new()},"countryCode":code,"error":if healthy{""}else if timeout{"体检超时"}else{"出口不可用"}})
 }).buffered(10).collect().await;
    let checked = results.len();
    let good = results.iter().filter(|x| x["healthy"] == true).count();
    RpcResponse::ok(
        id,
        json!({"ok":true,"action":"health_check","checkedCount":checked,"healthyCount":good,"results":results,"message":format!("已完成 {checked} 个环境代理体检（{good} 正常）")}),
    )
}
fn batch_group(
    state: &Arc<AppState>,
    emit: Option<&SyncEventEmitter>,
    id: String,
    input: &Value,
) -> RpcResponse {
    let Some(group) = input["group"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && public_label(s) == *s)
    else {
        return RpcResponse::err(id, "invalid_params", "请选择有效分组");
    };
    let Some(op @ ("open" | "close")) = input["operation"].as_str() else {
        return RpcResponse::err(id, "invalid_action", "分组操作无效");
    };
    let Ok(_lock) = state.sync.group_lock.try_lock() else {
        return RpcResponse::err(id, "busy", "已有分组操作执行中");
    };
    let open = op == "open";
    let eligible = |p: &crate::core::model::Profile| {
        p.config.group == group && !p.archived && p.trashed == 0 && p.sync_to_phone
    };
    let ids: Vec<_> = state
        .library
        .read()
        .or_recover()
        .profiles
        .iter()
        .filter(|p| eligible(p))
        .map(|p| p.id)
        .collect();
    if ids.is_empty() {
        return RpcResponse::err(id, "profile_not_found", "分组内没有已同步环境");
    }
    let running = state.running_ids();
    let selected: Vec<_> = ids
        .into_iter()
        .filter(|i| running.contains(i) != open)
        .collect();
    let capped = open && selected.len() > 6;
    let mut count = 0usize;
    for pid in selected.into_iter().take(if open { 6 } else { usize::MAX }) {
        if !state
            .library
            .read()
            .or_recover()
            .get(pid)
            .is_ok_and(eligible)
            || state.running_ids().contains(&pid) == open
        {
            continue;
        }
        if if open {
            state.open_profile(None, pid).is_ok()
        } else {
            state.close_profile(None, pid).is_ok()
        } {
            count += 1
        }
    }
    let msg = format!(
        "已{} {} 个已同步窗口{}",
        if open { "打开" } else { "关闭" },
        count,
        if capped {
            "（单次最多打开 6 个）"
        } else {
            ""
        }
    );
    if let Some(e) = emit {
        e("state-changed", json!({"reason":"batch_group"}));
        e(
            "sync-pc-control-event",
            json!({"action":"batch_group","message":msg,"atMs":now_ms()}),
        )
    }
    RpcResponse::ok(
        id,
        json!({"ok":true,"action":"batch_group","group":group,"operation":op,"affectedCount":count,"capped":capped,"message":msg}),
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
    fn large_payload_move_preserves_shape() {
        let perf = std::env::var_os("LUMA_PERF_RUST").is_some();
        for mb in [1, 4, 8] {
            let bytes = mb * 1024 * 1024 - 1024;
            let mut copy = Vec::new();
            let mut moved = Vec::new();
            for _ in 0..if perf { 30 } else { 1 } {
                let bare = json!({"schema":ENV_SCHEMA_V2,"syncUuid":"11111111-2222-3333-4444-555555555555","revision":3,"updatedAtMs":1800000000000i64,"identity":{"name":"fixture"},"fingerprints":{"mobile":{"padding":"x".repeat(bytes)}}});
                let wrapped = json!({"payload":bare});
                assert!(
                    serde_json::to_vec(&wrapped).unwrap().len()
                        <= super::super::node::MAX_RPC_FRAME_BYTES
                );
                let t = std::time::Instant::now();
                let old: SyncedEnvPayload =
                    serde_json::from_value(wrapped.get("payload").cloned().unwrap()).unwrap();
                copy.push(t.elapsed().as_nanos());
                let t = std::time::Instant::now();
                let current = unpack_env_pull_result(wrapped).unwrap();
                moved.push(t.elapsed().as_nanos());
                assert_eq!(current.sync_uuid, old.sync_uuid);
            }
            copy.sort();
            moved.sort();
            let p = (copy.len() * 95).div_ceil(100) - 1;
            println!(
                "PERF rpc_unwrap size_mib={mb} legacy_p95_ns={} current_p95_ns={}",
                copy[p], moved[p]
            );
        }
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
