//! Offer a selected file to a trusted peer using a scoped transfer ticket.

use super::{events::tauri_sync_emitter, limits::PEER_RPC_TIMEOUT};
use crate::commands::err;
use crate::core::context::AppState;
use crate::sync::node::RpcRequest;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn sync_send_file_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    file_path: String,
    node_id: String,
    target_scope: Option<String>,
) -> Result<Value, String> {
    let clean_path = file_path.trim().to_owned();
    if clean_path.is_empty() {
        return Err("请选择要发送的本地文件".into());
    }
    let scope = target_scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("workbench")
        .to_owned();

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

    let peer_id_str = peer_id.to_string();
    let ticket_store = state.sync.blob_tickets();
    let path_for_hash = clean_path.clone();
    let ticket = tokio::task::spawn_blocking(move || {
        ticket_store.mint_ticket(&peer_id_str, Path::new(&path_for_hash))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;
    if !node.is_trusted(&peer_id) {
        state.sync.blob_tickets().revoke_peer(&peer_id.to_string());
        return Err("目标设备已取消配对".into());
    }

    let req = RpcRequest {
        id: format!("pc-offer-{}", uuid::Uuid::new_v4()),
        method: "file.offer".to_owned(),
        params: json!({
            "ticketId": ticket.ticket_id,
            "fileName": ticket.file_name,
            "sizeBytes": ticket.size_bytes,
            "sha256": ticket.sha256,
            "mime": ticket.mime,
            "targetScope": scope,
        }),
    };
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "连接手机超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端拒收隔空快传文件".to_owned());
        return Err(msg);
    }

    let peer_res = resp.result.unwrap_or_else(|| json!({ "accepted": true }));
    state.log_activity(
        Some(&app),
        "success",
        format!("已向手机发送隔空快传：{}", ticket.file_name),
        format!("{} 字节 · 范围 {}", ticket.size_bytes, scope),
    );
    Ok(json!({
        "ok": true,
        "accepted": peer_res.get("accepted").and_then(Value::as_bool).unwrap_or(true),
        "autoPullStarted": peer_res.get("autoPullStarted").and_then(Value::as_bool).unwrap_or(false),
        "savedName": peer_res.get("savedName").and_then(Value::as_str).unwrap_or(&ticket.file_name),
        "ticketId": ticket.ticket_id,
        "fileName": ticket.file_name,
        "sizeBytes": ticket.size_bytes,
        "sha256": ticket.sha256,
        "mime": ticket.mime,
        "targetScope": scope,
    }))
}
