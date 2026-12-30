use super::framing::*;
use crate::core::{RecoverLock, clock::now_ms};
use iroh::{EndpointId, endpoint::Connection};
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::Mutex, time::Duration};
use tokio::{sync::broadcast, time::timeout};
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
    pub(super) fn forget_peer(&self, id: &EndpointId) {
        self.recent
            .lock()
            .or_recover()
            .retain(|event| event.peer.as_ref() != Some(id));
    }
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
        let hello: Value = read_request(&mut recv, 64 * 1024, Duration::from_secs(10)).await?;
        if !trusted() {
            c.close(CLOSE_CODE_UNTRUSTED.into(), b"untrusted peer");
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
                c.close(CLOSE_CODE_UNTRUSTED.into(), b"untrusted peer");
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
// Kept by the node across connection-pool resets, never persisted to disk.
// sinceMs is inclusive. Deduplicate by eventId, including events in the same millisecond.
#[derive(Default)]
pub(super) struct Cursor {
    pub(super) since: i64,
    pub(super) seen: VecDeque<String>,
}
