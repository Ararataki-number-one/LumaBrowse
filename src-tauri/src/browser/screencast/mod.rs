//! Zero-restart live CDP Screencast observer & interactive human-takeover relay.
//!
//! Streams `Page.screencastFrame` JPEG frames from any running Chromium profile (including
//! `--headless=new` and `Stealth` background profiles) over loopback RFC 6455 WebSocket to the
//! Tauri UI, while forwarding optional mouse, wheel, keyboard, text, and navigation actions
//! without ever restarting the browser or disrupting AI automation sessions.
mod capture;
mod cdp_stream;
mod stop;
#[cfg(test)]
mod tests;
mod webdriver_stream;

pub use capture::{PageScreenshot, capture_screenshot, capture_webdriver_screenshot};

use crate::browser::ai_activity::{ActivityGuard, AiActivityTracker};
use crate::core::{RecoverLock, vault::Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};
use stop::StopSignal;
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreencastSessionInfo {
    pub profile_id: u32,
    pub target_id: String,
    pub url: String,
    pub title: String,
    pub format: String,
    pub initial_frame: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreencastFrameEvent {
    pub profile_id: u32,
    pub target_id: String,
    pub format: String,
    pub data_base64: String,
    pub device_width: u32,
    pub device_height: u32,
    pub timestamp: f64,
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ScreencastInput {
    Mouse {
        #[serde(rename = "eventType")]
        event_type: String,
        x: f64,
        y: f64,
        #[serde(default)]
        button: Option<String>,
        #[serde(rename = "clickCount", default)]
        click_count: Option<i32>,
        #[serde(rename = "deltaX", default)]
        delta_x: Option<f64>,
        #[serde(rename = "deltaY", default)]
        delta_y: Option<f64>,
        #[serde(default)]
        modifiers: Option<i32>,
    },
    Key {
        #[serde(rename = "eventType")]
        event_type: String,
        key: String,
        #[serde(default)]
        code: Option<String>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        modifiers: Option<i32>,
    },
    InsertText {
        text: String,
    },
    Navigate {
        url: String,
    },
    Reload,
    History {
        delta: i32,
    },
    Stop,
}

fn frame_hash(data: &str) -> u64 {
    data.as_bytes()
        .iter()
        .fold(0xcbf29ce484222325, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        })
}

struct FrameCadence {
    last: Option<(u64, Instant)>,
    last_activity_at: Instant,
}

impl FrameCadence {
    fn new() -> Self {
        Self {
            last: None,
            last_activity_at: Instant::now(),
        }
    }

    fn should_emit(&mut self, data: &str, now: Instant) -> bool {
        let hash = frame_hash(data);
        if let Some((prev, emitted)) = self.last
            && prev == hash
        {
            if now.duration_since(emitted) < Duration::from_secs(2) {
                return false;
            }
        } else {
            self.last_activity_at = now;
        }
        self.last = Some((hash, now));
        true
    }

    fn interval(&self, now: Instant) -> Duration {
        if now.duration_since(self.last_activity_at) < Duration::from_secs(3) {
            Duration::from_millis(160)
        } else {
            Duration::from_millis(900)
        }
    }
}

// One replaceable frame per session. Only the worker publishes to Tauri.
// Cancellation clears the slot even while a socket read is in progress.
#[derive(Default)]
struct ScreencastHub {
    stop: StopSignal,
    pending: Mutex<Option<ScreencastFrameEvent>>,
    busy: AtomicBool,
}

impl ScreencastHub {
    fn cancel(&self) {
        self.stop.cancel();
        self.pending.lock().or_recover().take();
    }

    fn replace(&self, frame: ScreencastFrameEvent) {
        let mut slot = self.pending.lock().or_recover();
        if !self.stop.stopped() {
            *slot = Some(frame);
        }
    }

    fn ready(&self) -> bool {
        !self.busy.load(Ordering::Acquire) && !self.stop.stopped()
    }

    fn take_ready(&self) -> Option<ScreencastFrameEvent> {
        if self.ready() {
            self.pending.lock().or_recover().take()
        } else {
            None
        }
    }

    fn emit(self: &Arc<Self>, app: &AppHandle, frame: ScreencastFrameEvent) -> tauri::Result<()> {
        if self.stop.stopped() {
            return Ok(());
        }
        app.emit("browser-screencast-frame", &frame)?;
        drop(frame);
        // Wait for the native UI queue to advance before enqueueing another
        // event. The callback never owns pixels or prolongs the session.
        self.busy.store(true, Ordering::Release);
        let hub = Arc::downgrade(self);
        app.run_on_main_thread(move || {
            if let Some(hub) = hub.upgrade() {
                hub.busy.store(false, Ordering::Release);
            }
        })
    }
}

struct ActiveScreencast {
    _viewer: Option<ActivityGuard>,
    hub: Arc<ScreencastHub>,
    tx: SyncSender<ScreencastInput>,
}

impl Drop for ActiveScreencast {
    fn drop(&mut self) {
        self.hub.cancel();
        let _ = self.tx.try_send(ScreencastInput::Stop);
    }
}

type Streams = Mutex<BTreeMap<u32, ActiveScreencast>>;

// Reserve before the first blocking call. A stop during startup, a failed
// handshake, and overlapping starts must all retire the right worker.
struct StreamGuard {
    sessions: std::sync::Weak<Streams>,
    profile_id: u32,
    hub: Arc<ScreencastHub>,
}

impl StreamGuard {
    fn stopped(&self) -> bool {
        self.hub.stop.stopped()
    }
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        if let Some(sessions) = self.sessions.upgrade() {
            let mut map = sessions.lock().or_recover();
            if map
                .get(&self.profile_id)
                .is_some_and(|s| Arc::ptr_eq(&s.hub, &self.hub))
            {
                let retired = map.remove(&self.profile_id);
                drop(map);
                drop(retired);
            }
        }
    }
}

