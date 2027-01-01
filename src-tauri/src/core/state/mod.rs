//! Shared state, startup and public IPC views. Services implement AppState in private modules.
mod control_api;
mod control_listener;
mod environment;
mod hibernation;
mod idle_tabs;
mod kernels;
mod launch;
mod lifecycle;
mod network;
mod optimization;
mod persistence;
mod reclaim;
mod recovery;
mod telemetry;
#[cfg(test)]
mod tests;
mod watchers;

use crate::browser::engines::LaunchMode;
use crate::browser::{engine_manager, engines, screencast};
use crate::core::RecoverLock;
use crate::core::model::{ActivityEntry, now};
use crate::core::storage::Storage;
use crate::core::transaction::{Resource, Staged};
use crate::core::vault::Result;
use crate::network::proxy_bridge::BridgeSnapshot;
use crate::plugins::registry;
use crate::plugins::transfers::TransferManager;
use crate::rollcall::RollCallManager;
use crate::sync::SyncManager;
use crate::updater::UpdaterManager;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

pub use super::context::{AppState, LiveBrowser};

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
                message: "会话恢复文件需要检查".into(),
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
        if workbench.storage_unavailable {
            boot_activities.push(ActivityEntry {
                id: next_id,
                at: now(),
                level: "warn".into(),
                message: "工作台配置读取失败，已保护原文件".into(),
                detail: "请检查 workbench_state.json 后重启，期间不会覆盖旧配置".into(),
            });
            next_id += 1;
        }
        let (recovery_wake, recovery_events) = tokio::sync::mpsc::channel(1);
        let rollcall = Arc::new(RollCallManager::new(&data_dir));
        let ai_activity = crate::browser::ai_activity::AiActivityTracker::default();
        let state = Arc::new(Self {
            first_paint: Default::default(),
            kernel_schedule_changed: Arc::default(),
            telemetry_wake: Arc::default(),
            memory_cache: Default::default(),
            idle_tabs: Mutex::default(),
            visibility_epoch: AtomicU64::new(0),
            webdriver_wait: Default::default(),
            recovery_dirty: AtomicBool::new(false),
            recovery_wake,
            recovery_writer: Default::default(),
            recovery_action: Default::default(),
            backup_preview: Default::default(),
            #[cfg(test)]
            recovery_commits: AtomicU64::new(0),
            #[cfg(test)]
            commits: AtomicU64::new(0),
            writer: Default::default(),
            board_writer: Default::default(),
            control_writer: Default::default(),
            preference_revision: AtomicU64::new(0),
            saved_preferences: AtomicU64::new(0),
            data_dir,
            exe_dir,
            storage: Resource::new(storage),
            library: Staged::new(library),
            sessions: Mutex::new(BTreeMap::new()),
            browser_bindings: Mutex::default(),
            cache_gate: Default::default(),
            opening_profiles: Mutex::new(HashSet::new()),
            activities: Mutex::new(boot_activities),
            unread_activities: AtomicU64::new(unread_init),
            next_activity_id: AtomicU64::new(next_id),
            recovery: Mutex::new(recovery),
            control_server: Mutex::new(None),
            instance_ipc: Mutex::new(None),
            catalog_cache: Mutex::new(None),
            kernel_jobs: Arc::default(),
            engine_revision: AtomicU64::new(0),
            installed_kernels_cache: Mutex::new(Some(installed)),
            engine_check: Mutex::new(Instant::now()),
            detected_engines_cache: Mutex::new(Some(detected_final)),
            workbench: Staged::new(workbench),
            transfers: TransferManager::new(),
            ytdlp_install_cancel: Mutex::new(None),
            sync: Arc::new(SyncManager::new()),
            updater: Arc::new(UpdaterManager::new()),
            rollcall,
            screencasts: screencast::ScreencastManager::with_activity(ai_activity.clone()),
            ai_activity,
            manager_hidden: AtomicBool::new(false),
            manager_focused: AtomicBool::new(true),
            focus_epoch: AtomicU64::new(0),
            force_quit: AtomicBool::new(false),
            keep_profiles_on_exit: AtomicBool::new(false),
        });
        state.start_recovery_writer(recovery_events);
        state.sync.ai.init(&state);
        state.sync.auto_cloud.init(&state);
        Ok(state)
    }
}
