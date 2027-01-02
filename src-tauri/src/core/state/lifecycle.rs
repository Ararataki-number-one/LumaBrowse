use super::{AppState, RunningSessionView, WindowRectView};
use crate::browser::engines::LaunchMode;
use crate::browser::{cdp, dashboard, webdriver, win32_layout};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

impl AppState {
    pub fn running_ids(&self) -> HashSet<u32> {
        self.sessions.lock().or_recover().keys().copied().collect()
    }

    pub(super) fn session_snapshot(&self) -> Vec<Arc<super::LiveBrowser>> {
        self.sessions
            .lock()
            .or_recover()
            .values()
            .cloned()
            .collect()
    }

    pub fn running_views(&self) -> Vec<RunningSessionView> {
        self.session_snapshot().iter().map(|s| s.view()).collect()
    }

    pub fn running_window_rects(&self, ids: Option<&[u32]>) -> Vec<WindowRectView> {
        let targets: Vec<(u32, u32)> = {
            let sessions = self.sessions.lock().or_recover();
            if let Some(list) = ids {
                list.iter()
                    .filter_map(|id| sessions.get(id).map(|s| (*id, s.pid)))
                    .collect()
            } else {
                sessions.iter().map(|(&id, s)| (id, s.pid)).collect()
            }
        };
        targets
            .into_iter()
            .filter_map(|(profile_id, pid)| {
                let hwnd = win32_layout::find_process_windows(pid).into_iter().next()?;
                let (left, top, right, bottom) = win32_layout::get_window_rect(hwnd)?;
                Some(WindowRectView {
                    profile_id,
                    pid,
                    hwnd,
                    left,
                    top,
                    right,
                    bottom,
                    width: right - left,
                    height: bottom - top,
                })
            })
            .collect()
    }

    pub fn switch_profile_mode(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        target_mode: LaunchMode,
    ) -> Result<RunningSessionView> {
        self.switch_with_focus(app, profile_id, target_mode, true)
    }
    pub(super) fn switch_with_focus(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        target_mode: LaunchMode,
        focus_existing: bool,
    ) -> Result<RunningSessionView> {
        let session = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无法切换显示模式")?;
        let _active = self.ai_activity.engage(profile_id);
        let current_mode = *session.launch_mode.lock().or_recover();
        if current_mode == target_mode {
            if focus_existing && target_mode == LaunchMode::Visible {
                win32_layout::focus_process_window(session.pid);
            }
            return Ok(session.view());
        }

        // Fast zero-restart path: Stealth ⇄ Visible toggles HWND cloak/taskbar in 0ms with 0 JS interruption!
        if matches!(
            (current_mode, target_mode),
            (LaunchMode::Stealth, LaunchMode::Visible) | (LaunchMode::Visible, LaunchMode::Stealth)
        ) {
            let switched = match target_mode {
                LaunchMode::Visible => {
                    let mut ok =
                        win32_layout::show_process_windows_visible(session.pid, focus_existing);
                    if !ok {
                        win32_layout::wait_for_process_windows(&[session.pid], 1200);
                        ok =
                            win32_layout::show_process_windows_visible(session.pid, focus_existing);
                    }
                    ok
                }
                LaunchMode::Stealth => win32_layout::hide_process_windows_stealth(session.pid),
                LaunchMode::Headless => false,
            };
            if switched || win32_layout::background_test_mode() {
                *session.launch_mode.lock().or_recover() = target_mode;
                let view = session.view();
                if let Some(handle) = app {
                    let _ = handle.emit(
                        "profile-status-changed",
                        json!({
                            "profileId": profile_id,
                            "running": true,
                            "cdpPort": view.cdp_port,
                            "bridgePort": view.bridge_port,
                            "pid": view.pid,
                            "tabsCount": view.tabs_count,
                            "engineLabel": view.engine_label,
                            "launchMs": view.launch_ms,
                            "launchMode": target_mode,
                        }),
                    );
                }
                self.log_activity(
                    app,
                    "success",
                    format!(
                        "窗口 #{profile_id} 已零重启切换为{}",
                        if target_mode == LaunchMode::Visible {
                            "可见窗口"
                        } else {
                            "隐形后台"
                        }
                    ),
                    "进程、网页状态与 AI CDP 连接保持不断开",
                );
                return Ok(view);
            }
        }

        // Seamless relaunch path (Headless ⇄ Visible / Headless ⇄ Stealth):
        // Preserve live tabs via CDP + flush cookies/storage cleanly into the same user-data-dir.
        self.screencasts.stop(profile_id);
        let mut preserved_urls: Vec<String> = Vec::new();
        if let Some(port) = session.cdp_port {
            let live_tabs = cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
                .unwrap_or_else(|_| session.tabs.lock().or_recover().clone());
            for t in live_tabs {
                let u = t.url.trim();
                if !u.is_empty()
                    && u != "about:blank"
                    && cdp::is_user_visible_tab_url(u)
                    && !dashboard::is_dashboard_url(u)
                    && !preserved_urls.iter().any(|x| x == u)
                {
                    preserved_urls.push(u.to_owned());
                }
            }
        }
        let preserved_count = preserved_urls.len();
        self.close_profile(app, profile_id)?;
        // Brief pause to allow Windows filesystem to release Chromium SingletonLock & SQLite WAL
        thread::sleep(Duration::from_millis(160));
        let view = self.launch_with_focus(
            app,
            profile_id,
            target_mode,
            if preserved_urls.is_empty() {
                None
            } else {
                Some(preserved_urls)
            },
            false,
            focus_existing,
        )?;
        self.log_activity(
            app,
            "success",
            format!(
                "窗口 #{profile_id} 已无缝切换模式（{} → {}）",
                current_mode.as_str(),
                target_mode.as_str()
            ),
            format!("已保留会话目录与 Cookie，恢复 {preserved_count} 个网页标签"),
        );
        Ok(view)
    }

