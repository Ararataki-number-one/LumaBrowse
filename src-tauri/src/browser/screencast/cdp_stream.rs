//! Chromium frame acknowledgements and interactive input.
use super::capture::{select_target, take_data};
use super::{
    FrameCadence, ScreencastFrameEvent, ScreencastInput, ScreencastManager, ScreencastSessionInfo,
};
use crate::browser::cdp::Client;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde_json::json;
use std::{
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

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
        ScreencastInput::Stop => return Ok(true),
    }
    Ok(false)
}

impl ScreencastManager {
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
        stream.hub.stop.check()?;
        let mut client = Client::open_observed(&target.ws_url, Duration::from_secs(5), |socket| {
            stream.hub.stop.watch(socket)
        })?;
        client.call("Page.enable", json!({}))?;
        stream.hub.stop.check()?;

        // StopSignal shuts down the observer socket. Keep cleanup on an independent session.
        let minimized = client.is_minimized(Duration::from_secs(2));
        let viewport = if client.collapsed(Duration::from_secs(2))? {
            Some(Client::open_with_timeout(&target.ws_url, Duration::from_secs(5))?.emulate()?)
        } else {
            None
        };
        let quality = quality.clamp(35, 92);
        // Immediate initial frame so static/idle pages display with zero delay.
        let initial_frame = client
            .call_with_timeout(
                "Page.captureScreenshot",
                json!({
                    "format": "jpeg",
                    "quality": quality,
                    "fromSurface": !minimized,
                }),
                Duration::from_secs(4),
            )
            .ok()
            .and_then(|mut reply| take_data(&mut reply));

        let max_w = max_width.clamp(320, 1920);
        let max_h = max_height.clamp(240, 1200);
        stream.hub.stop.check()?;
        client.call(
            "Page.startScreencast",
            json!({
                "format": "jpeg",
                "quality": quality,
                "maxWidth": max_w,
                "maxHeight": max_h,
                "everyNthFrame": 1,
            }),
        )?;

        stream.hub.stop.check()?;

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
                let _viewport = viewport;
                let mut cadence = FrameCadence::new();
                let mut next_frame = Instant::now();
                'stream: while !stream.stopped() {
                    // Bound each input batch so continuous motion cannot starve ACKs.
                    for cmd in rx.try_iter().take(32) {
                        if stream.stopped()
                            || !matches!(dispatch_input(&mut client, cmd), Ok(false))
                        {
                            break 'stream;
                        }
                    }
                    let now = Instant::now();
                    let wait = if next_frame > now {
                        next_frame - now
                    } else {
                        Duration::from_millis(35)
                    };
                    match client.poll_message(wait) {
                        Ok(Some(mut msg)) => match msg["method"].as_str() {
                            Some("Page.screencastFrame") => {
                                let Some(params) = msg.get_mut("params") else {
                                    continue;
                                };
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
                                if let Some(data) = take_data(params) {
                                    let meta = &params["metadata"];
                                    let ev = ScreencastFrameEvent {
                                        profile_id,
                                        target_id: target_id_owned.clone(),
                                        format: "jpeg".into(),
                                        data_base64: data,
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
                                    stream.hub.replace(ev);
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
                    // Coalesce bursts, including a final trailing frame on an idle page.
                    let now = Instant::now();
                    if now >= next_frame
                        && let Some(frame) = stream.hub.take_ready()
                        && cadence.should_emit(&frame.data_base64, now)
                    {
                        if stream.hub.emit(&app, frame).is_err() {
                            break;
                        }
                        next_frame = now + Duration::from_millis(16);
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
}
