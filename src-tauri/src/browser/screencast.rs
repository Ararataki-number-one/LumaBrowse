//! Zero-restart live CDP Screencast observer & interactive human-takeover relay.
//!
//! Streams `Page.screencastFrame` JPEG frames from any running Chromium profile (including
//! `--headless=new` and `Stealth` background profiles) over loopback RFC 6455 WebSocket to the
//! Tauri UI, while forwarding optional mouse, wheel, keyboard, text, and navigation actions
//! without ever restarting the browser or disrupting AI automation sessions.
use crate::browser::cdp::{self, CdpTarget, Client};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};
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
    pub initial_frame: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreencastFrameEvent {
    pub profile_id: u32,
    pub target_id: String,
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

fn select_target(port: u16, target_id: Option<&str>) -> Result<CdpTarget> {
    let targets = cdp::list_page_targets(port)?;
    if let Some(wanted) = target_id.filter(|s| !s.trim().is_empty())
        && let Some(found) = targets.iter().find(|t| t.id == wanted)
    {
        return Ok(found.clone());
    }
    if let Some(visible) = targets
        .iter()
        .find(|t| cdp::is_user_visible_tab_url(&t.url))
    {
        return Ok(visible.clone());
    }
    targets
        .into_iter()
        .next()
        .ok_or_else(|| "当前窗口没有可观察的网页标签".into())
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

struct ActiveScreencast {
    stop: Arc<AtomicBool>,
    tx: Sender<ScreencastInput>,
}

#[derive(Default)]
pub struct ScreencastManager {
    sessions: Mutex<BTreeMap<u32, ActiveScreencast>>,
}

impl ScreencastManager {
    pub fn new() -> Self {
        Self::default()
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
        self.stop(profile_id);

        let target = select_target(port, target_id)?;
        let mut client = Client::open(&target.ws_url)?;
        let _ = client.call("Page.enable", json!({}));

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

        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<ScreencastInput>();
        {
            self.sessions.lock().or_recover().insert(
                profile_id,
                ActiveScreencast {
                    stop: stop.clone(),
                    tx,
                },
            );
        }

        let info = ScreencastSessionInfo {
            profile_id,
            target_id: target.id.clone(),
            url: target.url.clone(),
            title: target.title.clone(),
            initial_frame,
        };

        let mut cur_url = target.url;
        let cur_title = target.title;
        let target_id_owned = target.id;
        let stop_flag = stop;
        let _ = thread::Builder::new()
            .name(format!("screencast-{profile_id}"))
            .spawn(move || {
                while !stop_flag.load(Ordering::Acquire) {
                    let mut should_stop = false;
                    while let Ok(cmd) = rx.try_recv() {
                        match dispatch_input(&mut client, cmd) {
                            Ok(true) | Err(_) => {
                                should_stop = true;
                                break;
                            }
                            Ok(false) => {}
                        }
                    }
                    if should_stop || stop_flag.load(Ordering::Acquire) {
                        break;
                    }
                    match client.poll_message(Duration::from_millis(35)) {
                        Ok(Some(msg)) => match msg["method"].as_str() {
                            Some("Page.screencastFrame") => {
                                let params = &msg["params"];
                                if let Some(sid) = params["sessionId"].as_i64() {
                                    let _ = client.send_command(
                                        None,
                                        "Page.screencastFrameAck",
                                        json!({ "sessionId": sid }),
                                    );
                                }
                                if let Some(data) = params["data"].as_str()
                                    && !data.is_empty()
                                {
                                    let meta = &params["metadata"];
                                    let ev = ScreencastFrameEvent {
                                        profile_id,
                                        target_id: target_id_owned.clone(),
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
                let _ = app.emit(
                    "browser-screencast-ended",
                    json!({ "profileId": profile_id, "targetId": target_id_owned }),
                );
            });

        Ok(info)
    }

    pub fn send_input(&self, profile_id: u32, input: ScreencastInput) -> Result<()> {
        let guard = self.sessions.lock().or_recover();
        let active = guard
            .get(&profile_id)
            .ok_or("当前未开启该窗口的实时观察流")?;
        active
            .tx
            .send(input)
            .map_err(|_| "实时观察连接已断开".into())
    }

    pub fn stop(&self, profile_id: u32) -> bool {
        let removed = self.sessions.lock().or_recover().remove(&profile_id);
        if let Some(active) = removed {
            active.stop.store(true, Ordering::Release);
            let _ = active.tx.send(ScreencastInput::Stop);
            true
        } else {
            false
        }
    }

    pub fn stop_all(&self) {
        let all: Vec<ActiveScreencast> = {
            let mut guard = self.sessions.lock().or_recover();
            let keys: Vec<u32> = guard.keys().copied().collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        for active in all {
            active.stop.store(true, Ordering::Release);
            let _ = active.tx.send(ScreencastInput::Stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
