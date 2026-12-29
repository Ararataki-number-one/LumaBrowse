use super::{AppState, LiveBrowser};
use crate::browser::{cdp, cookies, fingerprint_script, page_automation, webdriver, win32_layout};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

impl AppState {
    pub fn ensure_webdriver_session(&self, profile_id: u32) -> Result<(u16, String)> {
        let sess = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行")?;
        let port = sess
            .webdriver_port
            .ok_or("当前窗口未使用 Servo WebDriver 协议")?;
        if let Some(existing) = sess.webdriver_session.lock().or_recover().clone() {
            return Ok((port, existing));
        }
        let sid = webdriver::create_session(port, Duration::from_secs(4))?;
        *sess.webdriver_session.lock().or_recover() = Some(sid.clone());
        Ok((port, sid))
    }

    pub fn resolve_page_backend(&self, profile_id: u32) -> Result<page_automation::PageBackend> {
        let sess = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无法操控网页")?;
        if let Some(port) = sess.cdp_port {
            return Ok(page_automation::PageBackend::Cdp(port));
        }
        if sess.webdriver_port.is_some() {
            let (port, session_id) = self.ensure_webdriver_session(profile_id)?;
            return Ok(page_automation::PageBackend::WebDriver { port, session_id });
        }
        Err("当前窗口内核不支持实时页面直控（仅 Chromium CDP 与 Servo WebDriver 支持）".into())
    }

    pub(crate) fn wake_browser_workers(&self) {
        self.telemetry_wake.notify_one();
        // Pair with the predicate check before waiting, including a close just before sleep.
        let _guard = self.webdriver_wait.0.lock().or_recover();
        self.webdriver_wait.1.notify_all();
    }

    fn webdriver_interval(&self) -> Duration {
        if self.manager_hidden.load(Ordering::Acquire) {
            Duration::from_secs(15)
        } else if !self.manager_focused.load(Ordering::Acquire) {
            Duration::from_secs(5)
        } else {
            Duration::from_millis(1200)
        }
    }

    fn wait_for_webdriver_poll(&self, session: &LiveBrowser, connecting: bool) {
        let start = Instant::now();
        let (lock, changed) = &self.webdriver_wait;
        let mut guard = lock.lock().or_recover();
        while session.alive.load(Ordering::Acquire) {
            let interval = if connecting {
                Duration::from_millis(180)
            } else {
                self.webdriver_interval()
            };
            let Some(left) = interval.checked_sub(start.elapsed()) else {
                break;
            };
            (guard, _) = changed.wait_timeout(guard, left).or_recover();
        }
    }

