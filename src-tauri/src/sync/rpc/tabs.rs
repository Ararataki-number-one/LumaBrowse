use super::dto::REMOTE_TABS_TIMEOUT;
use super::dto::RemotePeerTab;
use super::dto::SyncedTabInfo;
use crate::browser::cdp;
use crate::browser::dashboard;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::sync::node::RpcRequest;
use crate::sync::node::RpcResponse;
use crate::sync::node::SyncNode;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use iroh::EndpointId;
use serde_json::Value;
use serde_json::json;
use std::str::FromStr;
use std::time::Duration;

pub(super) fn is_syncable_tab_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("about:blank")
        || !cdp::is_user_visible_tab_url(trimmed)
        || dashboard::is_dashboard_url(trimmed)
    {
        return false;
    }
    if let Ok(parsed) = url::Url::parse(trimmed)
        && parsed
            .path()
            .to_ascii_lowercase()
            .ends_with("/dashboard.html")
        && matches!(
            parsed.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
        )
    {
        return false;
    }
    true
}

pub(super) async fn handle_tabs_list(state: &AppState, id: String) -> RpcResponse {
    use futures_util::{StreamExt, stream};
    let running = state.sessions.lock().or_recover().clone();
    let targets: Vec<_> = {
        let Ok(lib) = state.library.read() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        let index: std::collections::HashMap<_, _> = lib
            .profiles
            .iter()
            .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
            .map(|p| (p.id, p))
            .collect();
        running
            .into_iter()
            .filter_map(|(pid, s)| Some((pid, index.get(&pid)?.sync_uuid.clone(), s)))
            .collect()
    };
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1800);
    let results = stream::iter(targets)
        .map(|(pid, uuid, s)| async move {
            let live = if let Some(port) = s.cdp_port {
                cdp::bounded_tabs(port, Duration::from_millis(600), deadline).await
            } else {
                None
            };
            (
                pid,
                uuid,
                live.unwrap_or_else(|| s.tabs.lock().or_recover().clone()),
            )
        })
        .buffered(8)
        .collect::<Vec<_>>()
        .await;
    let mut tabs = Vec::new();
    let Ok(lib) = state.library.read() else {
        return RpcResponse::err(id, "internal_error", "library lock poisoned");
    };
    let visible: std::collections::HashMap<_, _> = lib
        .profiles
        .iter()
        .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
        .map(|p| (p.id, p))
        .collect();
    for (pid, sync_uuid, targets) in results {
        let Some(p) = visible.get(&pid).filter(|p| p.sync_uuid == sync_uuid) else {
            continue;
        };
        let env_name = &p.config.name;
        let mut visible_idx = 0usize;
        for t in targets {
            if !is_syncable_tab_url(&t.url) {
                continue;
            }
            tabs.push(SyncedTabInfo {
                sync_uuid: sync_uuid.clone(),
                env_name: env_name.clone(),
                title: t.title,
                url: t.url,
                active: visible_idx == 0,
            });
            visible_idx += 1;
        }
    }

    RpcResponse::ok(id, json!({ "tabs": tabs }))
}

/// Queries `tabs.list` concurrently on all trusted peers with a crisp 2.5s per-peer timeout
/// so Desktop `Ctrl+K` can aggregate live PocketChat synced-browser tabs without blocking.
pub async fn fetch_remote_tabs_from_peers(node: &SyncNode) -> Vec<RemotePeerTab> {
    let peers = node.list_trusted_peers();
    if peers.is_empty() {
        return Vec::new();
    }

    let mut set = FuturesUnordered::new();

    for peer in peers {
        let Ok(peer_id) = EndpointId::from_str(peer.node_id.trim()) else {
            continue;
        };

        let peer_node_id = peer.node_id.clone();
        let peer_name = peer.name.clone();

        set.push(async move {
            let req = RpcRequest {
                id: format!("tabs-{}", uuid::Uuid::new_v4()),
                method: "tabs.list".to_owned(),
                params: json!({}),
            };
            let Ok(resp) = node.rpc_call(peer_id, &req, REMOTE_TABS_TIMEOUT).await else {
                return Vec::new();
            };
            if !resp.ok {
                return Vec::new();
            }
            let Some(mut result) = resp.result else {
                return Vec::new();
            };
            let tabs_val = result
                .as_object_mut()
                .and_then(|m| m.remove("tabs"))
                .unwrap_or(Value::Array(vec![]));
            let parsed: Vec<SyncedTabInfo> = serde_json::from_value(tabs_val).unwrap_or_default();
            parsed
                .into_iter()
                .filter(|t| is_syncable_tab_url(&t.url))
                .map(|t| RemotePeerTab {
                    peer_node_id: peer_node_id.clone(),
                    peer_name: peer_name.clone(),
                    sync_uuid: t.sync_uuid,
                    env_name: t.env_name,
                    title: t.title,
                    url: t.url,
                    active: t.active,
                })
                .collect()
        });
    }

    let mut all_tabs = Vec::new();
    while let Some(mut batch) = set.next().await {
        all_tabs.append(&mut batch);
    }
    all_tabs
}
