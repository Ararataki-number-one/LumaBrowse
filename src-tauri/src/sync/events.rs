//! Authenticated event stream. Peer-specific data is filtered before serialization.
pub use super::event_bus::{EventBus, TOPICS};
use super::{
    emitter::SyncEventEmitter,
    node::{ALPN_EVENTS, SyncNode, SyncResult, read_json_frame, write_json_frame},
};
use crate::core::RecoverLock;
use iroh::{EndpointId, endpoint::Connection};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::time::{sleep, timeout};
pub async fn subscribe(
    node: &SyncNode,
    id: EndpointId,
    since: i64,
) -> SyncResult<(Connection, iroh::endpoint::RecvStream)> {
    if !node.is_trusted(&id) {
        return Err("untrusted".into());
    }
    let c = node
        .endpoint()
        .connect(node.resolve_peer_addr(id).await, ALPN_EVENTS)
        .await?;
    let (mut send, mut recv) = c.open_bi().await?;
    write_json_frame(
        &mut send,
        &json!({"type":"hello","deviceName":"LumaBrowse","sinceMs":since,"topics":TOPICS}),
    )
    .await?;
    send.finish()?;
    let ack: Value = read_json_frame(&mut recv).await?;
    if ack["ok"] != true || ack["heartbeatSec"] != 25 {
        return Err("no ack".into());
    }
    Ok((c, recv))
}

async fn watch(node: Arc<SyncNode>, id: EndpointId, emit: SyncEventEmitter) {
    let mut delay = 1;
    while node.is_trusted(&id) {
        let since = node
            .inbound_events
            .lock()
            .or_recover()
            .get(&id)
            .map_or(0, |c| c.since);
        if let Ok(Ok((_connection, mut recv))) =
            timeout(Duration::from_secs(15), subscribe(&node, id, since)).await
        {
            delay = 1;
            while let Ok(Ok(event)) = timeout(
                Duration::from_secs(65),
                read_json_frame::<_, Value>(&mut recv),
            )
            .await
            {
                if !node.is_trusted(&id) {
                    return;
                }
                let Some(topic) = event["topic"].as_str().filter(|s| TOPICS.contains(s)) else {
                    continue;
                };
                let Some(event_id) = event["eventId"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 80)
                else {
                    continue;
                };
                let kind = event["kind"].as_str().unwrap_or_default();
                if !matches!(
                    kind,
                    "download_completed"
                        | "transfer_progress"
                        | "workbench_updated"
                        | "inbox_received"
                        | "window_changed"
                        | "quota_updated"
                        | "account_switched"
                        | "env_updated"
                ) {
                    continue;
                }
                let ts = event["tsMs"].as_i64().unwrap_or_default();
                {
                    let mut cursors = node.inbound_events.lock().or_recover();
                    if !node.is_trusted(&id) {
                        return;
                    }
                    let cursor = cursors.entry(id).or_default();
                    if cursor.seen.iter().any(|s| s == event_id) {
                        continue;
                    }
                    cursor.since = cursor.since.max(ts);
                    cursor.seen.push_back(event_id.to_owned());
                    if cursor.seen.len() > 256 {
                        cursor.seen.pop_front();
                    }
                }
                emit(
                    "sync-peer-event",
                    json!({"nodeId":id.to_string(),"topic":topic,"kind":kind,"eventId":event_id,"tsMs":ts}),
                );
            }
        }
        sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(60)
    }
}
pub async fn supervise(node: Arc<SyncNode>, emit: SyncEventEmitter) {
    let mut jobs = HashMap::new();
    // The JoinSet aborts all readers on manager shutdown.
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        jobs.retain(|id, job: &mut tokio::task::AbortHandle| {
            if !node.is_trusted(id) {
                job.abort();
                false
            } else {
                !job.is_finished()
            }
        });
        for peer in node.list_trusted_peers() {
            if let Ok(id) = peer.node_id.parse::<EndpointId>() {
                jobs.entry(id)
                    .or_insert_with(|| tasks.spawn(watch(node.clone(), id, emit.clone())));
            }
        }
        // watch() owns reconnect backoff. Reconcile only on a durable trust
        // change or reader completion, including failed readers.
        tokio::select! {
            _ = node.peers_changed() => {},
            _ = tasks.join_next(), if !tasks.is_empty() => {},
        }
    }
}
