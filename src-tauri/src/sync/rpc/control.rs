use super::group::batch_group;
use super::profile_access::resolve_synced_profile_for_rpc;
use crate::browser::navigation_service::launch_url;
use crate::core::RecoverLock;
use crate::core::clock::now_ms;
use crate::core::context::AppState;
use crate::core::validation::public_label;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;

pub(super) fn public_origin(s: &str) -> Option<String> {
    let u = url::Url::parse(s).ok()?;
    (matches!(u.scheme(), "http" | "https") && !u.path().to_lowercase().contains("dashboard.html"))
        .then(|| u.origin().ascii_serialization())
}
pub(super) async fn open_url(state: &Arc<AppState>, id: String, p: Value) -> RpcResponse {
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
pub(super) fn pc_control(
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
