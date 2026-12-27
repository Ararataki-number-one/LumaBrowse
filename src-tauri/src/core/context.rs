//! Shared resources. Application services implement operations outside this module.
use crate::{
    automation::control_api::ControlServer,
    browser::{
        cdp::CdpTarget,
        engine_manager::{CatalogKernel, InstalledKernel},
        engines::{ChromeControl, DetectedEngine},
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
        Arc, Mutex, RwLock,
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
    pub bridge: Option<Arc<ProxyBridge>>,
    pub alive: Arc<AtomicBool>,
    pub control: Mutex<Option<ChromeControl>>,
    pub tabs: Mutex<Vec<CdpTarget>>,
    pub started_at: u64,
    pub launch_ms: AtomicU64,
}

pub struct AppState {
    pub(crate) first_paint: tokio::sync::Notify,
    pub(super) telemetry_wake: Arc<tokio::sync::Notify>,
    #[cfg(test)]
    pub(super) commits: AtomicU64,
    pub(super) writer: Mutex<()>,
    pub(super) preference_writer: tokio::sync::Mutex<()>,
    pub(super) preference_revision: AtomicU64,
    pub(super) saved_preferences: AtomicU64,
    pub data_dir: PathBuf,
    pub exe_dir: PathBuf,
    pub storage: Mutex<Storage>,
    pub library: RwLock<Library>,
    pub sessions: Mutex<BTreeMap<u32, Arc<LiveBrowser>>>,
    pub opening_profiles: Mutex<HashSet<u32>>,
    pub activities: Mutex<Vec<ActivityEntry>>,
    pub unread_activities: AtomicU64,
    pub next_activity_id: AtomicU64,
    pub recovery: Mutex<Option<LiveSession>>,
    pub control_server: Mutex<Option<ControlServer>>,
    pub catalog_cache: Mutex<Option<(u64, Vec<CatalogKernel>)>>,
    pub kernel_download_cancels: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
    pub installed_kernels_cache: Mutex<Option<Vec<InstalledKernel>>>,
    pub(super) engine_check: Mutex<Instant>,
    pub detected_engines_cache: Mutex<Option<Vec<DetectedEngine>>>,
    pub workbench: RwLock<WorkbenchState>,
    pub transfers: TransferManager,
    pub ytdlp_install_cancel: Mutex<Option<Arc<AtomicBool>>>,
    pub sync: Arc<Runtime<Self>>,
    pub updater: Arc<UpdaterManager>,
    pub force_quit: AtomicBool,
    pub keep_profiles_on_exit: AtomicBool,
}
