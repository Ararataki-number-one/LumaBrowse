use crate::core::context::AppState;
use crate::sync::node::RpcRequest;
use crate::sync::node::RpcResponse;
use serde_json::json;
use std::sync::Arc;

pub(super) async fn quota_request(state: Arc<AppState>, req: RpcRequest) -> Option<RpcResponse> {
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
    Some(
        match crate::sync::ai_quota::command(state, input, false).await {
            Ok(v) => RpcResponse::ok(req.id, v),
            Err(e) => RpcResponse::err(req.id, "ai_unavailable", e),
        },
    )
}
