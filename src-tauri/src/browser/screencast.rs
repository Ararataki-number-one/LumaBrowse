//! Zero-restart live CDP Screencast observer & interactive human-takeover relay.
//!
//! Streams `Page.screencastFrame` JPEG frames from any running Chromium profile (including
//! `--headless=new` and `Stealth` background profiles) over loopback RFC 6455 WebSocket to the
//! Tauri UI, while forwarding optional mouse, wheel, keyboard, text, and navigation actions
//! without ever restarting the browser or disrupting AI automation sessions.
mod stop;
use crate::browser::{
    cdp::{self, CdpTarget, Client},
    webdriver,
};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use stop::StopSignal;
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageScreenshot {
    pub profile_id: u32,
    pub target_id: String,
    pub url: String,
    pub title: String,
    pub format: String,
    pub data_base64: String,
}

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

fn requested_target(targets: Vec<CdpTarget>, target_id: Option<&str>) -> Result<CdpTarget> {
    let requested = target_id.filter(|id| !id.trim().is_empty());
    targets
        .into_iter()
        .find(|target| {
            cdp::is_user_visible_tab_url(&target.url) && requested.is_none_or(|id| id == target.id)
        })
        .ok_or_else(|| "指定网页标签已关闭或无法观察".into())
}

fn select_target(port: u16, target_id: Option<&str>) -> Result<CdpTarget> {
    requested_target(cdp::list_page_targets(port)?, target_id)
}

