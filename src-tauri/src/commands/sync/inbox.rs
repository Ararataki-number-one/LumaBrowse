//! Scoped peer delivery and local inbox management.

use super::{events::tauri_sync_emitter, limits::PEER_RPC_TIMEOUT};
use crate::commands::err;
use crate::core::{context::AppState, model::now_ms};
use crate::sync::{manager::InboxItem, node::RpcRequest};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn sync_send_inbox_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    node_id: String,
    scope: String,
    kind: String,
    content: String,
    title: Option<String>,
) -> Result<Value, String> {
    if content.is_empty() {
        return Err("投送内容不能为空".into());
    }
    if content.len() > 64 * 1024 {
        return Err("投送内容超过 64 KiB 限制".into());
    }
    let clean_kind = kind.trim().to_ascii_lowercase();
    if !matches!(clean_kind.as_str(), "url" | "text" | "totp") {
        return Err("不支持的投送类型（仅支持 url / text / totp）".into());
    }
    let clean_scope = {
        let s = scope.trim();
        if s.is_empty() {
            "clipboard".to_owned()
        } else {
            s.to_owned()
        }
    };
    let clean_title = title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match clean_kind.as_str() {
            "url" => "来自电脑的链接".to_owned(),
            "totp" => "来自电脑的验证码".to_owned(),
            _ => "来自电脑的文本".to_owned(),
        });

    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let peer_id: iroh::EndpointId = node_id.trim().parse().map_err(|_| "无效的对端节点 ID")?;
    if !node.is_trusted(&peer_id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let item_id = uuid::Uuid::new_v4().to_string();
    let req = RpcRequest {
        id: format!("pc-inbox-{}", uuid::Uuid::new_v4()),
        method: "inbox.send".to_owned(),
        params: json!({
            "id": item_id,
            "scope": clean_scope,
            "kind": clean_kind,
            "content": content,
            "title": clean_title,
            "createdAtMs": now_ms(),
        }),
    };
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "投送到手机超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端拒收投送内容".to_owned());
        return Err(msg);
    }

    // Never log raw `content` so secrets/TOTP stay out of activity logs
    state.log_activity(
        Some(&app),
        "info",
        format!("已向手机投送：{clean_title}"),
        format!("类型：{clean_kind} · 范围：{clean_scope}"),
    );
    let peer_res = resp
        .result
        .unwrap_or_else(|| json!({ "delivered": true, "scope": clean_scope }));
    Ok(json!({
        "id": item_id,
        "delivered": peer_res.get("delivered").and_then(Value::as_bool).unwrap_or(true),
        "scope": peer_res.get("scope").and_then(Value::as_str).unwrap_or(&clean_scope),
    }))
}

#[tauri::command]
pub fn sync_list_inbox(state: State<'_, Arc<AppState>>) -> Vec<InboxItem> {
    state.sync.list_inbox()
}

#[tauri::command]
pub fn sync_dismiss_inbox_item(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> bool {
    let removed = state.sync.dismiss_inbox_item(&id);
    if removed {
        let _ = app.emit("sync-inbox-updated", json!({ "dismissedId": id }));
    }
    removed
}
