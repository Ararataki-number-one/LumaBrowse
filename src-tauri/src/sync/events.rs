//! Authenticated event stream. Peer-specific data is filtered before serialization.
use super::{
    SyncEventEmitter,
    node::{ALPN_EVENTS, SyncNode, SyncResult, read_json_frame, write_json_frame},
};
use crate::core::RecoverLock;
use crate::core::model::now_ms;
use iroh::{EndpointId, endpoint::Connection};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::broadcast,
    time::{sleep, timeout},
};
pub const TOPICS: [&str; 6] = [
    "transfer",
    "workbench",
    "inbox",
    "pc_control",
    "ai_quota",
    "env",
];
#[derive(Clone)]
struct Event {
    peer: Option<EndpointId>,
    frame: Value,
}
pub struct EventBus {
    tx: broadcast::Sender<Event>,
    recent: Mutex<VecDeque<Event>>,
}
impl Default for EventBus {
    fn default() -> Self {
        Self {
            tx: broadcast::channel(256).0,
            recent: Mutex::default(),
        }
    }
}
fn frame(topic: &str, kind: &str, payload: Value) -> Value {
    json!({"eventId":uuid::Uuid::new_v4().to_string(),"topic":topic,"kind":kind,"tsMs":now_ms(),"payload":payload})
}
impl EventBus {
    pub fn publish(&self, peer: Option<EndpointId>, topic: &str, kind: &str, payload: Value) {
        let e = Event {
            peer,
            frame: frame(topic, kind, payload),
        };
        let mut recent = self.recent.lock().or_recover();
        if kind != "transfer_progress" {
            recent.push_back(e.clone());
            while recent.len() > 256 {
                recent.pop_front();
            }
        }
        let _ = self.tx.send(e);
    }
    pub async fn serve(&self, c: Connection, trusted: impl Fn() -> bool) -> SyncResult<()> {
        let id = c.remote_id();
        let (mut send, mut recv) = timeout(Duration::from_secs(10), c.accept_bi()).await??;
        let hello: Value = timeout(Duration::from_secs(10), read_json_frame(&mut recv)).await??;
        if !trusted() {
            c.close(super::node::CLOSE_CODE_UNTRUSTED.into(), b"untrusted peer");
            return Ok(());
        }
        // A diagnostic is never a subscription. Don't enter the replay or heartbeat path.
        if hello == json!({"type":"probe"}) {
            write_json_frame(
                &mut send,
                &json!({"ok":true,"type":"probe","alpn":"/lumapocket/events/1"}),
            )
            .await?;
            send.finish()?;
            // Keep the connection alive until the ACK is delivered or the peer disappears.
            let _ = timeout(Duration::from_secs(6), send.stopped()).await;
            return Ok(());
        }
        let topics = hello["topics"].as_array().ok_or("no topics")?;
        if hello["type"] != "hello"
            || topics.is_empty()
            || topics.len() > TOPICS.len()
            || !topics
                .iter()
                .all(|v| TOPICS.contains(&v.as_str().unwrap_or_default()))
        {
            return Err("invalid subscription".into());
        }
        let since = hello["sinceMs"]
            .as_i64()
            .unwrap_or_default()
            .max(now_ms() - 1_740_000);
        let (mut rx, mut pending) = {
            let recent = self.recent.lock().or_recover();
            (self.tx.subscribe(), recent.clone())
        };
        write_json_frame(
            &mut send,
            &json!({"ok":true,"serverNowMs":now_ms(),"heartbeatSec":25}),
        )
        .await?;
        let mut beat = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_secs(25),
            Duration::from_secs(25),
        );
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let event = if let Some(e) = pending.pop_front() {
                e
            } else {
                tokio::select! {
                 _=c.closed()=>return Ok(()),
                 _=beat.tick()=>Event{peer:None,frame:frame("ping","heartbeat",json!({}))},
                 event=rx.recv()=>event?,
                }
            };
            if !trusted() {
                c.close(super::node::CLOSE_CODE_UNTRUSTED.into(), b"untrusted peer");
                return Ok(());
            }
            let topic = &event.frame["topic"];
            if event.peer.is_some_and(|peer| peer != id)
                || (topic != "ping"
                    && (!topics.contains(topic)
                        || event.frame["tsMs"].as_i64().unwrap_or_default() < since))
            {
                continue;
            }
            timeout(
                Duration::from_secs(10),
                write_json_frame(&mut send, &event.frame),
            )
            .await??;
        }
    }
}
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
// Kept by the node across connection-pool resets, never persisted to disk.
// sinceMs is inclusive. Deduplicate by eventId, including events in the same millisecond.
#[derive(Default)]
pub(super) struct Cursor {
    since: i64,
    seen: VecDeque<String>,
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
