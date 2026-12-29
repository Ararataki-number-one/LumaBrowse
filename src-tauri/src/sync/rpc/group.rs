use crate::core::RecoverLock;
use crate::core::clock::now_ms;
use crate::core::context::AppState;
use crate::core::validation::public_label;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;

pub(super) fn batch_group(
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
    let Some(_lock) = state.sync.group_lock.try_reserve() else {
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
