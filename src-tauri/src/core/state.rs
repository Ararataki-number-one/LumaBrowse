//! Central thread-safe `AppState` shared across Tauri commands, background watchers, and local Control API.
use crate::automation::control_api::{
    ApiAction, ApiRequest, ControlServer, generate_token, remove_runtime_file, write_runtime_file,
};
use crate::browser::{
    cdp, cookies,
    dashboard::{self, DashboardServerContext},
    engine_manager::{self, InstalledKernel},
    engines::{self, DetectedEngine, EngineKind, LaunchMode, LaunchSpec},
    env_audit, fingerprint_script, hibernation, memory, page_automation, rpa, screencast,
    snapshots, webdriver, win32_layout,
};
use crate::core::RecoverLock;
use crate::core::{
    model::{ActivityEntry, LiveSession, LiveWindow, NetworkRulesConfig, ProfileConfig, now},
    storage::Storage,
    vault::Result,
};
use crate::network::{
    address, probe,
    proxy_bridge::{BridgeSnapshot, HostRule, HttpMockRule, NetworkLogEntry, ProxyBridge, RuleSet},
};
use crate::plugins::{registry, transfers::TransferManager};
use crate::sync::SyncManager;
use crate::updater::UpdaterManager;
use serde::Serialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningSessionView {
    pub profile_id: u32,
    pub engine_family: String,
    pub engine_label: String,
    pub pid: u32,
    pub cdp_port: Option<u16>,
    pub webdriver_port: Option<u16>,
    pub bridge_port: Option<u16>,
    pub bridge: Option<BridgeSnapshot>,
    pub tabs_count: usize,
    pub started_at: u64,
    pub launch_ms: Option<u64>,
    pub launch_mode: LaunchMode,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRectView {
    pub profile_id: u32,
    pub pid: u32,
    pub hwnd: isize,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlApiStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub endpoint: String,
    pub has_token: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DpapiStatus {
    pub enabled: bool,
    pub encrypted_proxies: usize,
    pub encrypted_accounts: usize,
    pub encrypted_api_token: bool,
}

pub use super::context::LiveBrowser;
impl LiveBrowser {
    pub fn view(&self) -> RunningSessionView {
        let bridge_snap = self.bridge.as_ref().map(|b| b.snapshot());
        let tabs_count = self.tabs.lock().or_recover().len();
        let ms = self.launch_ms.load(Ordering::Acquire);
        let launch_mode = *self.launch_mode.lock().or_recover();
        RunningSessionView {
            profile_id: self.profile_id,
            engine_family: self.engine_family.clone(),
            engine_label: self.engine_label.clone(),
            pid: self.pid,
            cdp_port: self.cdp_port,
            webdriver_port: self.webdriver_port,
            bridge_port: self.bridge.as_ref().map(|b| b.port()),
            bridge: bridge_snap,
            tabs_count,
            started_at: self.started_at,
            launch_ms: (ms > 0).then_some(ms),
            launch_mode,
        }
    }
}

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

pub use super::context::AppState;
impl AppState {
    pub fn init(data_dir: PathBuf, exe_dir: PathBuf) -> Result<Arc<Self>> {
        let existing = data_dir.join("lumabrowse.redb").try_exists()?;
        // Kernel discovery does not depend on redb. Only seed a new library
        // after discovering the Chromium major version.
        let (storage, installed, library, detected_final) = thread::scope(|scope| -> Result<_> {
            let scan = thread::Builder::new()
                .name("kernel-discovery".into())
                .spawn_scoped(scope, || {
                    engine_manager::list_installed_with_shared(&data_dir)
                })?;
            let storage = Storage::open(&data_dir)?;
            let loaded = if existing {
                Some(storage.load_library()?)
            } else {
                None
            };
            let installed = scan.join().map_err(|_| "kernel discovery failed")?;
            let empty = BTreeMap::new();
            let (paths, active) = loaded
                .as_ref()
                .map(|lib| (&lib.prefs.engine_paths, &lib.prefs.active_kernels))
                .unwrap_or((&empty, &empty));
            let engines = engines::detect_engines(&exe_dir, paths, active, &installed);
            let library = match loaded {
                Some(lib) => lib,
                None => {
                    let major = engines
                        .iter()
                        .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
                        .map(|e| e.version.as_str());
                    storage.load_library_aligned(major)?
                }
            };
            Ok((storage, installed, library, engines))
        })?;
        let (recovery, corrupt_notice) = storage.load_live_session_checked();
        let mut boot_activities = Vec::new();
        let mut next_id = 1u64;
        if let Some(msg) = corrupt_notice {
            boot_activities.push(ActivityEntry {
                id: next_id,
                at: now(),
                level: "warn".into(),
                message: "已自动隔离损坏的会话恢复文件".into(),
                detail: msg,
            });
            next_id += 1;
        }
        for eng in &detected_final {
            if !eng.fallback_notice.is_empty() {
                boot_activities.push(ActivityEntry {
                    id: next_id,
                    at: now(),
                    level: "warn".into(),
                    message: "浏览器内核路径缺失，已平滑回退".into(),
                    detail: eng.fallback_notice.clone(),
                });
                next_id += 1;
            }
        }
        let unread_init = boot_activities.len() as u64;
        let workbench = registry::load_workbench_state(&data_dir);
        let state = Arc::new(Self {
            first_paint: Default::default(),
            telemetry_wake: Arc::default(),
            #[cfg(test)]
            commits: AtomicU64::new(0),
            writer: Mutex::new(()),
            preference_writer: tokio::sync::Mutex::new(()),
            preference_revision: AtomicU64::new(0),
            saved_preferences: AtomicU64::new(0),
            data_dir,
            exe_dir,
            storage: Mutex::new(storage),
            library: RwLock::new(library),
            sessions: Mutex::new(BTreeMap::new()),
            opening_profiles: Mutex::new(HashSet::new()),
            activities: Mutex::new(boot_activities),
            unread_activities: AtomicU64::new(unread_init),
            next_activity_id: AtomicU64::new(next_id),
            recovery: Mutex::new(recovery),
            control_server: Mutex::new(None),
            instance_ipc: Mutex::new(None),
            catalog_cache: Mutex::new(None),
            kernel_download_cancels: Mutex::new(BTreeMap::new()),
            installed_kernels_cache: Mutex::new(Some(installed)),
            engine_check: Mutex::new(Instant::now()),
            detected_engines_cache: Mutex::new(Some(detected_final)),
            workbench: RwLock::new(workbench),
            transfers: TransferManager::new(),
            ytdlp_install_cancel: Mutex::new(None),
            sync: Arc::new(SyncManager::new()),
            updater: Arc::new(UpdaterManager::new()),
            screencasts: screencast::ScreencastManager::new(),
            manager_hidden: AtomicBool::new(false),
            manager_focused: AtomicBool::new(true),
            focus_epoch: AtomicU64::new(0),
            force_quit: AtomicBool::new(false),
            keep_profiles_on_exit: AtomicBool::new(false),
        });
        state.sync.ai.init(&state);
        state.sync.auto_cloud.init(&state);
        Ok(state)
    }

    pub fn persist_workbench(&self) -> Result<()> {
        let wb = self.workbench.read().or_recover();
        registry::save_workbench_state(&self.data_dir, &wb)?;
        self.sync.auto_cloud.board_changed(&wb);
        Ok(())
    }

    pub fn sample_memory(&self) -> memory::MemoryTelemetrySnapshot {
        let roots: Vec<(u32, u32)> = self
            .sessions
            .lock()
            .or_recover()
            .values()
            .map(|s| (s.profile_id, s.pid))
            .collect();
        memory::sample_memory_telemetry(&roots)
    }

    pub(crate) fn start_telemetry(self: &Arc<Self>, app: AppHandle) {
        #[derive(Serialize, Clone)]
        #[serde(rename_all = "camelCase")]
        struct Sample {
            profile_id: u32,
            snapshot: BridgeSnapshot,
            tick: u64,
        }
        let owner = Arc::downgrade(self);
        let wake = self.telemetry_wake.clone();
        tauri::async_runtime::spawn(async move {
            let mut tick = 0u64;
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let Some(state) = owner.upgrade() else { break };
                tick = tick.wrapping_add(1);
                let (roots, bridges) = {
                    let sessions = state.sessions.lock().or_recover();
                    let roots: Vec<(u32, u32)> =
                        sessions.values().map(|s| (s.profile_id, s.pid)).collect();
                    let bridges: Vec<(u32, Arc<ProxyBridge>)> = sessions
                        .values()
                        .filter_map(|s| Some((s.profile_id, s.bridge.clone()?)))
                        .collect();
                    (roots, bridges)
                };
                if !roots.is_empty() {
                    if !bridges.is_empty() {
                        let batch: Vec<_> = bridges
                            .into_iter()
                            .map(|(profile_id, bridge)| Sample {
                                profile_id,
                                snapshot: bridge.snapshot(),
                                tick,
                            })
                            .collect();
                        let _ = app.emit("proxy-traffic-batch", batch);
                    }
                    // Sample Win32 process-tree memory every 2s while manager is focused, or every
                    // 10s when unfocused (0 wakeups while minimized/hidden in tray).
                    let hidden_mgr = state.manager_hidden.load(Ordering::Acquire);
                    let focused_mgr = state.manager_focused.load(Ordering::Acquire);
                    let should_sample = !hidden_mgr
                        && ((focused_mgr && tick.is_multiple_of(2))
                            || (!focused_mgr && tick.is_multiple_of(10)));
                    let should_check_hibernate =
                        !win32_layout::background_test_mode() && tick.is_multiple_of(30);
                    // Zero-disruption AI background Auto-Slimmer every 60s (in eco/ultra):
                    // gently runs CDP V8/Blink GC + Win32 working-set trim on all non-foreground
                    // browsers (Headless / Stealth / background Visible) so long-running AI sessions
                    // never balloon in RAM while active user windows stay 100% untouched & silky.
                    let should_auto_trim =
                        !win32_layout::background_test_mode() && tick.is_multiple_of(60);
                    if should_auto_trim {
                        let perf_mode = state
                            .library
                            .read()
                            .or_recover()
                            .prefs
                            .browser_performance_mode
                            .clone();
                        if perf_mode != "balanced" {
                            let st_trim = state.clone();
                            let bg_mgr = hidden_mgr || !focused_mgr;
                            let _ = tokio::task::spawn_blocking(move || {
                                let fg_pid = win32_layout::foreground_window_pid();
                                let candidates: Vec<(u32, u32, Option<u16>, LaunchMode)> = {
                                    let sessions = st_trim.sessions.lock().or_recover();
                                    sessions
                                        .values()
                                        .map(|s| {
                                            (
                                                s.profile_id,
                                                s.pid,
                                                s.cdp_port,
                                                *s.launch_mode.lock().or_recover(),
                                            )
                                        })
                                        .collect()
                                };
                                let mut bg_roots = Vec::new();
                                let mut cdp_ports = Vec::new();
                                for (id, pid, cdp_port, mode) in candidates {
                                    let is_bg = mode != LaunchMode::Visible
                                        || !memory::pid_in_process_tree(pid, fg_pid);
                                    if is_bg {
                                        bg_roots.push((id, pid));
                                        if let Some(port) = cdp_port {
                                            cdp_ports.push(port);
                                        }
                                        if mode != LaunchMode::Visible {
                                            let _ = memory::set_process_tree_eco_qos(pid, true);
                                        }
                                    }
                                }
                                // Non-blocking V8/Blink GC across background AI browsers (zero DOM/login loss)
                                thread::scope(|scope| {
                                    for port in cdp_ports {
                                        scope.spawn(move || {
                                            let _ = cdp::purge_browser_memory(port);
                                        });
                                    }
                                });
                                if !bg_roots.is_empty() || bg_mgr {
                                    let _ = memory::trim_process_trees(&bg_roots, bg_mgr);
                                }
                            })
                            .await;
                        }
                    }
                    if (should_sample || should_check_hibernate)
                        && let Ok(mem) = tokio::task::spawn_blocking(move || {
                            memory::sample_memory_telemetry(&roots)
                        })
                        .await
                    {
                        if should_sample {
                            let _ = app.emit("memory-telemetry", &mem);
                        }
                        if should_check_hibernate {
                            let (auto_hib, ram_limit, idle_mins) = {
                                let lib = state.library.read().or_recover();
                                (
                                    lib.prefs.auto_hibernate_enabled,
                                    lib.prefs.auto_hibernate_ram_percent,
                                    lib.prefs.auto_hibernate_idle_mins,
                                )
                            };
                            if auto_hib && mem.system_used_percent >= ram_limit {
                                let idle_cutoff = now().saturating_sub(u64::from(idle_mins) * 60);
                                let candidate = {
                                    let sessions = state.sessions.lock().or_recover();
                                    mem.profiles
                                        .iter()
                                        .filter(|p| {
                                            sessions
                                                .get(&p.profile_id)
                                                .is_some_and(|s| s.started_at <= idle_cutoff)
                                        })
                                        .max_by_key(|p| p.private_bytes)
                                        .map(|p| p.profile_id)
                                };
                                if let Some(target_pid) = candidate {
                                    let st_hib = state.clone();
                                    let app_hib = app.clone();
                                    let _ = tokio::task::spawn_blocking(move || {
                                        let _ = st_hib.hibernate_profile(
                                            Some(&app_hib),
                                            target_pid,
                                            "auto-ram-guard",
                                        );
                                    })
                                    .await;
                                }
                            }
                        }
                    }
                } else {
                    // Notify retains a permit if a profile opens between the scan and await.
                    drop(state);
                    wake.notified().await;
                }
            }
        });
    }
    pub fn has_running_family(&self, family: &str) -> bool {
        let fam = crate::core::model::normalize_runtime(family);
        self.sessions
            .lock()
            .or_recover()
            .values()
            .any(|s| s.engine_family.eq_ignore_ascii_case(&fam))
    }

    pub fn inspect_kernels_health(
        &self,
        catalog: &[engine_manager::CatalogKernel],
    ) -> engine_manager::KernelMaintenanceReport {
        let active = self
            .library
            .read()
            .or_recover()
            .prefs
            .active_kernels
            .clone();
        engine_manager::inspect_kernels_health(&self.data_dir, &active, catalog)
    }

    pub fn repair_kernel_storage(
        &self,
        app: Option<&AppHandle>,
    ) -> Result<engine_manager::KernelStorageRepairReport> {
        let skip_staging = !self.kernel_download_cancels.lock().or_recover().is_empty();
        let mut active = self
            .library
            .read()
            .or_recover()
            .prefs
            .active_kernels
            .clone();
        let report =
            engine_manager::repair_kernel_storage(&self.data_dir, &mut active, skip_staging)?;
        if !report.cleared_active_families.is_empty() {
            {
                let mut lib = self.library.write().or_recover();
                lib.prefs.active_kernels = active;
            }
            let _ = self.persist();
        }
        self.invalidate_engine_cache();
        self.emit_state_changed(app, "repair_kernel_storage");
        let catalog = self
            .catalog_cache
            .lock()
            .or_recover()
            .as_ref()
            .map(|(_, c)| c.clone())
            .unwrap_or_else(engine_manager::builtin_catalog);
        let health = self.inspect_kernels_health(&catalog);
        if let Some(handle) = app {
            let _ = handle.emit("kernel-maintenance-updated", &health);
        }
        self.log_activity(
            app,
            "success",
            "已完成内核存储体检与异常修复",
            format!(
                "清理临时残留 {} 项 / 剔除损坏清单 {} 项 / 释放 {} B",
                report.removed_orphan_entries,
                report.pruned_manifest_entries,
                report.reclaimed_bytes
            ),
        );
        Ok(report)
    }

    pub async fn run_kernel_maintenance_cycle(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        allow_auto_pull_servo: bool,
    ) -> Result<engine_manager::KernelMaintenanceReport> {
        let catalog = engine_manager::fetch_catalog_live().await;
        *self.catalog_cache.lock().or_recover() = Some((now(), catalog.clone()));
        {
            let mut lib = self.library.write().or_recover();
            lib.prefs.last_kernel_check_at = now();
        }
        let _ = self.persist();

        let mut report = self.inspect_kernels_health(&catalog);

        // Automatically reclaim stale orphan temp debris if no download is active
        if report.orphan_temp_count > 0
            && self.kernel_download_cancels.lock().or_recover().is_empty()
        {
            let _ = self.repair_kernel_storage(app);
            report = self.inspect_kernels_health(&catalog);
        }

        // Optional scheduled auto-pull for Servo (Rust) when an older Servo is installed and idle
        if allow_auto_pull_servo
            && !self.has_running_family("servo")
            && let Some(servo_item) = report
                .items
                .iter()
                .find(|i| i.family == "servo" && (i.update_available || !i.healthy))
            && let Some(latest_id) = servo_item.latest_catalog_id.as_deref()
            && let Some(target_cat) = catalog.iter().find(|c| c.id == latest_id).cloned()
        {
            let cancel = Arc::new(AtomicBool::new(false));
            let app_clone = app.cloned();
            let kid = target_cat.id.clone();
            let pulled = engine_manager::replace_or_install_from_url_async(
                &self.data_dir,
                &target_cat,
                cancel,
                move |prog| {
                    if let Some(ref handle) = app_clone {
                        let _ = handle.emit(
                            "kernel-download-progress",
                            json!({
                                "kernelId": kid,
                                "percent": prog.percent,
                                "stage": prog.stage,
                                "downloadedBytes": prog.downloaded_bytes,
                                "totalBytes": prog.total_bytes,
                                "speedBytesPerSec": prog.speed_bytes_per_sec,
                                "etaSeconds": prog.eta_seconds,
                                "cancelled": false,
                                "done": prog.percent >= 100,
                            }),
                        );
                    }
                },
            )
            .await;
            if let Ok(installed) = pulled {
                {
                    let mut lib = self.library.write().or_recover();
                    lib.prefs
                        .active_kernels
                        .insert("servo".into(), installed.id.clone());
                }
                let _ = self.persist();
                self.invalidate_engine_cache();
                self.emit_state_changed(app, "auto_pull_servo");
                self.log_activity(
                    app,
                    "success",
                    format!("已定时自动拉取并切换 Servo (Rust) v{}", installed.version),
                    "SHA-256 校验通过",
                );
                report = self.inspect_kernels_health(&catalog);
            }
        }

        if let Some(handle) = app {
            let _ = handle.emit("kernel-maintenance-updated", &report);
        }
        if report.broken_count > 0 {
            self.log_activity(
                app,
                "warn",
                format!("内核巡检发现 {} 个损坏内核需维修", report.broken_count),
                "请前往内核中心执行一键重装维修",
            );
        } else if report.updates_available > 0 {
            self.log_activity(
                app,
                "info",
                format!(
                    "内核巡检发现 {} 个上游新版本可更新",
                    report.updates_available
                ),
                "可在内核中心一键拉取升级",
            );
        }
        Ok(report)
    }

    pub(crate) fn start_kernel_maintenance(self: &Arc<Self>, app: AppHandle) {
        if win32_layout::background_test_mode() {
            return;
        }
        let owner = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(45)).await;
            loop {
                let Some(state) = owner.upgrade() else { break };
                if state.force_quit.load(Ordering::SeqCst) {
                    break;
                }
                let (enabled, interval_hours, auto_pull_servo, last_check) = {
                    let lib = state.library.read().or_recover();
                    (
                        lib.prefs.kernel_auto_check_updates,
                        lib.prefs.kernel_update_interval_hours.clamp(1, 720),
                        lib.prefs.kernel_auto_pull_servo,
                        lib.prefs.last_kernel_check_at,
                    )
                };
                let interval_secs = u64::from(interval_hours) * 3600;
                if enabled && now().saturating_sub(last_check) >= interval_secs {
                    let _ = state
                        .run_kernel_maintenance_cycle(Some(&app), auto_pull_servo)
                        .await;
                }
                drop(state);
                tokio::time::sleep(Duration::from_secs(1800)).await;
            }
        });
    }

    pub fn invalidate_engine_cache(&self) {
        *self.installed_kernels_cache.lock().or_recover() = None;
        *self.detected_engines_cache.lock().or_recover() = None;
    }

    pub fn persist(&self) -> Result<()> {
        // Serialize writers before taking the library read lock. Reserve the
        // storage lock in the same order as cloud restore, then release the
        // library before redb commit, sync_all and replacement.
        let _writer = self
            .writer
            .lock()
            .map_err(|_| "storage writer unavailable")?;
        let generation = self.preference_revision.load(Ordering::Acquire);
        let lib = self.library.read().map_err(|_| "library unavailable")?;
        let prepared = Storage::prepare(&lib)?;
        let storage = self.storage.lock().map_err(|_| "storage unavailable")?;
        drop(lib);
        storage.commit(prepared)?;
        #[cfg(test)]
        self.commits.fetch_add(1, Ordering::Relaxed);
        drop(storage);
        self.saved_preferences.store(generation, Ordering::Release);
        self.sync
            .auto_cloud
            .library_changed(&self.library.read().or_recover());
        Ok(())
    }

    // Each waiter acknowledges only after a snapshot covering its revision.
    pub async fn persist_preferences(self: &Arc<Self>) -> Result<()> {
        let ticket = self.preference_revision.fetch_add(1, Ordering::AcqRel) + 1;
        tokio::time::sleep(Duration::from_millis(120)).await;
        let _batch = self.preference_writer.lock().await;
        if self.saved_preferences.load(Ordering::Acquire) < ticket {
            let state = self.clone();
            tokio::task::spawn_blocking(move || state.persist()).await??;
        }
        Ok(())
    }

    pub fn log_activity(
        &self,
        app: Option<&AppHandle>,
        level: &str,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) {
        let entry = self.record_activity(level, message, detail);
        if let Some(handle) = app {
            let _ = handle.emit("activity-logged", &entry);
        }
    }

    pub fn log_activity_with_emitter(
        &self,
        emitter: Option<&crate::sync::emitter::SyncEventEmitter>,
        level: &str,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) {
        let entry = self.record_activity(level, message, detail);
        if let Some(emit) = emitter
            && let Ok(val) = serde_json::to_value(&entry)
        {
            emit("activity-logged", val);
        }
    }

    fn record_activity(
        &self,
        level: &str,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) -> ActivityEntry {
        let entry = ActivityEntry {
            id: self.next_activity_id.fetch_add(1, Ordering::Relaxed),
            at: now(),
            level: level.into(),
            message: message.into(),
            detail: detail.into(),
        };
        {
            let mut list = self.activities.lock().or_recover();
            list.insert(0, entry.clone());
            if list.len() > 200 {
                list.truncate(200);
            }
        }
        self.unread_activities.fetch_add(1, Ordering::Relaxed);
        entry
    }

    pub fn emit_state_changed(&self, app: Option<&AppHandle>, reason: &str) {
        if let Some(handle) = app {
            let _ = handle.emit("state-changed", json!({ "reason": reason }));
        }
    }

    pub fn running_ids(&self) -> HashSet<u32> {
        self.sessions.lock().or_recover().keys().copied().collect()
    }

    pub fn running_views(&self) -> Vec<RunningSessionView> {
        self.sessions
            .lock()
            .or_recover()
            .values()
            .map(|s| s.view())
            .collect()
    }

    pub fn installed_kernels(&self) -> Vec<InstalledKernel> {
        let mut guard = self.installed_kernels_cache.lock().or_recover();
        if let Some(ref cached) = *guard {
            return cached.clone();
        }
        let fresh = engine_manager::list_installed_with_shared(&self.data_dir);
        *guard = Some(fresh.clone());
        fresh
    }

    pub fn detected_engines(&self) -> Vec<DetectedEngine> {
        // Recheck stale paths on the next real request, including after a long
        // idle period. Do filesystem probes without holding either cache lock.
        let cached = self.detected_engines_cache.lock().or_recover().clone();
        if let Some(engines) = cached {
            let due = {
                let mut last = self.engine_check.lock().or_recover();
                if last.elapsed() < Duration::from_secs(30) {
                    false
                } else {
                    *last = Instant::now();
                    true
                }
            };
            if !due
                || !engines.iter().any(|e| {
                    e.available && !Path::new(&e.path).is_file()
                        || !e.custom_path.is_empty()
                            && !e.fallback_notice.is_empty()
                            && Path::new(&e.custom_path).is_file()
                })
            {
                return engines;
            }
            self.invalidate_engine_cache();
        }
        let (paths, active) = {
            let lib = self.library.read().or_recover();
            (
                lib.prefs.engine_paths.clone(),
                lib.prefs.active_kernels.clone(),
            )
        };
        let installed = self.installed_kernels();
        let fresh = engines::detect_engines(&self.exe_dir, &paths, &active, &installed);
        *self.detected_engines_cache.lock().or_recover() = Some(fresh.clone());
        fresh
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

    pub fn dpapi_status(&self) -> DpapiStatus {
        let lib = self.library.read().or_recover();
        DpapiStatus {
            enabled: true,
            encrypted_proxies: lib.encrypted_proxy_count(),
            encrypted_accounts: lib.encrypted_account_count(),
            encrypted_api_token: !lib.prefs.api_token.is_empty(),
        }
    }

    pub fn control_api_status(&self) -> ControlApiStatus {
        let lib = self.library.read().or_recover();
        let srv = self.control_server.lock().or_recover();
        let running = srv.is_some();
        let port = srv.as_ref().map(|s| s.port()).unwrap_or(lib.prefs.api_port);
        ControlApiStatus {
            enabled: lib.prefs.api_enabled,
            running,
            port,
            endpoint: format!("http://127.0.0.1:{port}/api/v1"),
            has_token: !lib.prefs.api_token.is_empty(),
        }
    }

    fn save_live_recovery_snapshot(&self) {
        let lib = self.library.read().or_recover();
        let sessions = self.sessions.lock().or_recover();
        let windows: Vec<LiveWindow> = sessions
            .values()
            .filter_map(|s| {
                let name = lib.get(s.profile_id).ok()?.config.name.clone();
                let tabs: Vec<String> = s
                    .tabs
                    .lock()
                    .or_recover()
                    .iter()
                    .map(|t| t.url.clone())
                    .filter(|u| {
                        !u.is_empty() && u != "about:blank" && !dashboard::is_dashboard_url(u)
                    })
                    .collect();
                Some(LiveWindow {
                    id: s.profile_id,
                    name,
                    tabs,
                    active: 0,
                })
            })
            .collect();
        let _ = self
            .storage
            .lock()
            .or_recover()
            .save_live_session(&LiveSession { at: now(), windows });
    }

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
        let launch_started = Instant::now();
        // Per-profile RAII concurrency guard: prevents duplicate SingletonLock races & orphan bridges
        let _opening_guard = {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                if let Some(existing) = self.sessions.lock().or_recover().get(&profile_id).cloned()
                {
                    let cur_mode = *existing.launch_mode.lock().or_recover();
                    if cur_mode == LaunchMode::Visible && launch_mode == LaunchMode::Visible {
                        win32_layout::focus_process_window(existing.pid);
                    }
                    return Ok(existing.view());
                }
                if self.opening_profiles.lock().or_recover().insert(profile_id) {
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
        if let Some(existing) = self.sessions.lock().or_recover().get(&profile_id).cloned() {
            let cur_mode = *existing.launch_mode.lock().or_recover();
            if cur_mode == LaunchMode::Visible && launch_mode == LaunchMode::Visible {
                win32_layout::focus_process_window(existing.pid);
            }
            return Ok(existing.view());
        }

        let (
            mut profile,
            active_kernels,
            ext_paths,
            dark,
            check_proxy_before_open,
            show_startup_dashboard,
            matched_route,
        ) = {
            let lib = self.library.read().or_recover();
            let p = lib.get(profile_id)?.clone();
            if p.archived {
                return Err("回收站中的窗口无法打开，请先恢复".into());
            }
            let mut ext_paths: Vec<String> = p.config.extensions.clone();
            for eid in &p.config.extension_ids {
                if let Some(ext) = lib.extensions.iter().find(|e| &e.id == eid)
                    && Path::new(&ext.path).is_dir()
                    && !ext_paths.contains(&ext.path)
                {
                    ext_paths.push(ext.path.clone());
                }
            }
            let dark = p.config.theme == "dark"
                || (p.config.theme == "system" && lib.prefs.theme == "dark");
            let p_disp = address::proxy_display(&p.config.proxy);
            let matched_route = if p.config.proxy.is_empty() {
                None
            } else {
                lib.routes
                    .iter()
                    .find(|r| {
                        r.address == p.config.proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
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

        // Pre-open proxy reachability gate BEFORE creating ProxyBridge or spawning Chromium (zero resource leak)
        if check_proxy_before_open
            && !profile.config.proxy.is_empty()
            && let Err(err) = check_proxy_tcp_reachable(&profile.config.proxy)
        {
            let err_msg = err.to_string();
            let target_disp = address::proxy_display(&profile.config.proxy);
            {
                let mut lib = self.library.write().or_recover();
                let mut touched = false;
                for r in &mut lib.routes {
                    if r.address == profile.config.proxy
                        || address::proxy_display(&r.address) == target_disp
                    {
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
            let detected_for_dash = self.detected_engines();
            let dash_audit = env_audit::audit_profile_config(
                &profile.config,
                matched_route.as_ref(),
                &detected_for_dash,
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

        let profile_dir = self.data_dir.join("sessions").join(profile_id.to_string());
        std::fs::create_dir_all(&profile_dir)?;

        let startup_urls = match override_urls {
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

        let (child, control) = engines::spawn_engine(&profile, &spec)?;
        let pid = child.id();
        if matches!(launch_mode, LaunchMode::Headless | LaunchMode::Stealth)
            && performance_mode != "balanced"
        {
            let _ = thread::Builder::new()
                .name(format!("eco-qos-{profile_id}"))
                .spawn(move || {
                    thread::sleep(Duration::from_millis(900));
                    let _ = memory::set_process_tree_eco_qos(pid, true);
                });
        }
        let alive = Arc::new(AtomicBool::new(true));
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
            self.sessions
                .lock()
                .or_recover()
                .insert(profile_id, session.clone());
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
        self.spawn_process_watcher(child, session.clone(), app.cloned());

        // Spawn persistent CDP session for Chromium engines (C++ native pass-through or fallback Stealth + pending cookies + live tabs)
        if let Some(port) = cdp_port {
            self.spawn_cdp_worker(
                port,
                launch_started,
                profile,
                resolved.is_fingerprint_patched,
                session,
                app.cloned(),
            );
        } else if let Some(wd_port) = webdriver_port {
            self.spawn_webdriver_worker(wd_port, launch_started, session, app.cloned());
        }

        Ok(view)
    }

    pub fn rules_from_config(cfg: &NetworkRulesConfig) -> RuleSet {
        RuleSet {
            enabled: cfg.enabled,
            block_trackers: cfg.block_trackers,
            block_domains: cfg.block_domains.clone(),
            hosts: cfg
                .hosts
                .iter()
                .map(|h| HostRule {
                    host: h.host.clone(),
                    target: h.target.clone(),
                    enabled: h.enabled,
                })
                .collect(),
            mocks: cfg
                .mocks
                .iter()
                .map(|m| HttpMockRule {
                    url_pattern: m.url_pattern.clone(),
                    status: m.status,
                    content_type: m.content_type.clone(),
                    body: m.body.clone(),
                    enabled: m.enabled,
                })
                .collect(),
            capture_requests: cfg.capture_requests,
        }
    }

    pub fn update_profile_network_rules(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        mut rules: NetworkRulesConfig,
    ) -> Result<NetworkRulesConfig> {
        rules.normalize()?;
        {
            let mut lib = self.library.write().or_recover();
            let p = lib.get_mut(profile_id)?;
            p.config.network_rules = rules.clone();
            p.modified = now();
            p.bump_sync_revision();
        }
        self.persist()?;
        if let Some(sess) = self.sessions.lock().or_recover().get(&profile_id).cloned()
            && let Some(ref bridge) = sess.bridge
        {
            bridge.set_rules(Self::rules_from_config(&rules));
        }
        self.emit_state_changed(app, "update_network_rules");
        Ok(rules)
    }

    pub fn profile_network_logs(&self, profile_id: u32) -> Vec<NetworkLogEntry> {
        self.sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|s| s.bridge.as_ref().map(|b| b.network_logs()))
            .unwrap_or_default()
    }

    pub fn clear_profile_network_logs(&self, profile_id: u32) -> bool {
        if let Some(sess) = self.sessions.lock().or_recover().get(&profile_id).cloned()
            && let Some(ref bridge) = sess.bridge
        {
            bridge.clear_network_logs();
            return true;
        }
        false
    }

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

    pub fn audit_profile_environment(
        &self,
        profile_id: Option<u32>,
        config_override: Option<ProfileConfig>,
        run_live_check: bool,
    ) -> Result<env_audit::EnvironmentAuditReport> {
        let (cfg, linked_route) = {
            let lib = self.library.read().or_recover();
            let cfg = match (config_override, profile_id) {
                (Some(c), _) => c,
                (None, Some(id)) => lib.get(id)?.config.clone(),
                (None, None) => return Err("请提供 profileId 或 config".into()),
            };
            let p_disp = address::proxy_display(&cfg.proxy);
            let route = if cfg.proxy.is_empty() {
                None
            } else {
                lib.routes
                    .iter()
                    .find(|r| {
                        r.address == cfg.proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
                    .cloned()
            };
            (cfg, route)
        };
        let detected = self.detected_engines();
        let live_probe = if run_live_check
            && let Some(pid) = profile_id
            && let Ok(backend) = self.resolve_page_backend(pid)
        {
            page_automation::probe_live_fingerprint(&backend).ok()
        } else {
            None
        };
        Ok(env_audit::audit_profile_config(
            &cfg,
            linked_route.as_ref(),
            &detected,
            live_probe.as_ref(),
        ))
    }

    pub fn fix_profile_environment(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
    ) -> Result<env_audit::EnvironmentAuditReport> {
        let detected = self.detected_engines();
        let (fixed_count, report) = {
            let mut lib = self.library.write().or_recover();
            let p_proxy = lib.get(profile_id)?.config.proxy.clone();
            let p_disp = address::proxy_display(&p_proxy);
            let linked_route = if p_proxy.is_empty() {
                None
            } else {
                lib.routes
                    .iter()
                    .find(|r| {
                        r.address == p_proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
                    .cloned()
            };
            let p = lib.get_mut(profile_id)?;
            let count =
                env_audit::auto_fix_profile_config(&mut p.config, linked_route.as_ref(), &detected);
            if count > 0 {
                p.modified = now();
                p.bump_sync_revision();
            }
            let rep =
                env_audit::audit_profile_config(&p.config, linked_route.as_ref(), &detected, None);
            (count, rep)
        };
        if fixed_count > 0 {
            self.persist()?;
            self.emit_state_changed(app, "fix_profile_environment");
            self.log_activity(
                app,
                "success",
                format!("已自动修复窗口 #{profile_id} 共 {fixed_count} 项防关联冲突"),
                format!("修复后综合评分 {}/100 ({})", report.score, report.grade),
            );
        }
        Ok(report)
    }

    fn spawn_webdriver_worker(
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
                    thread::sleep(Duration::from_millis(180));
                }
                let Some(session_id) = sid else {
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
                        if sig != last_sig {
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
                    thread::sleep(Duration::from_millis(1200));
                }
            });
    }

    fn spawn_process_watcher(
        self: &Arc<Self>,
        mut child: win32_layout::BrowserProcess,
        session: Arc<LiveBrowser>,
        app: Option<AppHandle>,
    ) {
        let state = self.clone();
        let _ = thread::Builder::new()
            .name(format!("watch-{}", session.profile_id))
            .spawn(move || {
                loop {
                    if !session.alive.load(Ordering::Acquire) {
                        break;
                    }
                    match child.try_wait() {
                        Ok(Some(_)) | Err(_) => break,
                        Ok(None) => {}
                    }
                    thread::sleep(Duration::from_millis(250));
                }
                session.alive.store(false, Ordering::Release);
                if let Some(ref b) = session.bridge {
                    b.shutdown();
                }
                let removed = state
                    .sessions
                    .lock()
                    .or_recover()
                    .remove(&session.profile_id)
                    .is_some();
                if removed {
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
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_cdp_worker(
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

    pub fn switch_profile_mode(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        target_mode: LaunchMode,
    ) -> Result<RunningSessionView> {
        let session = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无法切换显示模式")?;
        let current_mode = *session.launch_mode.lock().or_recover();
        if current_mode == target_mode {
            if target_mode == LaunchMode::Visible {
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
                    let mut ok = win32_layout::show_process_windows_visible(session.pid);
                    if !ok {
                        win32_layout::wait_for_process_windows(&[session.pid], 1200);
                        ok = win32_layout::show_process_windows_visible(session.pid);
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
        let view = self.open_profile_with_mode(
            app,
            profile_id,
            target_mode,
            if preserved_urls.is_empty() {
                None
            } else {
                Some(preserved_urls)
            },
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

    pub fn hibernate_profile(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        reason: &str,
    ) -> Result<hibernation::HibernatedProfile> {
        let session = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无需休眠")?;
        let profile_name = self
            .library
            .read()
            .or_recover()
            .get(profile_id)
            .map(|p| p.config.name.clone())
            .unwrap_or_else(|_| format!("窗口 #{profile_id}"));
        let launch_mode = *session.launch_mode.lock().or_recover();
        let mem = memory::sample_memory_telemetry(&[(profile_id, session.pid)]);
        let freed_memory_bytes = mem.profiles.first().map(|p| p.private_bytes).unwrap_or(0);

        let mut urls: Vec<String> = Vec::new();
        match self.resolve_page_backend(profile_id) {
            Ok(page_automation::PageBackend::Cdp(port)) => {
                let list = cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
                    .unwrap_or_else(|_| session.tabs.lock().or_recover().clone());
                for t in list {
                    let u = t.url.trim();
                    if !u.is_empty()
                        && u != "about:blank"
                        && cdp::is_user_visible_tab_url(u)
                        && !dashboard::is_dashboard_url(u)
                        && !urls.iter().any(|x| x == u)
                    {
                        urls.push(u.to_owned());
                    }
                }
            }
            Ok(page_automation::PageBackend::WebDriver { port, session_id }) => {
                let list = webdriver::list_tabs(port, &session_id, Duration::from_secs(2))
                    .unwrap_or_else(|_| session.tabs.lock().or_recover().clone());
                for t in list {
                    let u = t.url.trim();
                    if !u.is_empty() && u != "about:blank" && !urls.iter().any(|x| x == u) {
                        urls.push(u.to_owned());
                    }
                }
            }
            Err(_) => {}
        }

        self.close_profile(app, profile_id)?;
        let entry = hibernation::HibernatedProfile {
            profile_id,
            profile_name: profile_name.clone(),
            hibernated_at: now(),
            urls,
            launch_mode,
            freed_memory_bytes,
            reason: reason.to_owned(),
        };
        let list = hibernation::upsert_hibernated(&self.data_dir, entry.clone())?;
        if let Some(handle) = app {
            let _ = handle.emit("hibernated-updated", &list);
        }
        let mb = (freed_memory_bytes as f64) / (1024.0 * 1024.0);
        self.log_activity(
            app,
            "success",
            format!("已休眠窗口「{profile_name}」并释放 {mb:.0} MB 内存"),
            format!(
                "已保存 {} 个网页标签，点击唤醒可一键秒恢复",
                entry.urls.len()
            ),
        );
        Ok(entry)
    }

    pub fn wake_hibernated_profile(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        mode_override: Option<LaunchMode>,
    ) -> Result<RunningSessionView> {
        let saved = hibernation::take_hibernated(&self.data_dir, profile_id)?;
        if let Some(handle) = app {
            let _ = handle.emit(
                "hibernated-updated",
                hibernation::load_hibernated(&self.data_dir),
            );
        }
        let (mode, urls) = match saved {
            Some(entry) => (
                mode_override.unwrap_or(entry.launch_mode),
                if entry.urls.is_empty() {
                    None
                } else {
                    Some(entry.urls)
                },
            ),
            None => (mode_override.unwrap_or(LaunchMode::Visible), None),
        };
        self.open_profile_with_mode(app, profile_id, mode, urls)
    }

    pub fn close_profile(&self, app: Option<&AppHandle>, profile_id: u32) -> Result<()> {
        self.screencasts.stop(profile_id);
        let session = self.sessions.lock().or_recover().remove(&profile_id);
        let Some(session) = session else {
            return Ok(());
        };
        session.alive.store(false, Ordering::Release);
        if let Some(ref mut ctrl) = *session.control.lock().or_recover() {
            ctrl.close();
        }
        if let Some(port) = session.cdp_port {
            let _ = cdp::close_browser(port);
        }
        if let Some(wd_port) = session.webdriver_port
            && let Some(sid) = session.webdriver_session.lock().or_recover().take()
        {
            let _ = webdriver::delete_session(wd_port, &sid);
        }
        win32_layout::close_process_windows(session.pid);
        win32_layout::wait_or_terminate_pid(session.pid, 2500);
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
        let _ = self.storage.lock().or_recover().clear_live_session();
        count
    }

    pub fn hot_swap_proxy(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        proxy_str: &str,
    ) -> Result<BridgeSnapshot> {
        let session = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无法热切代理")?;
        let bridge = session
            .bridge
            .as_ref()
            .ok_or("该窗口未启用本地代理桥，无法运行中热切")?;
        bridge.set_upstream(proxy_str)?;
        {
            let mut lib = self.library.write().or_recover();
            if let Ok(p) = lib.get_mut(profile_id) {
                p.config.proxy = proxy_str.to_owned();
                p.bump_sync_revision();
            }
        }
        let _ = self.persist();
        let snap = bridge.snapshot();
        if let Some(handle) = app {
            let _ = handle.emit(
                "proxy-traffic",
                json!({ "profileId": profile_id, "snapshot": &snap }),
            );
        }
        self.emit_state_changed(app, "hot_swap_proxy");
        self.log_activity(
            app,
            "success",
            format!("窗口 #{profile_id} 已热切代理"),
            if snap.target.is_empty() {
                "直连模式".into()
            } else {
                snap.target.clone()
            },
        );
        Ok(snap)
    }

    pub fn start_or_stop_control_api(
        self: &Arc<Self>,
        app: Option<AppHandle>,
        enabled: bool,
        port_override: Option<u16>,
    ) -> Result<ControlApiStatus> {
        let (port, token) = {
            let mut lib = self.library.write().or_recover();
            lib.prefs.api_enabled = enabled;
            if let Some(p) = port_override {
                if p < 1024 {
                    return Err("API 端口范围为 1024～65535".into());
                }
                lib.prefs.api_port = p;
            }
            if enabled && lib.prefs.api_token.is_empty() {
                lib.prefs.api_token = generate_token()?;
            }
            (lib.prefs.api_port, lib.prefs.api_token.clone())
        };
        self.persist()?;

        // Stop existing server first
        if let Some(old) = self.control_server.lock().or_recover().take() {
            old.shutdown();
            remove_runtime_file(&self.data_dir);
        }

        if enabled {
            let state = self.clone();
            let app_clone = app.clone();
            let server = ControlServer::start(port, token.clone(), move |req| {
                state.dispatch_api_request(app_clone.as_ref(), req);
            })?;
            let actual_port = server.port();
            write_runtime_file(&self.data_dir, actual_port, &token)?;
            *self.control_server.lock().or_recover() = Some(server);
            self.log_activity(
                app.as_ref(),
                "success",
                "本地控制 API 已启动",
                format!("http://127.0.0.1:{actual_port}/api/v1"),
            );
        } else {
            self.log_activity(app.as_ref(), "info", "本地控制 API 已关闭", "");
        }
        Ok(self.control_api_status())
    }

    pub fn rotate_control_api_token(&self, app: Option<&AppHandle>) -> Result<ControlApiStatus> {
        let new_token = generate_token()?;
        {
            let mut lib = self.library.write().or_recover();
            lib.prefs.api_token = new_token.clone();
        }
        self.persist()?;
        if let Some(ref srv) = *self.control_server.lock().or_recover() {
            srv.set_token(new_token.clone())?;
            write_runtime_file(&self.data_dir, srv.port(), &new_token)?;
        }
        self.log_activity(app, "info", "已轮换本地 API Token", "");
        Ok(self.control_api_status())
    }

    fn dispatch_api_request(self: &Arc<Self>, app: Option<&AppHandle>, req: ApiRequest) {
        let resp = match req.action {
            ApiAction::Health => Ok(json!({
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "running": self.running_ids().len(),
            })),
            ApiAction::ListProfiles => {
                let lib = self.library.read().or_recover();
                Ok(lib.public_snapshot())
            }
            ApiAction::CreateProfile {
                name,
                runtime,
                group,
                proxy,
            } => {
                let cfg = ProfileConfig {
                    name,
                    runtime,
                    group,
                    proxy,
                    ..Default::default()
                };
                let res = self.library.write().or_recover().save_profile(0, cfg, 1);
                match res {
                    Ok(ids) => {
                        let _ = self.persist();
                        self.emit_state_changed(app, "api_create_profile");
                        Ok(json!({ "id": ids[0] }))
                    }
                    Err(e) => Err((400, e.to_string())),
                }
            }
            ApiAction::OpenProfile { id, mode, urls } => {
                let existing_mode = self
                    .sessions
                    .lock()
                    .or_recover()
                    .get(&id)
                    .map(|s| *s.launch_mode.lock().or_recover());
                let res = match (existing_mode, mode) {
                    (Some(cur), Some(wanted)) if cur != wanted => {
                        self.switch_profile_mode(app, id, wanted)
                    }
                    (Some(_), _) => self.open_profile(app, id),
                    (None, m) => {
                        self.open_profile_with_mode(app, id, m.unwrap_or(LaunchMode::Visible), urls)
                    }
                };
                match res {
                    Ok(view) => Ok(json!({
                        "opened": true,
                        "profileId": id,
                        "mode": view.launch_mode,
                        "cdpPort": view.cdp_port,
                        "bridgePort": view.bridge_port,
                        "pid": view.pid,
                    })),
                    Err(e) => Err((409, e.to_string())),
                }
            }
            ApiAction::SwitchMode { id, mode } => match self.switch_profile_mode(app, id, mode) {
                Ok(view) => Ok(json!({
                    "switched": true,
                    "profileId": id,
                    "mode": view.launch_mode,
                    "cdpPort": view.cdp_port,
                    "bridgePort": view.bridge_port,
                    "pid": view.pid,
                })),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::CaptureScreenshot { id } => match self.resolve_page_backend(id) {
                Ok(page_automation::PageBackend::Cdp(p)) => {
                    match screencast::capture_screenshot(id, p, None, 78) {
                        Ok(shot) => serde_json::to_value(shot).map_err(|e| (500, e.to_string())),
                        Err(e) => Err((502, e.to_string())),
                    }
                }
                Ok(page_automation::PageBackend::WebDriver { port, session_id }) => {
                    match screencast::capture_webdriver_screenshot(id, port, &session_id, None) {
                        Ok(shot) => serde_json::to_value(shot).map_err(|e| (500, e.to_string())),
                        Err(e) => Err((502, e.to_string())),
                    }
                }
                Err(e) => Err((404, e.to_string())),
            },
            ApiAction::PageOpenUrl { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::open_url(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageReadDom { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::read_dom(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageClick { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::click(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageType { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::type_text(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageWait { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::wait_for(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageEval { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::eval_js(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::AuditProfile { id } => {
                match self.audit_profile_environment(Some(id), None, true) {
                    Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                    Err(e) => Err((404, e.to_string())),
                }
            }
            ApiAction::FixProfileAudit { id } => match self.fix_profile_environment(app, id) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((404, e.to_string())),
            },
            ApiAction::ProfileNetworkLogs { id } => {
                let logs = self.profile_network_logs(id);
                Ok(json!({ "profileId": id, "count": logs.len(), "logs": logs }))
            }
            ApiAction::MemoryTelemetry => {
                let snap = self.sample_memory();
                serde_json::to_value(snap).map_err(|e| (500, e.to_string()))
            }
            ApiAction::CloseProfile { id } => match self.close_profile(app, id) {
                Ok(()) => Ok(json!({ "closed": true, "profileId": id })),
                Err(e) => Err((400, e.to_string())),
            },
            ApiAction::HotSwapProxy { id, proxy } => match self.hot_swap_proxy(app, id, &proxy) {
                Ok(snap) => Ok(json!({ "swapped": true, "snapshot": snap })),
                Err(e) => Err((400, e.to_string())),
            },
            ApiAction::CloneProfile { id } => {
                let res = self.library.write().or_recover().clone_profile(id);
                match res {
                    Ok(p) => {
                        let _ = self.persist();
                        self.emit_state_changed(app, "api_clone_profile");
                        Ok(json!({ "id": p.id, "name": p.config.name }))
                    }
                    Err(e) => Err((400, e.to_string())),
                }
            }
            ApiAction::GetCdp { id } => {
                let port = self
                    .sessions
                    .lock()
                    .or_recover()
                    .get(&id)
                    .and_then(|s| s.cdp_port);
                match port {
                    Some(p) => {
                        let ws = cdp::browser_ws_url(p).unwrap_or_default();
                        let pages = cdp::list_page_targets(p).map(|v| v.len()).unwrap_or(0);
                        Ok(json!({
                            "profileId": id,
                            "port": p,
                            "wsUrl": ws,
                            "pages": pages,
                        }))
                    }
                    None => Err((404, "该窗口未运行或不支持 CDP".into())),
                }
            }
            ApiAction::ListRunningTabs => {
                let targets: Vec<(u32, String, String, u16)> = {
                    let sessions = self.sessions.lock().or_recover();
                    let lib = self.library.read().or_recover();
                    sessions
                        .values()
                        .filter_map(|s| {
                            let port = s.cdp_port?;
                            let name = lib
                                .get(s.profile_id)
                                .map(|p| p.config.name.clone())
                                .unwrap_or_else(|_| format!("窗口 #{}", s.profile_id));
                            let serial = format!("LB-{:03}", s.profile_id);
                            Some((s.profile_id, name, serial, port))
                        })
                        .collect()
                };
                let mut tabs = Vec::new();
                let timeout = Duration::from_millis(380);
                for (profile_id, profile_name, serial, port) in targets {
                    if let Ok(pages) = cdp::list_page_targets_with_timeout(port, timeout) {
                        for t in pages
                            .into_iter()
                            .filter(|t| cdp::is_user_visible_tab_url(&t.url))
                        {
                            tabs.push(json!({
                                "profileId": profile_id,
                                "profileName": profile_name,
                                "serial": serial,
                                "targetId": t.id,
                                "title": t.title,
                                "url": t.url,
                            }));
                        }
                    }
                }
                let count = tabs.len();
                Ok(json!({ "count": count, "tabs": tabs }))
            }
            ApiAction::SystemIntegrity => {
                let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) =
                    self.storage.lock().or_recover().verify_redb_dpapi_health();
                let lib = self.library.read().or_recover();
                let report = crate::core::integrity::inspect_library_integrity(
                    &lib,
                    &self.data_dir,
                    redb_ok,
                    dpapi_checked,
                    dpapi_healthy,
                    dpapi_corrupted,
                );
                serde_json::to_value(report).map_err(|e| (500, e.to_string()))
            }
            ApiAction::KernelsHealth => {
                let catalog = self
                    .catalog_cache
                    .lock()
                    .or_recover()
                    .as_ref()
                    .map(|(_, c)| c.clone())
                    .unwrap_or_else(engine_manager::builtin_catalog);
                let report = self.inspect_kernels_health(&catalog);
                serde_json::to_value(report).map_err(|e| (500, e.to_string()))
            }
            ApiAction::KernelsRepair => match self.repair_kernel_storage(app) {
                Ok(report) => serde_json::to_value(report).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
            ApiAction::ListHibernated => {
                let items = hibernation::load_hibernated(&self.data_dir);
                Ok(json!({ "count": items.len(), "items": items }))
            }
            ApiAction::HibernateProfile { id, reason } => {
                match self.hibernate_profile(app, id, &reason) {
                    Ok(item) => serde_json::to_value(item).map_err(|e| (500, e.to_string())),
                    Err(e) => Err((409, e.to_string())),
                }
            }
            ApiAction::WakeProfile { id, mode } => {
                match self.wake_hibernated_profile(app, id, mode) {
                    Ok(view) => Ok(json!({
                        "woken": true,
                        "profileId": id,
                        "mode": view.launch_mode,
                        "cdpPort": view.cdp_port,
                        "webdriverPort": view.webdriver_port,
                        "pid": view.pid,
                    })),
                    Err(e) => Err((409, e.to_string())),
                }
            }
            ApiAction::ListSnapshots { id } => {
                let items = snapshots::list_snapshots(&self.data_dir, id);
                Ok(json!({ "profileId": id, "count": items.len(), "snapshots": items }))
            }
            ApiAction::CreateSnapshot { id, label } => {
                match self.create_profile_snapshot_blocking(app, id, &label) {
                    Ok(meta) => serde_json::to_value(meta).map_err(|e| (500, e.to_string())),
                    Err(e) => Err((400, e.to_string())),
                }
            }
            ApiAction::ListRpaMacros => {
                let macros = rpa::load_macros(&self.data_dir);
                Ok(json!({ "count": macros.len(), "macros": macros }))
            }
            ApiAction::RunRpaMacro {
                macro_id,
                profile_ids,
                stagger_ms,
            } => {
                if profile_ids.is_empty() {
                    Err((400, "请选择至少 1 个运行中窗口".into()))
                } else if let Some(found) = rpa::load_macros(&self.data_dir)
                    .into_iter()
                    .find(|m| m.id == macro_id)
                {
                    let targets: Vec<_> = profile_ids
                        .into_iter()
                        .filter_map(|pid| self.resolve_page_backend(pid).ok().map(|b| (pid, b)))
                        .collect();
                    if targets.is_empty() {
                        Err((409, "所选窗口均未运行或不支持自动化回放".into()))
                    } else {
                        let rep = rpa::run_macro_on_targets(targets, &found, stagger_ms);
                        serde_json::to_value(rep).map_err(|e| (500, e.to_string()))
                    }
                } else {
                    Err((404, "找不到指定的 RPA 宏脚本".into()))
                }
            }
            ApiAction::SyncBroadcast {
                profile_ids,
                action,
                humanize,
            } => match serde_json::from_value::<rpa::SyncBroadcastAction>(action) {
                Ok(act) => {
                    let targets: Vec<_> = profile_ids
                        .into_iter()
                        .filter_map(|pid| self.resolve_page_backend(pid).ok().map(|b| (pid, b)))
                        .collect();
                    if targets.is_empty() {
                        Err((409, "所选窗口均未运行或不支持群控协议".into()))
                    } else {
                        let rep = rpa::run_sync_broadcast(targets, act, humanize);
                        serde_json::to_value(rep).map_err(|e| (500, e.to_string()))
                    }
                }
                Err(e) => Err((400, format!("群控动作格式无效：{e}"))),
            },
            ApiAction::AuditFleet => {
                let rep = self.audit_all_profiles_summary();
                serde_json::to_value(rep).map_err(|e| (500, e.to_string()))
            }
            ApiAction::FixAuditFleet => match self.fix_all_profiles_environment(app) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
            ApiAction::HibernateAll { reason } => {
                match self.hibernate_all_running_profiles(app, &reason) {
                    Ok(items) => Ok(json!({ "count": items.len(), "items": items })),
                    Err(e) => Err((500, e.to_string())),
                }
            }
            ApiAction::OptimizeMemory {
                profile_id,
                include_manager,
            } => match self.optimize_browser_memory(app, profile_id, include_manager) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
        };
        let _ = req.reply.send(resp);
    }

    /// Live zero-loss RAM optimization:
    /// 1) Sends CDP `Memory.forciblyPurgeJavaScriptMemory` + `HeapProfiler.collectGarbage` to
    ///    reclaim V8/Blink/PartitionAlloc/image caches without closing tabs or losing logins.
    /// 2) Hints Windows `K32EmptyWorkingSet` across browser (and optionally Manager WebView2) trees.
    /// 3) Applies Windows 11 EcoQoS to background/headless/stealth browser trees so the foreground
    ///    window stays silky smooth.
    pub fn optimize_browser_memory(
        &self,
        app: Option<&AppHandle>,
        profile_id: Option<u32>,
        include_manager: bool,
    ) -> Result<memory::MemoryTrimReport> {
        let perf_mode = self
            .library
            .read()
            .or_recover()
            .prefs
            .browser_performance_mode
            .clone();
        let targets: Vec<(u32, u32, Option<u16>, LaunchMode)> = {
            let sessions = self.sessions.lock().or_recover();
            sessions
                .values()
                .filter(|s| profile_id.is_none_or(|id| id == s.profile_id))
                .map(|s| {
                    (
                        s.profile_id,
                        s.pid,
                        s.cdp_port,
                        *s.launch_mode.lock().or_recover(),
                    )
                })
                .collect()
        };
        let roots: Vec<(u32, u32)> = targets.iter().map(|&(id, pid, _, _)| (id, pid)).collect();
        let all_roots: Vec<(u32, u32)> = self
            .sessions
            .lock()
            .or_recover()
            .values()
            .map(|s| (s.profile_id, s.pid))
            .collect();

        let before = memory::sample_memory_telemetry(&all_roots);
        let before_ws = before.total_browsers_working_set_bytes
            + if include_manager {
                before.manager_working_set_bytes
            } else {
                0
            };
        let before_priv = before.total_browsers_private_bytes
            + if include_manager {
                before.manager_private_bytes
            } else {
                0
            };

        let cdp_ports: Vec<u16> = targets.iter().filter_map(|t| t.2).collect();
        let cdp_purged_targets: usize = thread::scope(|scope| {
            let mut handles = Vec::with_capacity(cdp_ports.len());
            for port in cdp_ports {
                handles.push(scope.spawn(move || cdp::purge_browser_memory(port).unwrap_or(0)));
            }
            handles.into_iter().filter_map(|h| h.join().ok()).sum()
        });

        let trimmed_processes = memory::trim_process_trees(&roots, include_manager);

        let mut eco_qos_processes = 0usize;
        if perf_mode != "balanced" {
            for &(_, pid, _, mode) in &targets {
                if matches!(mode, LaunchMode::Headless | LaunchMode::Stealth) {
                    eco_qos_processes += memory::set_process_tree_eco_qos(pid, true);
                }
            }
        }

        thread::sleep(Duration::from_millis(120));
        let after = memory::sample_memory_telemetry(&all_roots);
        if let Some(handle) = app {
            let _ = handle.emit("memory-telemetry", &after);
        }
        let after_ws = after.total_browsers_working_set_bytes
            + if include_manager {
                after.manager_working_set_bytes
            } else {
                0
            };
        let after_priv = after.total_browsers_private_bytes
            + if include_manager {
                after.manager_private_bytes
            } else {
                0
            };

        let report = memory::MemoryTrimReport {
            trimmed_processes,
            cdp_purged_targets,
            eco_qos_processes,
            before_working_set_bytes: before_ws,
            after_working_set_bytes: after_ws,
            reclaimed_working_set_bytes: before_ws.saturating_sub(after_ws),
            before_private_bytes: before_priv,
            after_private_bytes: after_priv,
            reclaimed_private_bytes: before_priv.saturating_sub(after_priv),
        };
        self.log_activity(
            app,
            "success",
            format!(
                "一键活体内存瘦身完成：回收物理内存 {} MB",
                report.reclaimed_working_set_bytes / (1024 * 1024)
            ),
            format!(
                "V8/Blink 深度回收 {} 个页面 · 瘦身 {} 个进程 · EcoQoS {} 个后台进程",
                report.cdp_purged_targets, report.trimmed_processes, report.eco_qos_processes
            ),
        );
        Ok(report)
    }

    pub fn audit_all_profiles_summary(&self) -> env_audit::FleetAuditSummary {
        let detected = self.detected_engines();
        let lib = self.library.read().or_recover();
        env_audit::audit_fleet_profiles(&lib.profiles, &lib.routes, &detected)
    }

    pub fn fix_all_profiles_environment(
        &self,
        app: Option<&AppHandle>,
    ) -> Result<env_audit::FleetAutoFixReport> {
        let detected = self.detected_engines();
        let before = self.audit_all_profiles_summary();
        let mut fixed_profiles = 0usize;
        let mut total_fixes_applied = 0usize;
        let mut snapshots_created = 0usize;
        {
            let mut lib = self.library.write().or_recover();
            let routes = lib.routes.clone();
            for p in lib
                .profiles
                .iter_mut()
                .filter(|p| p.trashed == 0 && !p.archived)
            {
                let linked = if p.config.proxy.is_empty() {
                    None
                } else {
                    let p_disp = address::proxy_display(&p.config.proxy);
                    routes.iter().find(|r| {
                        r.address == p.config.proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
                };
                let pre = env_audit::audit_profile_config(&p.config, linked, &detected, None);
                if pre.fixable_count == 0 {
                    continue;
                }
                if snapshots::create_snapshot(
                    &self.data_dir,
                    p.id,
                    "全库体检修复前自动保护",
                    &p.config,
                    Vec::new(),
                    p.config.pages.clone(),
                )
                .is_ok()
                {
                    snapshots_created += 1;
                }
                let applied = env_audit::auto_fix_profile_config(&mut p.config, linked, &detected);
                if applied > 0 {
                    p.modified = now();
                    p.bump_sync_revision();
                    fixed_profiles += 1;
                    total_fixes_applied += applied;
                }
            }
        }
        if fixed_profiles > 0 {
            self.persist()?;
            self.emit_state_changed(app, "fix_all_profiles_environment");
        }
        let summary = self.audit_all_profiles_summary();
        if fixed_profiles > 0 {
            self.log_activity(
                app,
                "success",
                format!("全库防关联一键修复完成：修正 {fixed_profiles} 个窗口（{total_fixes_applied} 项冲突）"),
                format!(
                    "全库均分 {} → {} · 已自动创建 {snapshots_created} 份修复前安全快照",
                    before.average_score, summary.average_score
                ),
            );
        }
        Ok(env_audit::FleetAutoFixReport {
            fixed_profiles,
            total_fixes_applied,
            snapshots_created,
            before_average_score: before.average_score,
            after_average_score: summary.average_score,
            summary,
        })
    }

    pub fn hibernate_all_running_profiles(
        &self,
        app: Option<&AppHandle>,
        reason: &str,
    ) -> Result<Vec<hibernation::HibernatedProfile>> {
        let ids = self.running_ids();
        let mut results = Vec::new();
        for pid in ids {
            if let Ok(item) = self.hibernate_profile(app, pid, reason) {
                results.push(item);
            }
        }
        Ok(results)
    }

    pub fn create_profile_snapshot_blocking(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        label: &str,
    ) -> Result<snapshots::ProfileSnapshotMeta> {
        let cfg = {
            let lib = self.library.read().or_recover();
            lib.get(profile_id)?.config.clone()
        };
        let (live_cookies, live_urls) = match self.resolve_page_backend(profile_id) {
            Ok(page_automation::PageBackend::Cdp(port)) => {
                let ck = cdp::get_cookies(port).unwrap_or_default();
                let urls: Vec<String> =
                    cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|t| t.url)
                        .filter(|u| {
                            !u.is_empty()
                                && u != "about:blank"
                                && cdp::is_user_visible_tab_url(u)
                                && !dashboard::is_dashboard_url(u)
                        })
                        .collect();
                (ck, urls)
            }
            Ok(page_automation::PageBackend::WebDriver { port, session_id }) => {
                let urls: Vec<String> =
                    webdriver::list_tabs(port, &session_id, Duration::from_secs(2))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|t| t.url)
                        .filter(|u| !u.is_empty() && u != "about:blank")
                        .collect();
                (Vec::new(), urls)
            }
            Err(_) => {
                let offline_ck =
                    cookies::read_pending(&self.data_dir, profile_id).unwrap_or_default();
                (offline_ck, cfg.pages.clone())
            }
        };
        let meta = snapshots::create_snapshot(
            &self.data_dir,
            profile_id,
            label,
            &cfg,
            live_cookies,
            live_urls,
        )?;
        self.log_activity(
            app,
            "success",
            format!("已创建窗口 #{profile_id} 时间机器快照「{}」", meta.label),
            format!(
                "{} 条 Cookie · {} 个标签页 · SHA-256 校验保护",
                meta.cookie_count, meta.tab_count
            ),
        );
        Ok(meta)
    }

    pub fn flush_all(&self) -> Result<()> {
        self.sync.ai.flush(&self.data_dir)?;
        if self.saved_preferences.load(Ordering::Acquire)
            < self.preference_revision.load(Ordering::Acquire)
        {
            self.persist()?
        }
        Ok(())
    }

    pub fn stop_and_flush(&self) {
        self.sync.ai.stop();
        self.sync.ai.begin_shutdown();
        if self.flush_all().is_err() {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "AI usage flush failed");
        }
    }

    pub fn shutdown_manager_keep_profiles(&self) {
        self.screencasts.stop_all();
        self.updater.cancel_active_download();
        self.stop_and_flush();
        self.sync.auto_cloud.on_exit();
        self.sync.shutdown_sync();
        self.transfers.cancel_all();
        if let Some(ref flag) = *self.ytdlp_install_cancel.lock().or_recover() {
            flag.store(true, Ordering::Release);
        }
        if let Some(srv) = self.control_server.lock().or_recover().take() {
            srv.shutdown();
            remove_runtime_file(&self.data_dir);
        }
        if let Some(ipc) = self.instance_ipc.lock().or_recover().take() {
            ipc.shutdown();
        }
    }

    pub fn shutdown_all(&self) {
        self.screencasts.stop_all();
        self.updater.cancel_active_download();
        self.stop_and_flush();
        self.sync.auto_cloud.on_exit();
        self.sync.shutdown_sync();
        self.transfers.cancel_all();
        if let Some(ref flag) = *self.ytdlp_install_cancel.lock().or_recover() {
            flag.store(true, Ordering::Release);
        }
        self.close_all_profiles(None);
        if let Some(srv) = self.control_server.lock().or_recover().take() {
            srv.shutdown();
            remove_runtime_file(&self.data_dir);
        }
        if let Some(ipc) = self.instance_ipc.lock().or_recover().take() {
            ipc.shutdown();
        }
    }
}
#[cfg(test)]
mod persistence_tests {
    use super::*;
    #[tokio::test]
    async fn preference_burst_commits_once_and_reopens() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let saves = (0..20).map(|i| {
            let state = state.clone();
            async move {
                state
                    .library
                    .write()
                    .or_recover()
                    .prefs
                    .column_widths
                    .insert("name".into(), 100 + i);
                state.persist_preferences().await
            }
        });
        futures_util::future::try_join_all(saves).await?;
        assert_eq!(state.commits.load(Ordering::Relaxed), 1);
        drop(state);
        let fresh = AppState::init(root.clone(), root.clone())?;
        assert_eq!(
            fresh
                .library
                .read()
                .or_recover()
                .prefs
                .column_widths
                .get("name"),
            Some(&119)
        );
        drop(fresh);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}
