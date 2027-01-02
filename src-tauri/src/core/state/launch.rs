use super::{AppState, LiveBrowser, RunningSessionView};
use crate::browser::dashboard::DashboardServerContext;
use crate::browser::engines::{EngineKind, LaunchMode, LaunchSpec};
use crate::browser::{dashboard, engines, env_audit, memory, win32_layout};
use crate::core::RecoverLock;
use crate::core::model::now;
use crate::core::vault::Result;
use crate::network::proxy_bridge::ProxyBridge;
use crate::network::{address, probe};
use serde_json::json;
use std::collections::HashSet;
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

struct OpeningGuard<'a> {
    set: &'a Mutex<HashSet<u32>>,
    id: u32,
}

impl Drop for OpeningGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.set.lock() {
            g.remove(&self.id);
        }
    }
}

fn check_proxy_tcp_reachable(raw_proxy: &str) -> Result<()> {
    let Some(parts) = address::proxy_parts(raw_proxy)? else {
        return Ok(());
    };
    let display = address::proxy_display(raw_proxy);
    let addrs: Vec<_> = parts
        .host_port
        .to_socket_addrs()
        .map_err(|e| {
            format!(
                "启动前代理检测失败：无法解析代理节点 {display}（{e}），已拦截启动防止暴露真实 IP"
            )
        })?
        .collect();
    if addrs.is_empty() {
        return Err(format!(
            "启动前代理检测失败：无法解析代理节点 {display}，已拦截启动防止暴露真实 IP"
        )
        .into());
    }
    let timeout = Duration::from_millis(1800);
    let mut last_err = String::from("连接超时或被拒绝");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => {
                drop(stream);
                return Ok(());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }
    Err(format!(
        "启动前代理检测失败：无法连接代理节点 {display}（{last_err}），已拦截启动防止暴露真实 IP"
    )
    .into())
}

impl AppState {
    pub fn open_profile(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
    ) -> Result<RunningSessionView> {
        self.open_profile_with_mode(app, profile_id, LaunchMode::Visible, None)
    }

    pub fn open_profile_with_urls(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        override_urls: Option<Vec<String>>,
    ) -> Result<RunningSessionView> {
        self.open_profile_with_mode(app, profile_id, LaunchMode::Visible, override_urls)
    }

    pub fn open_profile_with_mode(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        launch_mode: LaunchMode,
        override_urls: Option<Vec<String>>,
    ) -> Result<RunningSessionView> {
        self.launch_profile(app, profile_id, launch_mode, override_urls, false)
    }

    pub(super) fn launch_profile(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        launch_mode: LaunchMode,
        override_urls: Option<Vec<String>>,
        restoring: bool,
    ) -> Result<RunningSessionView> {
        self.launch_with_focus(app, profile_id, launch_mode, override_urls, restoring, true)
    }

    pub(super) fn launch_with_focus(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        launch_mode: LaunchMode,
        override_urls: Option<Vec<String>>,
        restoring: bool,
        focus_existing: bool,
    ) -> Result<RunningSessionView> {
        let launch_started = Instant::now();
        // Per-profile RAII concurrency guard: prevents duplicate SingletonLock races & orphan bridges
        let _opening_guard = {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let existing = self.sessions.lock().or_recover().get(&profile_id).cloned();
                if let Some(existing) = existing {
                    if restoring {
                        return Err("窗口已在运行，休眠记录已保留，请先关闭窗口再唤醒".into());
                    }
                    let cur_mode = *existing.launch_mode.lock().or_recover();
                    if focus_existing
                        && cur_mode == LaunchMode::Visible
                        && launch_mode == LaunchMode::Visible
                    {
                        focus_existing_window(existing.pid);
                    }
                    return Ok(existing.view());
                }
                let reserved = {
                    let _gate = self.cache_gate.reserve();
                    if self.force_quit.load(Ordering::Acquire) {
                        return Err("管理器已开始退出".into());
                    }
                    self.opening_profiles.lock().or_recover().insert(profile_id)
                };
                if reserved {
                    break OpeningGuard {
                        set: &self.opening_profiles,
                        id: profile_id,
                    };
                }
                if Instant::now() >= deadline {
                    return Err("该窗口正在启动中，请稍候片刻再试".into());
                }
                thread::sleep(Duration::from_millis(50));
            }
        };
        let existing = self.sessions.lock().or_recover().get(&profile_id).cloned();
        if let Some(existing) = existing {
            if restoring {
                return Err("窗口已在运行，休眠记录已保留，请先关闭窗口再唤醒".into());
            }
            let cur_mode = *existing.launch_mode.lock().or_recover();
            if focus_existing
                && cur_mode == LaunchMode::Visible
                && launch_mode == LaunchMode::Visible
            {
                focus_existing_window(existing.pid);
            }
            return Ok(existing.view());
        }

