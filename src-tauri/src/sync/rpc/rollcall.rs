//! Iroh P2P RPC handlers for cross-device evening roll-call sync and remote triggering.

use crate::core::context::AppState;
use crate::rollcall::model::RollCallConfig;
use crate::sync::node::{RpcRequest, RpcResponse};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn rollcall_request(state: Arc<AppState>, req: RpcRequest) -> Option<RpcResponse> {
    match req.method.as_str() {
        "rollcall.get_status" => {
            let snap = state.rollcall.status_snapshot();
            match serde_json::to_value(&snap) {
                Ok(v) => Some(RpcResponse::ok(req.id, v)),
                Err(e) => Some(RpcResponse::err(req.id, "internal", e.to_string())),
            }
        }
        "rollcall.sync_config" => {
            let direction = req
                .params
                .get("direction")
                .and_then(Value::as_str)
                .unwrap_or("pull");
            if direction == "push" {
                let Some(cfg_val) = req.params.get("config").cloned() else {
                    return Some(RpcResponse::err(req.id, "bad_params", "missing config"));
                };
                match serde_json::from_value::<RollCallConfig>(cfg_val) {
                    Ok(incoming) => match state.rollcall.import_from_sync(incoming) {
                        Ok(snap) => Some(RpcResponse::ok(
                            req.id,
                            json!({ "ok": true, "status": snap }),
                        )),
                        Err(e) => Some(RpcResponse::err(req.id, "sync_failed", e)),
                    },
                    Err(e) => Some(RpcResponse::err(
                        req.id,
                        "bad_params",
                        format!("invalid config payload: {e}"),
                    )),
                }
            } else {
                let cfg = state.rollcall.export_for_sync();
                let snap = state.rollcall.status_snapshot();
                Some(RpcResponse::ok(
                    req.id,
                    json!({ "ok": true, "config": cfg, "status": snap }),
                ))
            }
        }
        "rollcall.trigger" => {
            let action = req
                .params
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("probe");
            let force = req
                .params
                .get("force")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let dry_run = action != "checkin";
            let mode = if dry_run { "probe" } else { "remote_manual" };
            match state.rollcall.run_now(mode, dry_run, force).await {
                Ok(res) => match serde_json::to_value(&res) {
                    Ok(v) => Some(RpcResponse::ok(req.id, v)),
                    Err(e) => Some(RpcResponse::err(req.id, "internal", e.to_string())),
                },
                Err(e) => Some(RpcResponse::err(req.id, "trigger_failed", e)),
            }
        }
        _ => None,
    }
}
