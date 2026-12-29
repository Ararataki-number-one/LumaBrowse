//! Shared resources. Application services implement operations outside this module.
use crate::core::transaction::{Gate, Resource, Staged};
use crate::{
    automation::control_api::ControlServer,
    browser::{
        cdp::CdpTarget,
        desktop_shortcut::InstanceIpcServer,
        engine_manager::{CatalogKernel, InstalledKernel},
        engines::{ChromeControl, DetectedEngine, LaunchMode},
        screencast::ScreencastManager,
    },
    core::{
        model::{ActivityEntry, Library, LiveSession},
        storage::Storage,
    },
    network::proxy_bridge::ProxyBridge,
    plugins::{registry::WorkbenchState, transfer_control::TransferManager},
    sync::runtime::Runtime,
    updater::UpdaterManager,
};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64},
    },
    time::Instant,
};
pub struct LiveBrowser {
    pub profile_id: u32,
    pub engine_family: String,
    pub engine_label: String,
    pub pid: u32,
    pub cdp_port: Option<u16>,
    pub webdriver_port: Option<u16>,
    pub webdriver_session: Mutex<Option<String>>,
    pub bridge: Option<Arc<ProxyBridge>>,
    pub alive: Arc<AtomicBool>,
    pub control: Mutex<Option<ChromeControl>>,
    pub tabs: Mutex<Vec<CdpTarget>>,
    pub started_at: u64,
    pub launch_ms: AtomicU64,
    pub launch_mode: Mutex<LaunchMode>,
}

pub struct AppState {
    pub(crate) first_paint: tokio::sync::Notify,
    pub(super) telemetry_wake: Arc<tokio::sync::Notify>,
    // Session identity includes the process so a relaunched profile starts fresh.
    pub(super) idle_tabs: Mutex<BTreeMap<(u32, u32), crate::browser::cdp::idle::History>>,
    pub(super) visibility_epoch: AtomicU64,
    pub(super) webdriver_wait: (Mutex<()>, std::sync::Condvar),
    pub(super) recovery_dirty: AtomicBool,
    pub(super) recovery_wake: tokio::sync::mpsc::Sender<()>,
    pub(super) recovery_writer: Gate,
    #[cfg(test)]
    pub(super) recovery_commits: AtomicU64,
    #[cfg(test)]
    pub(super) commits: AtomicU64,
    pub(crate) writer: Gate,
    pub(crate) board_writer: Gate,
    pub(super) control_writer: Gate,
    pub(super) preference_revision: AtomicU64,
    pub(super) saved_preferences: AtomicU64,
    pub data_dir: PathBuf,
    pub exe_dir: PathBuf,
    pub storage: Resource<Storage>,
    pub library: Staged<Library>,
    pub sessions: Mutex<BTreeMap<u32, Arc<LiveBrowser>>>,
    // Publish and remove bindings under the sessions lock, always in that order.
    pub(super) browser_bindings:
        Mutex<BTreeMap<u32, Arc<crate::browser::win32_layout::BoundBrowser>>>,
    pub(crate) cache_gate: Gate,
    pub opening_profiles: Mutex<HashSet<u32>>,
    pub activities: Mutex<Vec<ActivityEntry>>,
    pub unread_activities: AtomicU64,
    pub next_activity_id: AtomicU64,
    pub recovery: Mutex<Option<LiveSession>>,
    pub control_server: Mutex<Option<ControlServer>>,
    pub instance_ipc: Mutex<Option<InstanceIpcServer>>,
    pub catalog_cache: Mutex<Option<(u64, Vec<CatalogKernel>)>>,
    pub kernel_download_cancels: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
    pub installed_kernels_cache: Mutex<Option<Vec<InstalledKernel>>>,
    pub(super) engine_check: Mutex<Instant>,
    pub detected_engines_cache: Mutex<Option<Vec<DetectedEngine>>>,
    pub workbench: Staged<WorkbenchState>,
    pub transfers: TransferManager,
    pub ytdlp_install_cancel: Mutex<Option<Arc<AtomicBool>>>,
    pub sync: Arc<Runtime<Self>>,
    pub updater: Arc<UpdaterManager>,
    pub ai_activity: crate::browser::ai_activity::AiActivityTracker,
    pub screencasts: ScreencastManager,
    pub manager_hidden: AtomicBool,
    pub manager_focused: AtomicBool,
    pub focus_epoch: AtomicU64,
    pub force_quit: AtomicBool,
    pub keep_profiles_on_exit: AtomicBool,
}
