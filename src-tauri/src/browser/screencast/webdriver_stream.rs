//! Servo polling and W3C input dispatch.
use super::{
    FrameCadence, ScreencastFrameEvent, ScreencastInput, ScreencastManager, ScreencastSessionInfo,
};
use crate::browser::webdriver;
use crate::core::vault::Result;
use serde_json::json;
use std::sync::mpsc;
use std::{
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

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

impl ScreencastManager {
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
        stream.hub.stop.check()?;
        let cur_url =
            webdriver::get_url(port, &session_id, Duration::from_secs(2)).unwrap_or_default();
        stream.hub.stop.check()?;
        let cur_title =
            webdriver::get_title(port, &session_id, Duration::from_secs(2)).unwrap_or_default();
        stream.hub.stop.check()?;
        let handle = webdriver::current_handle(port, &session_id, Duration::from_secs(2))
            .unwrap_or_else(|_| "servo-main".into());

        stream.hub.stop.check()?;
        let initial_frame =
            webdriver::screenshot_png_base64(port, &session_id, Duration::from_secs(4)).ok();
        stream.hub.stop.check()?;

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
                    // A backed-up UI needs no additional screenshot allocation.
                    if !stream.hub.ready() {
                        continue;
                    }
                    let Ok(png) =
                        webdriver::screenshot_png_base64(port, &session_id, Duration::from_secs(3))
                    else {
                        break;
                    };
                    if stream.stopped() {
                        break;
                    }
                    if !cadence.should_emit(&png, Instant::now()) {
                        continue;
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
                    if stream.hub.emit(&app, ev).is_err() {
                        break;
                    }
                    // Publish and release pixels before potentially slow metadata reads.
                    tick = tick.wrapping_add(1);
                    if !stream.stopped() && tick.is_multiple_of(3) {
                        if let Ok(u) =
                            webdriver::get_url(port, &session_id, Duration::from_millis(800))
                        {
                            last_url = u;
                        }
                        if !stream.stopped()
                            && let Ok(t) =
                                webdriver::get_title(port, &session_id, Duration::from_millis(800))
                        {
                            last_title = t;
                        }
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
}