    // Call with sessions locked. A late watcher must not take the replacement
    // session's binding, even if a profile ID or numeric PID has been reused.
    pub(super) fn take_browser_binding(
        &self,
        session: &super::LiveBrowser,
    ) -> Option<Arc<win32_layout::BoundBrowser>> {
        let mut bindings = self.browser_bindings.lock().or_recover();
        if !bindings
            .get(&session.profile_id)?
            .matches(session.pid, &session.alive)
        {
            return None;
        }
        bindings.remove(&session.profile_id)
    }

    pub fn close_profile(&self, app: Option<&AppHandle>, profile_id: u32) -> Result<()> {
        self.close_profile_if(app, profile_id, None, || Ok(()))
    }

    pub(super) fn close_profile_if(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        expected: Option<&Arc<super::LiveBrowser>>,
        before_close: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        // Session removal precedes Chromium exit. Keep maintenance out of that gap.
        let closing = self.cache_gate.reserve();
        if let Some(expected) = expected
            && (!expected.alive.load(Ordering::Acquire)
                || !self
                    .sessions
                    .lock()
                    .or_recover()
                    .get(&profile_id)
                    .is_some_and(|s| Arc::ptr_eq(s, expected)))
        {
            return Err("窗口已退出或已重新启动，未关闭当前窗口".into());
        }
        // This is an admission permit, not a held mutex. A failed durable
        // checkpoint leaves the session, observer and process binding intact.
        before_close()?;
        let (session, binding, cleared) = {
            let mut sessions = self.sessions.lock().or_recover();
            if let Some(expected) = expected
                && let Some(current) = sessions.get(&profile_id)
                && !Arc::ptr_eq(expected, current)
            {
                return Err("窗口已重新启动，已保留休眠记录".into());
            }
            let session = sessions.remove(&profile_id);
            let binding = session.as_ref().and_then(|s| self.take_browser_binding(s));
            (
                session,
                binding,
                self.ai_activity.remove_profile(profile_id),
            )
        };
        self.screencasts.stop(profile_id);
        if cleared {
            self.ai_activity.notify_removed(profile_id);
        }
        let Some(session) = session else {
            return Ok(());
        };
        session.alive.store(false, Ordering::Release);
        self.wake_browser_workers();
        // Unbound fixtures and stale sessions have no authority over a PID,
        // HWND or loopback port. No session-map lock is held during I/O.
        if let Some(browser) = binding {
            let control = session.control.lock().or_recover().take();
            if let Some(mut ctrl) = control
                && browser.running()
            {
                ctrl.close();
            }
            if let Some(port) = session.cdp_port
                && browser.running()
            {
                let _ = cdp::close_browser_if_running(port, || browser.running());
            }
            let sid = session.webdriver_session.lock().or_recover().take();
            if let (Some(wd_port), Some(sid)) = (session.webdriver_port, sid)
                && browser.running()
            {
                let _ = webdriver::delete_session(wd_port, &sid);
            }
            if browser.running() {
                win32_layout::close_process_windows(session.pid);
            }
            browser.wait_or_terminate(2500);
        }
        drop(closing);
        if let Some(ref b) = session.bridge {
            b.shutdown();
        }
        self.save_live_recovery_snapshot();
        if let Some(handle) = app {
            let _ = handle.emit(
                "profile-status-changed",
                json!({
                    "profileId": profile_id,
                    "running": false,
                }),
            );
        }
        self.sync.events.publish(
            None,
            "pc_control",
            "window_changed",
            json!({"profileId":profile_id,"running":false}),
        );
        self.log_activity(app, "info", format!("已关闭窗口 #{profile_id}"), "");
        Ok(())
    }

    pub fn close_all_profiles(&self, app: Option<&AppHandle>) -> usize {
        let ids: Vec<u32> = self.sessions.lock().or_recover().keys().copied().collect();
        let count = ids.len();
        for id in ids {
            let _ = self.close_profile(app, id);
        }
        self.save_live_recovery_snapshot();
        let _ = self.flush_live_recovery_snapshot();
        count
    }

    pub fn shutdown_manager_keep_profiles(&self) {
        // Stop new requests and drain admitted work before taking the final
        // snapshot. A late open must not survive the close-all pass.
        self.force_quit.store(true, Ordering::Release);
        self.kernel_jobs.close();
        self.stop_control_server();
        let ipc = self.instance_ipc.lock().or_recover().take();
        if let Some(ipc) = ipc {
            ipc.shutdown();
        }
        self.screencasts.stop_all();
        self.updater.cancel_active_download();
        self.stop_and_flush();
        self.sync.auto_cloud.on_exit();
        self.sync.shutdown_sync();
        self.transfers.cancel_all();
        if let Some(ref flag) = *self.ytdlp_install_cancel.lock().or_recover() {
            flag.store(true, Ordering::Release);
        }
    }

    pub fn shutdown_all(&self) {
        self.shutdown_manager_keep_profiles();
        self.close_all_profiles(None);
    }
}