/// One-shot JPEG screenshot capture over local loopback CDP (works for Headless, Stealth, and Visible).
pub fn capture_screenshot(
    profile_id: u32,
    port: u16,
    target_id: Option<&str>,
    quality: u8,
) -> Result<PageScreenshot> {
    let target = select_target(port, target_id)?;
    let mut client = Client::open(&target.ws_url)?;
    let _ = client.call("Page.enable", json!({}));
    let reply = client.call(
        "Page.captureScreenshot",
        json!({
            "format": "jpeg",
            "quality": quality.clamp(30, 95),
            "fromSurface": true,
        }),
    )?;
    let data = reply["data"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("CDP 截图返回为空")?
        .to_owned();
    Ok(PageScreenshot {
        profile_id,
        target_id: target.id,
        url: target.url,
        title: target.title,
        format: "jpeg".into(),
        data_base64: data,
    })
}

/// One-shot PNG screenshot capture over Servo loopback W3C WebDriver.
pub fn capture_webdriver_screenshot(
    profile_id: u32,
    port: u16,
    session_id: &str,
    target_id: Option<&str>,
) -> Result<PageScreenshot> {
    if let Some(tid) = target_id.filter(|s| !s.trim().is_empty()) {
        webdriver::switch_window(port, session_id, tid)?;
    }
    let data = webdriver::screenshot_png_base64(port, session_id, Duration::from_secs(6))?;
    let url = webdriver::get_url(port, session_id, Duration::from_secs(2)).unwrap_or_default();
    let title = webdriver::get_title(port, session_id, Duration::from_secs(2)).unwrap_or_default();
    let handle = webdriver::current_handle(port, session_id, Duration::from_secs(2))
        .unwrap_or_else(|_| "servo-main".into());
    Ok(PageScreenshot {
        profile_id,
        target_id: handle,
        url,
        title,
        format: "png".into(),
        data_base64: data,
    })
}

fn dispatch_webdriver_input(port: u16, session_id: &str, input: ScreencastInput) -> Result<bool> {
    match input {
        ScreencastInput::Mouse {
            event_type,
            x,
            y,
            button,
            delta_x,
            delta_y,
            ..
        } => {
            let btn = button.as_deref().unwrap_or("left");
            let _ = webdriver::dispatch_mouse(
                port,
                session_id,
                &event_type,
                x,
                y,
                btn,
                delta_x.unwrap_or(0.0),
                delta_y.unwrap_or(0.0),
            );
        }
        ScreencastInput::Key {
            event_type, key, ..
        } => {
            let _ = webdriver::dispatch_key(port, session_id, &event_type, &key);
        }
        ScreencastInput::InsertText { text } => {
            let _ = webdriver::insert_text(port, session_id, &text);
        }
        ScreencastInput::Navigate { url } => {
            webdriver::navigate(port, session_id, &url)?;
        }
        ScreencastInput::Reload => {
            let _ = webdriver::refresh(port, session_id);
        }
        ScreencastInput::History { delta } => {
            if delta < 0 {
                let _ = webdriver::go_back(port, session_id);
            } else {
                let _ = webdriver::go_forward(port, session_id);
            }
        }
        ScreencastInput::Stop => return Ok(true),
    }
    Ok(false)
}

fn dispatch_input(client: &mut Client, input: ScreencastInput) -> Result<bool> {
    match input {
        ScreencastInput::Mouse {
            event_type,
            x,
            y,
            button,
            click_count,
            delta_x,
            delta_y,
            modifiers,
        } => {
            if !matches!(
                event_type.as_str(),
                "mousePressed" | "mouseReleased" | "mouseMoved" | "mouseWheel"
            ) || !x.is_finite()
                || !y.is_finite()
            {
                return Ok(false);
            }
            let mut params = json!({
                "type": event_type,
                "x": x.clamp(0.0, 16384.0),
                "y": y.clamp(0.0, 16384.0),
                "modifiers": modifiers.unwrap_or(0),
            });
            if let Some(btn) = button
                && matches!(btn.as_str(), "none" | "left" | "middle" | "right")
            {
                params["button"] = json!(btn);
            }
            if let Some(cc) = click_count {
                params["clickCount"] = json!(cc.clamp(0, 3));
            }
            if let Some(dx) = delta_x
                && dx.is_finite()
            {
                params["deltaX"] = json!(dx.clamp(-4000.0, 4000.0));
            }
            if let Some(dy) = delta_y
                && dy.is_finite()
            {
                params["deltaY"] = json!(dy.clamp(-4000.0, 4000.0));
            }
            client.send_command(None, "Input.dispatchMouseEvent", params)?;
        }
        ScreencastInput::Key {
            event_type,
            key,
            code,
            text,
            modifiers,
        } => {
            if !matches!(
                event_type.as_str(),
                "keyDown" | "keyUp" | "rawKeyDown" | "char"
            ) || key.len() > 64
            {
                return Ok(false);
            }
            let mut params = json!({
                "type": event_type,
                "key": key,
                "modifiers": modifiers.unwrap_or(0),
            });
            if let Some(c) = code
                && c.len() <= 64
            {
                params["code"] = json!(c);
            }
            if let Some(t) = text
                && t.len() <= 64
            {
                params["text"] = json!(t);
            }
            client.send_command(None, "Input.dispatchKeyEvent", params)?;
        }
        ScreencastInput::InsertText { text } => {
            if !text.is_empty() && text.len() <= 4096 {
                client.send_command(None, "Input.insertText", json!({ "text": text }))?;
            }
        }
        ScreencastInput::Navigate { url } => {
            let trimmed = url.trim();
            if trimmed == "about:blank" || valid(trimmed) {
                client.send_command(None, "Page.navigate", json!({ "url": trimmed }))?;
            } else {
                return Err("导航网址必须以 http:// 或 https:// 开头".into());
            }
        }
        ScreencastInput::Reload => {
            client.send_command(None, "Page.reload", json!({ "ignoreCache": false }))?;
        }
        ScreencastInput::History { delta } => {
            let expr = if delta < 0 {
                "window.history.back()"
            } else {
                "window.history.forward()"
            };
            client.send_command(None, "Runtime.evaluate", json!({ "expression": expr }))?;
        }
        ScreencastInput::Stop => {
            let _ = client.send_command(None, "Page.stopScreencast", json!({}));
            return Ok(true);
        }
    }
    Ok(false)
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

struct ActiveScreencast {
    stop: Arc<StopSignal>,
    tx: SyncSender<ScreencastInput>,
}

impl Drop for ActiveScreencast {
    fn drop(&mut self) {
        self.stop.cancel();
        let _ = self.tx.try_send(ScreencastInput::Stop);
    }
}

type Streams = Mutex<BTreeMap<u32, ActiveScreencast>>;

// Reserve before the first blocking call. A stop during startup, a failed
// handshake, and overlapping starts must all retire the right worker.
struct StreamGuard {
    sessions: std::sync::Weak<Streams>,
    profile_id: u32,
    stop: Arc<StopSignal>,
}

impl StreamGuard {
    fn stopped(&self) -> bool {
        self.stop.stopped()
    }
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        if let Some(sessions) = self.sessions.upgrade() {
            let mut map = sessions.lock().or_recover();
            if map
                .get(&self.profile_id)
                .is_some_and(|s| Arc::ptr_eq(&s.stop, &self.stop))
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
}

impl ScreencastManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn reserve(&self, profile_id: u32) -> (StreamGuard, mpsc::Receiver<ScreencastInput>) {
        let (tx, rx) = mpsc::sync_channel(256);
        let stop = Arc::new(StopSignal::default());
        let previous = self.sessions.lock().or_recover().insert(
            profile_id,
            ActiveScreencast {
                stop: stop.clone(),
                tx,
            },
        );
        drop(previous);
        (
            StreamGuard {
                sessions: Arc::downgrade(&self.sessions),
                profile_id,
                stop,
            },
            rx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        profile_id: u32,
        port: u16,
        target_id: Option<&str>,
        max_width: u32,
        max_height: u32,
        quality: u8,
        app: AppHandle,
    ) -> Result<ScreencastSessionInfo> {
        let (stream, rx) = self.reserve(profile_id);

        let target = select_target(port, target_id)?;
        stream.stop.check()?;
        let mut client = Client::open_observed(&target.ws_url, Duration::from_secs(5), |socket| {
            stream.stop.watch(socket)
        })?;
        client.call("Page.enable", json!({}))?;
        stream.stop.check()?;

        // Immediate initial frame so static/idle pages display with zero delay.
        let initial_frame = client
            .call(
                "Page.captureScreenshot",
                json!({
                    "format": "jpeg",
                    "quality": quality.clamp(35, 92),
                    "fromSurface": true,
                }),
            )
            .ok()
            .and_then(|v| v["data"].as_str().map(str::to_owned));

        let max_w = max_width.clamp(320, 1920);
        let max_h = max_height.clamp(240, 1200);
        let q = quality.clamp(35, 92);
        stream.stop.check()?;
        client.call(
            "Page.startScreencast",
            json!({
                "format": "jpeg",
                "quality": q,
                "maxWidth": max_w,
                "maxHeight": max_h,
                "everyNthFrame": 1,
            }),
        )?;

        if stream.stopped() {
            return Err("观察流已取消".into());
        }

        let info = ScreencastSessionInfo {
            profile_id,
            target_id: target.id.clone(),
            url: target.url.clone(),
            title: target.title.clone(),
            format: "jpeg".into(),
            initial_frame,
        };

        let mut cur_url = target.url;
        let cur_title = target.title;
        let target_id_owned = target.id;
        thread::Builder::new()
            .name(format!("screencast-{profile_id}"))
            .spawn(move || {
                let mut cadence = FrameCadence::new();
                while !stream.stopped() {
                    let mut should_stop = false;
                    // Bound each batch so continuous mouse motion cannot starve frame ACKs.
                    for cmd in rx.try_iter().take(32) {
                        if stream.stopped() {
                            break;
                        }
                        cadence.last_activity_at = Instant::now();
                        match dispatch_input(&mut client, cmd) {
                            Ok(true) | Err(_) => {
                                should_stop = true;
                                break;
                            }
                            Ok(false) => {}
                        }
                    }
                    if should_stop || stream.stopped() {
                        break;
                    }
                    match client.poll_message(Duration::from_millis(35)) {
                        Ok(Some(msg)) => match msg["method"].as_str() {
                            Some("Page.screencastFrame") => {
                                let params = &msg["params"];
                                if let Some(sid) = params["sessionId"].as_i64()
                                    && client
                                        .send_command(
                                            None,
                                            "Page.screencastFrameAck",
                                            json!({ "sessionId": sid }),
                                        )
                                        .is_err()
                                {
                                    break;
                                }
                                if let Some(data) = params["data"].as_str()
                                    && !data.is_empty()
                                    && !stream.stopped()
                                    && cadence.should_emit(data, Instant::now())
                                {
                                    let meta = &params["metadata"];
                                    let ev = ScreencastFrameEvent {
                                        profile_id,
                                        target_id: target_id_owned.clone(),
                                        format: "jpeg".into(),
                                        data_base64: data.to_owned(),
                                        device_width: meta["deviceWidth"]
                                            .as_f64()
                                            .map(|v| v.max(1.0) as u32)
                                            .unwrap_or(max_w),
                                        device_height: meta["deviceHeight"]
                                            .as_f64()
                                            .map(|v| v.max(1.0) as u32)
                                            .unwrap_or(max_h),
                                        timestamp: meta["timestamp"].as_f64().unwrap_or(0.0),
                                        url: cur_url.clone(),
                                        title: cur_title.clone(),
                                    };
                                    let _ = app.emit("browser-screencast-frame", &ev);
                                }
                            }
                            Some("Page.frameNavigated") => {
                                let frame = &msg["params"]["frame"];
                                if frame["parentId"].is_null()
                                    && let Some(next_url) = frame["url"].as_str()
                                {
                                    cur_url = next_url.to_owned();
                                }
                            }
                            _ => {}
                        },
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
                let _ = client.send_command(None, "Page.stopScreencast", json!({}));
                if stream.stopped() {
                    return;
                }
                let _ = app.emit(
                    "browser-screencast-ended",
                    json!({ "profileId": profile_id, "targetId": target_id_owned }),
                );
            })?;

        Ok(info)
    }

    /// Polling PNG live observer + interactive W3C Actions takeover for Servo (`--webdriver`).
    #[allow(clippy::too_many_arguments)]
    pub fn start_webdriver(
        &self,
        profile_id: u32,
        port: u16,
        session_id: String,
        target_id: Option<&str>,
        width: u32,
        height: u32,
        app: AppHandle,
    ) -> Result<ScreencastSessionInfo> {
        let (stream, rx) = self.reserve(profile_id);
        if let Some(tid) = target_id.filter(|s| !s.trim().is_empty()) {
            webdriver::switch_window(port, &session_id, tid)?;
        }
        stream.stop.check()?;
        let initial_frame =
            webdriver::screenshot_png_base64(port, &session_id, Duration::from_secs(4)).ok();
        stream.stop.check()?;
        let cur_url =
            webdriver::get_url(port, &session_id, Duration::from_secs(2)).unwrap_or_default();
        stream.stop.check()?;
        let cur_title =
            webdriver::get_title(port, &session_id, Duration::from_secs(2)).unwrap_or_default();
        stream.stop.check()?;
        let handle = webdriver::current_handle(port, &session_id, Duration::from_secs(2))
            .unwrap_or_else(|_| "servo-main".into());

        if stream.stopped() {
            return Err("观察流已取消".into());
        }

        let info = ScreencastSessionInfo {
            profile_id,
            target_id: handle.clone(),
            url: cur_url.clone(),
            title: cur_title.clone(),
            format: "png".into(),
            initial_frame,
        };

        let dev_w = width.clamp(320, 1920);
        let dev_h = height.clamp(240, 1200);
        thread::Builder::new()
            .name(format!("wd-cast-{profile_id}"))
            .spawn(move || {
                let mut cadence = FrameCadence::new();
                let mut tick = 0u64;
                let mut last_url = cur_url;
                let mut last_title = cur_title;
                'poll: while !stream.stopped() {
                    match rx.recv_timeout(cadence.interval(Instant::now())) {
                        Ok(first) => {
                            for cmd in std::iter::once(first).chain(rx.try_iter()).take(32) {
                                if stream.stopped()
                                    || matches!(
                                        dispatch_webdriver_input(port, &session_id, cmd),
                                        Ok(true)
                                    )
                                {
                                    break 'poll;
                                }
                                cadence.last_activity_at = Instant::now();
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    if stream.stopped() {
                        break;
                    }
                    if let Ok(png) =
                        webdriver::screenshot_png_base64(port, &session_id, Duration::from_secs(3))
                    {
                        if stream.stopped() {
                            break;
                        }
                        if !cadence.should_emit(&png, Instant::now()) {
                            continue;
                        }
                        if tick.is_multiple_of(3) {
                            if let Ok(u) =
                                webdriver::get_url(port, &session_id, Duration::from_millis(800))
                            {
                                last_url = u;
                            }
                            if let Ok(t) =
                                webdriver::get_title(port, &session_id, Duration::from_millis(800))
                            {
                                last_title = t;
                            }
                        }
                        tick = tick.wrapping_add(1);
                        if stream.stopped() {
                            break;
                        }
                        let ev = ScreencastFrameEvent {
                            profile_id,
                            target_id: handle.clone(),
                            format: "png".into(),
                            data_base64: png,
                            device_width: dev_w,
                            device_height: dev_h,
                            timestamp: crate::core::model::now() as f64,
                            url: last_url.clone(),
                            title: last_title.clone(),
                        };
                        let _ = app.emit("browser-screencast-frame", &ev);
                    } else {
                        break;
                    }
                }
                if stream.stopped() {
                    return;
                }
                let _ = app.emit(
                    "browser-screencast-ended",
                    json!({ "profileId": profile_id, "targetId": handle }),
                );
            })?;

        Ok(info)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_target_cannot_fall_back_to_an_unrelated_tab() {
        let page = CdpTarget {
            id: "live".into(),
            title: String::new(),
            url: "https://example.test/".into(),
            ws_url: String::new(),
        };
        assert!(requested_target(vec![page.clone()], Some("closed")).is_err());
        assert!(requested_target(vec![page], Some("live")).is_ok());
    }

    #[test]
    fn oversized_input_never_enters_the_worker_queue() {
        let manager = ScreencastManager::new();
        let (_worker, rx) = manager.reserve(1);
        assert!(
            manager
                .send_input(
                    1,
                    ScreencastInput::InsertText {
                        text: "x".repeat(4097)
                    }
                )
                .is_err()
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn fnv_frame_heartbeat_and_activity() {
        assert_eq!(frame_hash("hello"), 0xa430d84680aabd0b);
        let mut c = FrameCadence::new();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(c.should_emit("a", start));
        assert!(!c.should_emit("a", at(1999)));
        assert!(c.should_emit("a", at(2000)));
        assert_eq!(c.interval(at(2999)), Duration::from_millis(160));
        assert_eq!(c.interval(at(3000)), Duration::from_millis(900));
        assert!(c.should_emit("b", at(3001)));
        assert_eq!(c.interval(at(3001)), Duration::from_millis(160));
        c.last_activity_at = at(7000);
        assert_eq!(c.interval(at(7000)), Duration::from_millis(160));
    }

    #[test]
    fn saturated_input_does_not_block_stop() {
        let manager = ScreencastManager::new();
        let (worker, _rx) = manager.reserve(1);
        for _ in 0..256 {
            assert!(manager.send_input(1, ScreencastInput::Stop).is_ok())
        }
        assert!(manager.send_input(1, ScreencastInput::Stop).is_err());
        assert!(manager.stop(1));
        assert!(worker.stopped());
    }

    #[test]
    fn restart_retires_only_the_old_worker() {
        let manager = ScreencastManager::new();
        let (old, rx) = manager.reserve(1);
        let (new, next) = manager.reserve(1);
        assert!(old.stopped());
        assert!(matches!(rx.try_recv(), Ok(ScreencastInput::Stop)));
        drop(old);
        assert!(!new.stopped());
        assert!(manager.stop(1));
        assert!(new.stopped());
        assert!(matches!(next.try_recv(), Ok(ScreencastInput::Stop)));
        assert!(!manager.stop(1));
    }

    #[test]
    fn screencast_input_deserializes_safely() {
        let m: ScreencastInput = serde_json::from_value(json!({
            "type": "mouse",
            "eventType": "mousePressed",
            "x": 120.5,
            "y": 240.0,
            "button": "left",
            "clickCount": 1
        }))
        .unwrap();
        assert!(matches!(m, ScreencastInput::Mouse { .. }));

        let k: ScreencastInput = serde_json::from_value(json!({
            "type": "key",
            "eventType": "keyDown",
            "key": "Enter"
        }))
        .unwrap();
        assert!(matches!(k, ScreencastInput::Key { .. }));

        let n: ScreencastInput = serde_json::from_value(json!({
            "type": "navigate",
            "url": "https://example.com"
        }))
        .unwrap();
        assert!(matches!(n, ScreencastInput::Navigate { .. }));
    }
}