#[derive(Default)]
pub struct ScreencastManager {
    sessions: Arc<Streams>,
    activity: AiActivityTracker,
}

impl ScreencastManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_activity(activity: AiActivityTracker) -> Self {
        Self {
            activity,
            ..Self::default()
        }
    }

    fn reserve(&self, profile_id: u32) -> (StreamGuard, mpsc::Receiver<ScreencastInput>) {
        let (tx, rx) = mpsc::sync_channel(256);
        let hub = Arc::new(ScreencastHub::default());
        let viewer = self.activity.engage(profile_id);
        let previous = self.sessions.lock().or_recover().insert(
            profile_id,
            ActiveScreencast {
                _viewer: viewer,
                hub: hub.clone(),
                tx,
            },
        );
        drop(previous);
        (
            StreamGuard {
                sessions: Arc::downgrade(&self.sessions),
                profile_id,
                hub,
            },
            rx,
        )
    }

    pub fn send_input(&self, profile_id: u32, input: ScreencastInput) -> Result<()> {
        // A bounded number of messages also needs a per-message byte budget.
        let bounded = match &input {
            ScreencastInput::InsertText { text } => text.len() <= 4096,
            ScreencastInput::Navigate { url } => url.len() <= crate::network::address::MAX_URL,
            ScreencastInput::Key {
                event_type,
                key,
                code,
                text,
                ..
            } => {
                event_type.len() <= 32
                    && key.len() <= 64
                    && code.as_ref().is_none_or(|s| s.len() <= 64)
                    && text.as_ref().is_none_or(|s| s.len() <= 64)
            }
            ScreencastInput::Mouse {
                event_type, button, ..
            } => event_type.len() <= 32 && button.as_ref().is_none_or(|s| s.len() <= 16),
            _ => true,
        };
        if !bounded {
            return Err("实时观察输入内容过长".into());
        }
        let tx = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .ok_or("当前未开启该窗口的实时观察流")?
            .tx
            .clone();
        tx.try_send(input).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => "实时观察输入过快，请稍后再试".into(),
            mpsc::TrySendError::Disconnected(_) => "实时观察连接已断开".into(),
        })
    }

    pub fn stop(&self, profile_id: u32) -> bool {
        let retired = self.sessions.lock().or_recover().remove(&profile_id);
        retired.is_some()
    }

    pub fn stop_all(&self) {
        let retired = std::mem::take(&mut *self.sessions.lock().or_recover());
        drop(retired);
    }
}