        let (
            mut profile,
            active_kernels,
            mut ext_paths,
            dark,
            check_proxy_before_open,
            show_startup_dashboard,
            matched_route,
        ) = {
            let lib = self.library.read().or_recover();
            let p = lib.get(profile_id)?.clone();
            if p.archived || p.trashed != 0 {
                return Err("回收站中的窗口无法打开，请先恢复".into());
            }
            let mut ext_paths: Vec<String> = p.config.extensions.clone();
            for eid in &p.config.extension_ids {
                if let Some(ext) = lib.extensions.iter().find(|e| &e.id == eid)
                    && !ext_paths.contains(&ext.path)
                {
                    ext_paths.push(ext.path.clone());
                }
            }
            let dark = p.config.theme == "dark"
                || (p.config.theme == "system" && lib.prefs.theme == "dark");
            let matched_route = if p.config.proxy.is_empty() {
                None
            } else {
                lib.routes
                    .iter()
                    .find(|r| address::same_route(&r.address, &p.config.proxy))
                    .cloned()
            };
            (
                p,
                lib.prefs.active_kernels.clone(),
                ext_paths,
                dark,
                lib.prefs.check_proxy_before_open,
                lib.prefs.show_startup_dashboard,
                matched_route,
            )
        };

        ext_paths.retain(|p| Path::new(p).is_dir());
        // Pre-open proxy reachability gate BEFORE creating ProxyBridge or spawning Chromium (zero resource leak)
        if check_proxy_before_open
            && !profile.config.proxy.is_empty()
            && let Err(err) = check_proxy_tcp_reachable(&profile.config.proxy)
        {
            let err_msg = err.to_string();
            {
                let mut lib = self.library.write().or_recover();
                let mut touched = false;
                for r in &mut lib.routes {
                    if address::same_route(&r.address, &profile.config.proxy) {
                        r.last_error = "代理节点不可达（启动前拦截）".into();
                        r.last_latency_ms = None;
                        r.last_checked_at = now();
                        touched = true;
                    }
                }
                drop(lib);
                if touched {
                    let _ = self.persist();
                    self.emit_state_changed(app, "pre_open_proxy_blocked");
                }
            }
            self.log_activity(
                app,
                "warn",
                format!("启动前代理检测拦截：「{}」", profile.config.name),
                err_msg.clone(),
            );
            return Err(err_msg.into());
        }

        let installed = self.installed_kernels();
        let detected = self.detected_engines();
        let requested = EngineKind::parse(&profile.config.runtime);
        let resolved = engines::resolve_executable(
            requested,
            &profile.config.runtime_version,
            &active_kernels,
            &installed,
            &detected,
        )?;
        if let Some(ref notice) = resolved.fallback_notice {
            self.log_activity(app, "warn", "浏览器内核已平滑回退", notice.clone());
        }

        // Auto-align browser major version to the real engine major version when userAgentMode == "auto"
        if profile.config.fingerprint.user_agent_mode == "auto" && !resolved.version.is_empty() {
            profile
                .config
                .fingerprint
                .align_to_kernel_major(&resolved.version);
        }

        // Start per-profile local loopback ProxyBridge (supports Direct / HTTP Auth / SOCKS5 Auth + hot swap + per-profile rules)
        let bridge = if profile.config.bridge_always
            || !profile.config.proxy.is_empty()
            || show_startup_dashboard
            || profile.config.network_rules.has_active_rules()
        {
            let b = Arc::new(ProxyBridge::start(&profile.config.proxy)?);
            b.set_rules(Self::rules_from_config(&profile.config.network_rules));
            Some(b)
        } else {
            None
        };

