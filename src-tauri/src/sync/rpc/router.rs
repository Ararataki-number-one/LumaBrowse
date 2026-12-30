use super::control::open_url;
use super::control::pc_control;
use super::download::handle_download_status;
use super::download::handle_download_submit;
use super::environment::handle_env_handoff_acquire;
use super::environment::handle_env_list;
use super::environment::handle_env_pull;
use super::environment::handle_env_push;
use super::file_offer::handle_file_offer;
use super::health::health;
use super::inbox::handle_inbox_send;
use super::quota::quota_request;
use super::rollcall::rollcall_request;
use super::tabs::handle_tabs_list;
use super::vault::handle_vault_sync;
use super::workbench::handle_workbench_sync;
use crate::core::clock::now_ms;
use crate::core::context::AppState;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcMethodHandler;
use crate::sync::node::RpcRequest;
use crate::sync::node::RpcResponse;
use iroh::EndpointId;
use serde_json::json;
use std::sync::Arc;

/// Builds the complete `/lumapocket/rpc/1` Phase 1 + Phase 2 method dispatcher wired to `AppState`.
pub fn build_rpc_handler(
    state: Arc<AppState>,
    emitter: Option<SyncEventEmitter>,
) -> RpcMethodHandler {
    dispatcher(move || Some(state.clone()), emitter)
}

/// The application's own node is already owned by AppState. Take a strong
/// reference only while an individual request is actually executing.
pub(in crate::sync) fn desktop_rpc_handler(
    state: &Arc<AppState>,
    emitter: Option<SyncEventEmitter>,
) -> RpcMethodHandler {
    let owner = Arc::downgrade(state);
    dispatcher(move || owner.upgrade(), emitter)
}

fn dispatcher(
    resolve: impl Fn() -> Option<Arc<AppState>> + Send + Sync + 'static,
    emitter: Option<SyncEventEmitter>,
) -> RpcMethodHandler {
    Arc::new(move |remote_id: EndpointId, req: RpcRequest| {
        let state = resolve();
        let emitter = emitter.clone();
        Box::pin(async move {
            let Some(state) = state else {
                return Some(RpcResponse::err(
                    req.id,
                    "unavailable",
                    "Desktop is closing",
                ));
            };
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
                "ai.quota_status" | "ai.switch_account" => quota_request(state, req).await,
                "rollcall.get_status" | "rollcall.sync_config" | "rollcall.trigger" => {
                    rollcall_request(state, req).await
                }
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

pub(super) fn dispatch_rpc_blocking(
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
        "download.submit" => Some(handle_download_submit(
            state, emitter, remote_id, req.id, req.params,
        )),
        "download.status" => Some(handle_download_status(state, remote_id, req.id, req.params)),
        "workbench.sync" => Some(handle_workbench_sync(state, emitter, req.id, req.params)),
        "inbox.send" => Some(handle_inbox_send(
            state, emitter, remote_id, req.id, req.params,
        )),

        _ => None,
    }
}
