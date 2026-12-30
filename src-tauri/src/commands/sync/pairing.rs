//! Sync readiness, pairing sessions and trusted peer removal.

use super::events::{emit_sync_changed, tauri_sync_emitter};
use crate::commands::err;
use crate::core::context::AppState;
use crate::sync::manager::{ActivePairingView, SyncManager, SyncStatusView};
use iroh::EndpointId;
use std::{str::FromStr, sync::Arc};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn sync_get_status(
    passive: Option<bool>,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<SyncStatusView, String> {
    if passive == Some(true) {
        // Reuse the shell's post-paint status query as the readiness signal.
        state.first_paint.notify_one();
    } else if state.sync.current_node().is_none() {
        let state_arc = state.inner().clone();
        let emitter = tauri_sync_emitter(app);
        tauri::async_runtime::spawn(async move {
            let _ = state_arc
                .sync
                .ensure_started(state_arc.clone(), Some(emitter), None)
                .await;
        });
    }
    Ok(state.sync.status_view(&state))
}

#[tauri::command]
pub async fn sync_start_pairing(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ActivePairingView, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let session = node.start_pairing_session().map_err(err)?;
    let view = SyncManager::build_active_pairing_view(&node, &session).map_err(err)?;
    emit_sync_changed(&app, "pairing_started");
    state.log_activity(
        Some(&app),
        "info",
        "已生成手机互联配对二维码（5 分钟有效）",
        "仅允许一次性 CSPRNG 配对码与人工确认",
    );
    Ok(view)
}

#[tauri::command]
pub async fn sync_cancel_pairing(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    if let Some(node) = state.sync.current_node() {
        node.cancel_pairing_session();
    }
    emit_sync_changed(&app, "pairing_cancelled");
    Ok(())
}

#[tauri::command]
pub async fn sync_respond_pair_request(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request_id: String,
    approve: bool,
) -> Result<(), String> {
    let view = state
        .sync
        .respond_pair_request(&request_id, approve)
        .map_err(err)?;
    state.log_activity(
        Some(&app),
        if approve { "success" } else { "warn" },
        if approve {
            format!("已批准手机「{}」加入信任设备", view.device_name)
        } else {
            format!("已拒绝手机「{}」的配对请求", view.device_name)
        },
        view.platform,
    );
    emit_sync_changed(
        &app,
        if approve {
            "pair_approved"
        } else {
            "pair_rejected"
        },
    );
    Ok(())
}

#[tauri::command]
pub async fn sync_remove_trusted_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    node_id: String,
) -> Result<bool, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let id = EndpointId::from_str(node_id.trim()).map_err(|_| "无效的节点 ID")?;
    let removed = node.remove_trusted_peer(&id).map_err(err)?;
    if removed {
        state.sync.blob_tickets().revoke_peer(&id.to_string());
        state.log_activity(
            Some(&app),
            "info",
            "已解除信任的互联设备",
            format!("{}…", node_id.chars().take(12).collect::<String>()),
        );
        emit_sync_changed(&app, "peer_removed");
    }
    Ok(removed)
}
