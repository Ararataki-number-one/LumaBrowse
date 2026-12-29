//! Exchange and merge workbench records with a trusted peer.

use super::{
    events::{emit_sync_changed, tauri_sync_emitter},
    limits::PEER_RPC_TIMEOUT,
};
use crate::commands::err;
use crate::core::context::AppState;
use crate::sync::{
    node::RpcRequest,
    workbench_sync::{
        WorkbenchSyncPayload, WorkbenchSyncResponse, build_local_workbench_sync_payload,
        merge_workbench_sync,
    },
};
use serde_json::json;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn sync_workbench_with_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    node_id: String,
) -> Result<WorkbenchSyncResponse, String> {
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

    let state_snap = state.inner().clone();
    let local_payload =
        tokio::task::spawn_blocking(move || build_local_workbench_sync_payload(&state_snap))
            .await
            .map_err(|e| e.to_string())?
            .map_err(err)?;

    let req = RpcRequest {
        id: format!("pc-wb-sync-{}", uuid::Uuid::new_v4()),
        method: "workbench.sync".to_owned(),
        params: serde_json::to_value(&local_payload).map_err(err)?,
    };
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "同步工作台超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端工作台同步失败".to_owned());
        return Err(msg);
    }

    let result = resp.result.ok_or("手机端未返回工作台同步数据")?;
    let peer_wb: WorkbenchSyncResponse =
        serde_json::from_value(result).map_err(|e| format!("解析手机端工作台数据失败：{e}"))?;

    let state_merge = state.inner().clone();
    let merged = tokio::task::spawn_blocking(move || {
        merge_workbench_sync(
            &state_merge,
            WorkbenchSyncPayload {
                memos: peer_wb.memos,
                cloud_bookmarks: peer_wb.cloud_bookmarks,
                web_tools: peer_wb.web_tools,
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;

    let _ = app.emit(
        "sync-workbench-updated",
        json!({
            "serverNowMs": merged.server_now_ms,
            "stats": merged.stats,
        }),
    );
    state.emit_state_changed(Some(&app), "sync_workbench");
    emit_sync_changed(&app, "workbench_synced");
    state.log_activity(
        Some(&app),
        "success",
        "已与手机完成 Bento 工作台双向同步",
        format!(
            "便签 {} · 网盘收藏 {} · 工具卡 {}",
            merged.stats.memos_merged, merged.stats.bookmarks_merged, merged.stats.tools_merged
        ),
    );
    Ok(merged)
}
