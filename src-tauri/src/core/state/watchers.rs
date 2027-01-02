use super::{AppState, LiveBrowser};
use crate::browser::ai_activity::detect_human_attention_cue;
use crate::browser::{cdp, cookies, fingerprint_script, page_automation, webdriver, win32_layout};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

// UI and background observation can request the initial connection together.
// Serialize creation outside both the session map and the published ID lock.
fn driver_session(
    session: &LiveBrowser,
    create: impl FnOnce() -> Result<String>,
) -> Result<String> {
    use crate::core::transaction::Gate;
    static GATES: [Gate; 128] = [const { Gate::new() }; 128];
    let _admission = GATES[session.profile_id as usize % GATES.len()].reserve();
    if !session.alive.load(Ordering::Acquire) {
        return Err("窗口已关闭".into());
    }
    if let Some(id) = session.webdriver_session.lock().or_recover().clone() {
        return Ok(id);
    }
    let id = create()?;
    let mut slot = session.webdriver_session.lock().or_recover();
    if !session.alive.load(Ordering::Acquire) {
        return Err("连接期间窗口已关闭".into());
    }
    *slot = Some(id.clone());
    Ok(id)
}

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
        let sid = driver_session(&sess, || {
            webdriver::create_session(port, Duration::from_secs(4))
        })?;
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
        if !sess.alive.load(Ordering::Acquire) {
            return Err("窗口已关闭".into());
        }
        if let Some(port) = sess.cdp_port {
            return Ok(page_automation::PageBackend::Cdp(port));
        }
        if let Some(port) = sess.webdriver_port {
            let session_id = driver_session(&sess, || {
                webdriver::create_session(port, Duration::from_secs(4))
            })?;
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
            let (next, result) = changed.wait_timeout(guard, left).or_recover();
            guard = next;
            // A control request explicitly asks for an immediate poll.
            if !result.timed_out() && !connecting {
                break;
            }
        }
    }

    fn tabs_changed(
        &self,
        session: &LiveBrowser,
        targets: Vec<cdp::CdpTarget>,
        app: Option<&AppHandle>,
    ) {
        let mut tabs = session.tabs.lock().or_recover();
        if !session.alive.load(Ordering::Acquire) {
            return;
        }
        let previous: std::collections::HashMap<_, _> = tabs.iter().map(|t| (&t.id, t)).collect();
        let mut urls_changed = targets.len() != tabs.len()
            || targets
                .iter()
                .zip(tabs.iter())
                .any(|(new, prev)| new.id != prev.id);
        let mut changed = urls_changed;
        for t in targets.iter().rev() {
            let old = previous.get(&t.id);
            let moved = old.is_none_or(|old| old.url != t.url);
            urls_changed |= moved;
            if moved || old.is_none_or(|old| old.title != t.title) {
                changed = true;
                if !t.url.is_empty() && cdp::is_user_visible_tab_url(&t.url) {
                    self.ai_activity
                        .navigation(session.profile_id, &t.url, &t.title);
                }
            }
        }
        if !changed {
            return;
        }
        if let Some(history) = self
            .idle_tabs
            .lock()
            .or_recover()
            .get_mut(&(session.profile_id, session.pid))
        {
            history.on_change(&previous, &targets);
        }
        let cue = targets
            .iter()
            .filter(|t| cdp::is_user_visible_tab_url(&t.url))
            .find_map(|t| detect_human_attention_cue(&t.url, &t.title));
        self.ai_activity.attention(session.profile_id, cue);
        *tabs = targets.clone();
        drop(tabs);
        // Title-only updates should never cause a recovery file write.
        if urls_changed {
            self.save_live_recovery_snapshot();
            self.wake_telemetry();
        }
        if let Some(handle) = app
            && (urls_changed || !self.manager_hidden.load(Ordering::Acquire))
        {
            let _ = handle.emit(
                "profile-tabs-updated",
                json!({
                    "profileId": session.profile_id, "tabs": targets,
                }),
            );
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
                    if let Ok(created) = driver_session(&session, || {
                        webdriver::create_session(port, Duration::from_millis(600))
                    }) {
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
                while session.alive.load(Ordering::Acquire) {
                    if let Ok(targets) =
                        webdriver::list_tabs(port, &session_id, Duration::from_millis(800))
                    {
                        state.tabs_changed(&session, targets, app.as_ref());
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
                session.alive.store(false, Ordering::Release);
                state
                    .idle_tabs
                    .lock()
                    .or_recover()
                    .remove(&(session.profile_id, session.pid));
                drop(child);
                let removed = {
                    let mut sessions = state.sessions.lock().or_recover();
                    // A close/relaunch can reuse this profile ID before the old watcher runs.
                    if sessions
                        .get(&session.profile_id)
                        .is_some_and(|s| Arc::ptr_eq(s, &session))
                    {
                        sessions.remove(&session.profile_id);
                        drop(state.take_browser_binding(&session));
                        state.ai_activity.remove_profile(session.profile_id);
                        state.screencasts.stop(session.profile_id);
                        true
                    } else {
                        false
                    }
                };
                if removed {
                    state.ai_activity.notify_removed(session.profile_id);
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
        deferred_urls: Vec<String>,
        restoring: bool,
        startup_receipt: Option<std::sync::mpsc::SyncSender<bool>>,
        session: Arc<LiveBrowser>,
        app: Option<AppHandle>,
    ) -> std::io::Result<()> {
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
        thread::Builder::new()
            .name(format!("cdp-{}", session.profile_id))
            .spawn(move || {
                // Adaptive short-step backoff for fast loopback CDP readiness (eliminates 200ms fixed tail lag)
                const BACKOFF_MS: &[u64] = &[20, 25, 30, 40, 50, 60, 80, 100];
                let deadline = Instant::now() + Duration::from_secs(8);
                let mut attempt = 0usize;
                let mut endpoint = None;
                while Instant::now() < deadline {
                    if !session.alive.load(Ordering::Acquire) {
                        return;
                    }
                    if let Ok(ws) =
                        cdp::browser_ws_url_with_timeout(port, Duration::from_millis(120))
                    {
                        endpoint = Some(ws);
                        break;
                    }
                    let delay = BACKOFF_MS[attempt.min(BACKOFF_MS.len() - 1)];
                    attempt += 1;
                    thread::sleep(Duration::from_millis(delay));
                }
                if !session.alive.load(Ordering::Acquire) {
                    return;
                }
                if endpoint.is_some() {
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
                if endpoint.is_some() && session.alive.load(Ordering::Acquire) {
                    let pending = cookies::deliver(&state.data_dir, session.profile_id, |items| {
                        if !session.alive.load(Ordering::Acquire) {
                            return Err("窗口已关闭".into());
                        }
                        cdp::set_cookies(port, items)
                    });
                    if pending.is_err() && session.alive.load(Ordering::Acquire) {
                        state.log_activity(
                            app.as_ref(),
                            "warn",
                            format!("窗口 #{} 的暂存 Cookie 未完全写入", session.profile_id),
                            "已保留暂存记录，请检查窗口连接与本地存储",
                        );
                    }
                }
                let alive_flag = session.alive.clone();
                let result = cdp::run_fingerprint_session(
                    port,
                    endpoint,
                    &profile,
                    &script,
                    is_fingerprint_patched,
                    &deferred_urls,
                    restoring,
                    |ok| {
                        if let Some(sender) = startup_receipt {
                            let _ = sender.try_send(ok);
                        }
                        if !ok && alive_flag.load(Ordering::Acquire) {
                            state.log_activity(
                                app.as_ref(),
                                "warn",
                                format!("窗口 #{} 未能打开所有启动页", session.profile_id),
                                "请检查网络连接和页面加载状态",
                            );
                        }
                    },
                    || alive_flag.load(Ordering::Acquire),
                    |targets| state.tabs_changed(&session, targets, app.as_ref()),
                );
                if result.is_err() && alive_flag.load(Ordering::Acquire) {
                    state.log_activity(
                        app.as_ref(),
                        "warn",
                        format!("窗口 #{} 的浏览器连接中断", session.profile_id),
                        "标签页状态可能未更新，请重新打开窗口",
                    );
                }
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_of_existing_tabs_updates_recovery_order() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let session = super::super::tests::browser(1, 0);
        let tab = |id: &str| cdp::CdpTarget {
            id: id.to_owned(),
            title: id.to_owned(),
            url: format!("https://fixture.invalid/{id}"),
            ws_url: String::new(),
        };
        state
            .sessions
            .lock()
            .or_recover()
            .insert(1, session.clone());
        state.tabs_changed(&session, vec![tab("b"), tab("a")], None);
        state.flush_live_recovery_snapshot()?;
        state.tabs_changed(&session, vec![tab("a"), tab("b")], None);
        state.flush_live_recovery_snapshot()?;
        let saved = state
            .storage
            .with(|db| db.load_live_session())
            .ok_or("missing reordered tabs")?;
        assert_eq!(
            saved.windows[0].tabs,
            ["https://fixture.invalid/a", "https://fixture.invalid/b"]
        );
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn driver_creation_is_shared_and_late_session_ids_are_discarded() -> Result<()> {
        use std::sync::atomic::AtomicUsize;
        let session = super::super::tests::browser(21, 0);
        let calls = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let value = driver_session(&session, || {
                        assert!(session.webdriver_session.try_lock().is_ok());
                        calls.fetch_add(1, Ordering::AcqRel);
                        thread::sleep(Duration::from_millis(5));
                        Ok("shared".into())
                    })
                    .unwrap();
                    assert_eq!(value, "shared");
                });
            }
        });
        assert_eq!(calls.load(Ordering::Acquire), 1);
        session.webdriver_session.lock().or_recover().take();
        let late = driver_session(&session, || {
            session.alive.store(false, Ordering::Release);
            Ok("late".into())
        });
        assert!(late.is_err());
        assert!(session.webdriver_session.lock().or_recover().is_none());
        assert!(driver_session(&session, || unreachable!()).is_err());
        Ok(())
    }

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
            state.wake_browser_workers();
            assert!(rx.recv_timeout(Duration::from_millis(500)).is_ok());
            assert!(session.alive.load(Ordering::Acquire));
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