    pub(super) fn spawn_webdriver_worker(
        self: &Arc<Self>,
        port: u16,
        launch_started: Instant,
        session: Arc<LiveBrowser>,
        app: Option<AppHandle>,
    ) {
        let state = self.clone();
        let _ = thread::Builder::new()
            .name(format!("webdriver-{}", session.profile_id))
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(12);
                let mut sid: Option<String> = None;
                while Instant::now() < deadline && session.alive.load(Ordering::Acquire) {
                    if let Ok(created) = webdriver::create_session(port, Duration::from_millis(600))
                    {
                        *session.webdriver_session.lock().or_recover() = Some(created.clone());
                        sid = Some(created);
                        break;
                    }
                    state.wait_for_webdriver_poll(&session, true);
                }
                let Some(session_id) = sid.filter(|_| session.alive.load(Ordering::Acquire)) else {
                    return;
                };
                let elapsed_ms = launch_started.elapsed().as_millis().max(1) as u64;
                session.launch_ms.store(elapsed_ms, Ordering::Release);
                if let Some(ref handle) = app {
                    let view = session.view();
                    let _ = handle.emit(
                        "profile-status-changed",
                        json!({
                            "profileId": session.profile_id,
                            "running": true,
                            "cdpPort": view.cdp_port,
                            "webdriverPort": view.webdriver_port,
                            "bridgePort": view.bridge_port,
                            "pid": view.pid,
                            "tabsCount": view.tabs_count,
                            "engineLabel": view.engine_label,
                            "launchMs": elapsed_ms,
                            "launchMode": view.launch_mode,
                        }),
                    );
                }
                let mut last_sig: Vec<(String, String)> = Vec::new();
                while session.alive.load(Ordering::Acquire) {
                    if let Ok(targets) =
                        webdriver::list_tabs(port, &session_id, Duration::from_millis(800))
                    {
                        let mut sig: Vec<(String, String)> = targets
                            .iter()
                            .map(|t| (t.id.clone(), t.url.clone()))
                            .collect();
                        sig.sort();
                        if sig != last_sig && session.alive.load(Ordering::Acquire) {
                            last_sig = sig;
                            *session.tabs.lock().or_recover() = targets.clone();
                            state.save_live_recovery_snapshot();
                            if let Some(ref handle) = app {
                                let _ = handle.emit(
                                    "profile-tabs-updated",
                                    json!({
                                        "profileId": session.profile_id,
                                        "tabs": targets,
                                    }),
                                );
                            }
                        }
                    }
                    state.wait_for_webdriver_poll(&session, false);
                }
            });
    }

    pub(super) fn spawn_process_watcher(
        self: &Arc<Self>,
        mut child: win32_layout::BrowserProcess,
        session: Arc<LiveBrowser>,
        app: Option<AppHandle>,
    ) -> std::io::Result<thread::JoinHandle<()>> {
        let state = self.clone();
        thread::Builder::new()
            .name(format!("watch-{}", session.profile_id))
            .spawn(move || {
                let _ = child.wait();
                drop(child);
                session.alive.store(false, Ordering::Release);
                let removed = {
                    let mut sessions = state.sessions.lock().or_recover();
                    // A close/relaunch can reuse this profile ID before the old watcher runs.
                    if sessions
                        .get(&session.profile_id)
                        .is_some_and(|s| Arc::ptr_eq(s, &session))
                    {
                        sessions.remove(&session.profile_id);
                        true
                    } else {
                        false
                    }
                };
                if removed {
                    state.wake_browser_workers();
                    if let Some(ref bridge) = session.bridge {
                        bridge.shutdown();
                    }
                    state.sync.events.publish(
                        None,
                        "pc_control",
                        "window_changed",
                        json!({"profileId":session.profile_id,"running":false}),
                    );
                    state.save_live_recovery_snapshot();
                    if let Some(ref handle) = app {
                        let _ = handle.emit(
                            "profile-status-changed",
                            json!({
                                "profileId": session.profile_id,
                                "running": false,
                            }),
                        );
                    }
                }
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn spawn_cdp_worker(
        self: &Arc<Self>,
        port: u16,
        launch_started: Instant,
        profile: crate::core::model::Profile,
        is_fingerprint_patched: bool,
        session: Arc<LiveBrowser>,
        app: Option<AppHandle>,
    ) {
        let script = if is_fingerprint_patched {
            String::new()
        } else {
            fingerprint_script::privacy_script(
                &profile.config.fingerprint,
                profile.config.restricted,
            )
            .unwrap_or_default()
        };
        let state = self.clone();
        let _ = thread::Builder::new()
            .name(format!("cdp-{}", session.profile_id))
            .spawn(move || {
                // Adaptive short-step backoff for fast loopback CDP readiness (eliminates 200ms fixed tail lag)
                const BACKOFF_MS: &[u64] = &[20, 25, 30, 40, 50, 60, 80, 100];
                let deadline = Instant::now() + Duration::from_secs(8);
                let mut attempt = 0usize;
                let mut ready = false;
                while Instant::now() < deadline {
                    if !session.alive.load(Ordering::Acquire) {
                        return;
                    }
                    if cdp::browser_ws_url_with_timeout(port, Duration::from_millis(220)).is_ok() {
                        ready = true;
                        break;
                    }
                    let delay = BACKOFF_MS[attempt.min(BACKOFF_MS.len() - 1)];
                    attempt += 1;
                    thread::sleep(Duration::from_millis(delay));
                }
                if !session.alive.load(Ordering::Acquire) {
                    return;
                }
                if ready {
                    let elapsed_ms = launch_started.elapsed().as_millis().max(1) as u64;
                    session.launch_ms.store(elapsed_ms, Ordering::Release);
                    if let Some(ref handle) = app {
                        let view = session.view();
                        let _ = handle.emit(
                            "profile-status-changed",
                            json!({
                                "profileId": session.profile_id,
                                "running": true,
                                "cdpPort": view.cdp_port,
                                "bridgePort": view.bridge_port,
                                "pid": view.pid,
                                "tabsCount": view.tabs_count,
                                "engineLabel": view.engine_label,
                                "launchMs": elapsed_ms,
                                "launchMode": view.launch_mode,
                            }),
                        );
                    }
                }
                if ready && session.alive.load(Ordering::Acquire) {
                    let _ = cookies::deliver(&state.data_dir, session.profile_id, |items| {
                        cdp::set_cookies(port, items)
                    });
                }
                let alive_flag = session.alive.clone();
                let _ = cdp::run_fingerprint_session(
                    port,
                    &profile,
                    &script,
                    is_fingerprint_patched,
                    || alive_flag.load(Ordering::Acquire),
                    |targets| {
                        if !session.alive.load(Ordering::Acquire) {
                            return;
                        }
                        *session.tabs.lock().or_recover() = targets.clone();
                        state.save_live_recovery_snapshot();
                        if let Some(ref handle) = app {
                            let _ = handle.emit(
                                "profile-tabs-updated",
                                json!({
                                    "profileId": session.profile_id,
                                    "tabs": targets,
                                }),
                            );
                        }
                    },
                );
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webdriver_adapts_and_close_interrupts_the_hidden_wait() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let session = super::super::tests::browser(1, 0);
        assert_eq!(state.webdriver_interval(), Duration::from_millis(1200));
        state.manager_focused.store(false, Ordering::Release);
        assert_eq!(state.webdriver_interval(), Duration::from_secs(5));
        state.set_manager_hidden(true);
        assert_eq!(state.webdriver_interval(), Duration::from_secs(15));
        let (tx, rx) = std::sync::mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                state.wait_for_webdriver_poll(&session, false);
                let _ = tx.send(());
            });
            thread::sleep(Duration::from_millis(25));
            session.alive.store(false, Ordering::Release);
            state.wake_browser_workers();
            assert!(rx.recv_timeout(Duration::from_millis(200)).is_ok());
        });
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}
