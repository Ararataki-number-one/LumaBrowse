use crate::core::context::AppState;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use crate::sync::workbench_sync::WorkbenchSyncPayload;
use crate::sync::workbench_sync::merge_workbench_sync;
use serde_json::Value;
use serde_json::json;

pub(super) fn handle_workbench_sync(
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
