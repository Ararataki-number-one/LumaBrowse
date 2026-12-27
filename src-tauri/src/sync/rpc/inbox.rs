use super::dto::InboxSendParams;
use super::dto::MAX_INBOX_CONTENT_BYTES;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use crate::sync::runtime::InboxItem;
use iroh::EndpointId;
use serde_json::Value;
use serde_json::json;

pub(super) fn handle_inbox_send(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: InboxSendParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    if parsed.content.is_empty() {
        return RpcResponse::err(id, "invalid_params", "Inbox content must not be empty");
    }
    if parsed.content.len() > MAX_INBOX_CONTENT_BYTES {
        return RpcResponse::err(
            id,
            "payload_too_large",
            format!("Inbox content exceeds {MAX_INBOX_CONTENT_BYTES} bytes limit"),
        );
    }

    let kind = parsed.kind.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "url" | "text" | "totp") {
        return RpcResponse::err(
            id,
            "invalid_params",
            format!("Unsupported inbox kind: {}", parsed.kind),
        );
    }

    let scope = {
        let s = parsed.scope.trim();
        if s.is_empty() {
            "clipboard".to_owned()
        } else {
            s.to_owned()
        }
    };

    let (profile_id, profile_name) = if scope != "clipboard" {
        state
            .library
            .read()
            .ok()
            .and_then(|lib| {
                lib.find_by_sync_uuid(&scope)
                    .filter(|p| !p.archived && p.trashed == 0)
                    .map(|p| (Some(p.id), p.config.name.clone()))
            })
            .unwrap_or((None, String::new()))
    } else {
        (None, String::new())
    };

    let item_id = if parsed.id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        parsed.id.trim().chars().take(128).collect()
    };
    let created_at_ms = if parsed.created_at_ms > 0 {
        parsed.created_at_ms
    } else {
        now_ms()
    };
    let title = if parsed.title.trim().is_empty() {
        match kind.as_str() {
            "url" => "手机发来的链接".to_owned(),
            "totp" => "手机发来的验证码".to_owned(),
            _ => "手机发来的文本".to_owned(),
        }
    } else {
        parsed.title.trim().chars().take(120).collect()
    };

    // SECURITY / ANTI-COLLISION INVARIANT:
    // NEVER write to the Windows system clipboard here (especially when scope != "clipboard"!).
    // Deliver strictly to the bounded memory-only inbox ring (`<= 50`, zero disk persistence)
    // and emit `sync-inbox-received` so Desktop UI presents an explicit 1-click Toast action.
    let item = InboxItem {
        id: item_id,
        scope: scope.clone(),
        kind: kind.clone(),
        content: parsed.content,
        title: title.clone(),
        created_at_ms,
        from_node_id: remote_id.to_string(),
        profile_id,
        profile_name: profile_name.clone(),
        clipboard_written: false,
    };

    state.sync.push_inbox_item(item.clone());
    state.sync.events.publish(
        Some(remote_id),
        "inbox",
        "inbox_received",
        json!({"id":item.id}),
    );
    if let Some(emit) = emitter
        && let Ok(val) = serde_json::to_value(&item)
    {
        emit("sync-inbox-received", val);
    }

    // Never log raw `content` (protects TOTP/secret payloads from leaking into activity logs)
    let detail = if scope == "clipboard" {
        format!("类型：{kind} · 剪贴板收件箱")
    } else if !profile_name.is_empty() {
        format!("类型：{kind} · 定向至环境「{profile_name}」（未写入系统剪贴板）")
    } else {
        format!("类型：{kind} · 定向至环境 {scope}（未写入系统剪贴板）")
    };
    state.log_activity_with_emitter(emitter, "info", format!("收到手机投送：{title}"), detail);

    RpcResponse::ok(
        id,
        json!({
            "delivered": true,
            "scope": scope,
        }),
    )
}