        // Always attach the per-launch token-gated startup dashboard (`工作台`) onto the loopback bridge
        let dashboard_url = if let Some(ref b) = bridge {
            let mut snap = dashboard::build_dashboard_snapshot(
                &profile,
                &resolved.label,
                &resolved.version,
                resolved.is_fingerprint_patched,
                matched_route.as_ref(),
            );
            let dash_audit = env_audit::audit_profile_config(
                &profile.config,
                matched_route.as_ref(),
                &detected,
                None,
            );
            snap.audit_score = dash_audit.score;
            snap.audit_grade = dash_audit.grade;
            let state_weak = Arc::downgrade(self);
            let pid_for_probe = profile_id;
            let initial_proxy = profile.config.proxy.clone();
            let ctx = DashboardServerContext::new(
                snap,
                Arc::new(move || {
                    let live_proxy = state_weak
                        .upgrade()
                        .and_then(|st| {
                            st.library.read().ok().and_then(|lib| {
                                lib.get(pid_for_probe).ok().map(|p| p.config.proxy.clone())
                            })
                        })
                        .unwrap_or_else(|| initial_proxy.clone());
                    let summary = dashboard::masked_proxy_summary(&live_proxy);
                    let res = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt.block_on(probe::probe_proxy(&live_proxy, 8)),
                        Err(e) => probe::ProbeResult {
                            ok: false,
                            error: format!("探针运行时初始化失败: {e}"),
                            ..Default::default()
                        },
                    };
                    (res, Some(summary))
                }),
            );
            Some(b.attach_dashboard(ctx))
        } else {
            None
        };

        let cdp_port = if resolved.kind == EngineKind::Chromium {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            Some(listener.local_addr()?.port())
        } else {
            None
        };
        let webdriver_port = if resolved.kind == EngineKind::Servo {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            Some(listener.local_addr()?.port())
        } else {
            None
        };

        let profile_dir = crate::core::paths::managed(
            &self.data_dir,
            &Path::new("sessions").join(profile_id.to_string()),
        )?;
        std::fs::create_dir_all(&profile_dir)?;

        let mut startup_urls = match override_urls {
            Some(urls) if !urls.is_empty() => urls,
            _ => {
                let mut urls = dashboard::filter_dashboard_urls(profile.startup_urls());
                if launch_mode == LaunchMode::Visible
                    && show_startup_dashboard
                    && (resolved.kind != EngineKind::Servo || urls.is_empty())
                    && let Some(ref dash) = dashboard_url
                {
                    urls.insert(0, dash.clone());
                }
                urls
            }
        };
        let performance_mode = self
            .library
            .read()
            .or_recover()
            .prefs
            .browser_performance_mode
            .clone();
        // A command-line URL can issue its first request before CDP attaches. Start
        // stock Chromium on a blank document, then navigate with the policy installed.
        let mut deferred_urls = Vec::new();
        if cdp_port.is_some()
            && !resolved.is_fingerprint_patched
            && profile.config.fingerprint.enabled
        {
            if startup_urls
                .iter()
                .any(|u| u != "about:blank" && !address::valid(u))
            {
                return Err("启动页网址无效".into());
            }
            deferred_urls = std::mem::take(&mut startup_urls);
        }
        let spec = LaunchSpec {
            profile_id,
            kind: resolved.kind,
            executable: resolved.executable.clone(),
            engine_version: resolved.version.clone(),
            is_fingerprint_patched: resolved.is_fingerprint_patched,
            profile_dir,
            proxy_url: bridge.as_ref().map(|b| b.local_url()),
            cdp_port,
            webdriver_port,
            extensions: ext_paths,
            urls: startup_urls,
            background: win32_layout::background_test_mode(),
            launch_mode,
            dark,
            performance_mode: performance_mode.clone(),
        };

        if self.force_quit.load(Ordering::Acquire) {
            return Err("管理器已开始退出".into());
        }
        let (child, control) = engines::spawn_engine(&profile, &spec)?;
        let pid = child.id();
        let alive = Arc::new(AtomicBool::new(true));
        let browser = win32_layout::BoundBrowser::bind(&child, &alive)?;
        // Only apply Windows 11 EcoQoS throttling in `ultra` Headless mode; keep P-cores
        // unlocked in `eco` / `balanced` so pages and AI actions stay maximally snappy.
        if launch_mode == LaunchMode::Headless && performance_mode == "ultra" {
            let bound = Arc::downgrade(&browser);
            let active = alive.clone();
            let _ = thread::Builder::new()
                .name(format!("eco-qos-{profile_id}"))
                .spawn(move || {
                    thread::sleep(Duration::from_millis(900));
                    if let Some(process) = bound.upgrade()
                        && active.load(Ordering::Acquire)
                        && process.running()
                    {
                        let _ = memory::set_process_tree_eco_qos(pid, true);
                    }
                });
        }
        let initial_launch_ms = if cdp_port.is_none() {
            launch_started.elapsed().as_millis().max(1) as u64
        } else {
            0
        };
        let session = Arc::new(LiveBrowser {
            profile_id,
            engine_family: resolved.kind.as_str().into(),
            engine_label: resolved.label.clone(),
            pid,
            cdp_port,
            webdriver_port,
            webdriver_session: Mutex::new(None),
            bridge: bridge.clone(),
            alive: alive.clone(),
            control: Mutex::new(control),
            tabs: Mutex::new(Vec::new()),
            started_at: now(),
            launch_ms: AtomicU64::new(initial_launch_ms),
            launch_mode: Mutex::new(launch_mode),
        });

        // On interactive desktops, cloak & hide the Stealth browser HWND off-taskbar as soon as it appears.
        if launch_mode == LaunchMode::Stealth && !win32_layout::background_test_mode() {
            let sess_clone = session.clone();
            let _ = thread::Builder::new()
                .name(format!("stealth-hide-{profile_id}"))
                .spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while Instant::now() < deadline && sess_clone.alive.load(Ordering::Acquire) {
                        if *sess_clone.launch_mode.lock().or_recover() != LaunchMode::Stealth {
                            break;
                        }
                        if win32_layout::hide_process_windows_stealth(pid) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(60));
                    }
                });
        }

        {
            {
                let mut sessions = self.sessions.lock().or_recover();
                if self.force_quit.load(Ordering::Acquire) {
                    drop(sessions);
                    session.alive.store(false, Ordering::Release);
                    browser.wait_or_terminate(0);
                    return Err("启动期间管理器已退出".into());
                }
                self.ai_activity.start_profile(profile_id);
                self.browser_bindings
                    .lock()
                    .or_recover()
                    .insert(profile_id, browser);
                sessions.insert(profile_id, session.clone());
            }
            self.sync.events.publish(
                None,
                "pc_control",
                "window_changed",
                json!({"profileId":profile_id,"running":true,"launchMode":launch_mode.as_str()}),
            );
            let mut lib = self.library.write().or_recover();
            if let Ok(p) = lib.get_mut(profile_id) {
                p.last_used = now();
            }
        }
        let _ = self.persist();
        self.save_live_recovery_snapshot();

        let view = session.view();
        if let Some(handle) = app {
            let _ = handle.emit(
                "profile-status-changed",
                json!({
                    "profileId": profile_id,
                    "running": true,
                    "cdpPort": cdp_port,
                    "webdriverPort": webdriver_port,
                    "bridgePort": view.bridge_port,
                    "pid": pid,
                    "lastUsed": now(),
                    "tabsCount": 0,
                    "engineLabel": resolved.label,
                    "launchMode": launch_mode,
                }),
            );
        }
        let mode_cn = match launch_mode {
            LaunchMode::Headless => "AI 无头后台",
            LaunchMode::Stealth => "隐形后台",
            LaunchMode::Visible => "可见窗口",
        };
        self.log_activity(
            app,
            "success",
            format!("已打开窗口「{}」({mode_cn})", profile.config.name),
            format!("{} · PID {}", resolved.label, pid),
        );

        // Spawn process watcher + traffic stats emitter
        self.telemetry_wake.notify_one();
        if let Err(error) = self.spawn_process_watcher(child, session.clone(), app.cloned()) {
            self.close_profile(app, profile_id)?;
            return Err(error.into());
        }

        // Spawn persistent CDP session for Chromium engines (C++ native pass-through or fallback Stealth + pending cookies + live tabs)
        if let Some(port) = cdp_port {
            // A blank-page caller can immediately navigate over another connection.
            // Wait for document setup before advertising that tab as usable.
            let initial_blank = matches!(deferred_urls.as_slice(), [url] if url == "about:blank");
            let receipt = (initial_blank || (restoring && !deferred_urls.is_empty()))
                .then(|| std::sync::mpsc::sync_channel(1));
            let (tx, rx) = receipt.unzip();
            if let Err(error) = self.spawn_cdp_worker(
                port,
                launch_started,
                profile,
                resolved.is_fingerprint_patched,
                deferred_urls,
                restoring,
                tx,
                session,
                app.cloned(),
            ) {
                self.close_profile(app, profile_id)?;
                return Err(error.into());
            }
            if let Some(rx) = rx
                && !matches!(rx.recv_timeout(Duration::from_secs(22)), Ok(true))
            {
                if !restoring {
                    return Err("空白标签页初始化未完成，请关闭窗口后重试".into());
                }
                return Err(
                    "未确认所有标签页恢复成功，已保留休眠记录。请检查网络后关闭窗口再唤醒".into(),
                );
            }
        } else if let Some(wd_port) = webdriver_port {
            self.spawn_webdriver_worker(wd_port, launch_started, session, app.cloned());
        }

        Ok(view)
    }
}

#[cfg(test)]
thread_local! { pub(super) static FOCUS_CALLS:std::cell::Cell<usize>=const { std::cell::Cell::new(0) }; }

fn focus_existing_window(pid: u32) {
    #[cfg(test)]
    {
        let _ = pid;
        FOCUS_CALLS.with(|n| n.set(n.get() + 1));
    }
    #[cfg(not(test))]
    win32_layout::focus_process_window(pid);
}
