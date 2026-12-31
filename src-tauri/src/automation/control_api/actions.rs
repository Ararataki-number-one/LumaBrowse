//! Typed commands and the response channel shared by the router and dispatcher.

use crate::browser::{
    engines::LaunchMode,
    page_types::{
        ClickArgs, EvalArgs, OpenUrlArgs, ReadDomArgs, RecoverArgs, SnapshotArgs, TypeArgs,
        WaitArgs, WaitIdleArgs,
    },
};
use serde_json::Value;
use std::sync::mpsc::SyncSender;

#[derive(Debug)]
pub enum ApiAction {
    Health,
    ListProfiles,
    CreateProfile {
        name: String,
        runtime: String,
        group: String,
        proxy: String,
    },
    OpenProfile {
        id: u32,
        mode: Option<LaunchMode>,
        urls: Option<Vec<String>>,
    },
    SwitchMode {
        id: u32,
        mode: LaunchMode,
    },
    CaptureScreenshot {
        id: u32,
    },
    PageOpenUrl {
        id: u32,
        args: OpenUrlArgs,
    },
    PageReadDom {
        id: u32,
        args: ReadDomArgs,
    },
    AiActivity {
        id: Option<u32>,
    },
    AiQuotaHealth,
    PageSnapshot {
        id: u32,
        args: SnapshotArgs,
    },
    PageWaitIdle {
        id: u32,
        args: WaitIdleArgs,
    },
    PageDiagnostics {
        id: u32,
    },
    PageRecover {
        id: u32,
        args: RecoverArgs,
    },
    PageClick {
        id: u32,
        args: ClickArgs,
    },
    PageType {
        id: u32,
        args: TypeArgs,
    },
    PageWait {
        id: u32,
        args: WaitArgs,
    },
    PageEval {
        id: u32,
        args: EvalArgs,
    },
    AuditProfile {
        id: u32,
    },
    FixProfileAudit {
        id: u32,
    },
    AlignProfileGeo {
        id: u32,
        probe_if_missing: bool,
    },
    ProfileNetworkLogs {
        id: u32,
    },
    MemoryTelemetry {
        force_refresh: bool,
    },
    MemoryBreakdown {
        force_refresh: bool,
    },
    CloseProfile {
        id: u32,
    },
    HotSwapProxy {
        id: u32,
        proxy: String,
    },
    CloneProfile {
        id: u32,
    },
    GetCdp {
        id: u32,
    },
    ListRunningTabs,
    SystemIntegrity,
    KernelsHealth,
    KernelsRepair,
    ListHibernated,
    HibernateProfile {
        id: u32,
        reason: String,
    },
    WakeProfile {
        id: u32,
        mode: Option<LaunchMode>,
    },
    ListSnapshots {
        id: u32,
    },
    CreateSnapshot {
        id: u32,
        label: String,
    },
    ListRpaMacros,
    RunRpaMacro {
        macro_id: String,
        profile_ids: Vec<u32>,
        stagger_ms: u64,
    },
    SyncBroadcast {
        profile_ids: Vec<u32>,
        action: Value,
        humanize: bool,
    },
    AuditFleet,
    FixAuditFleet,
    HibernateAll {
        reason: String,
    },
    ScanCaches,
    CleanCaches {
        profile_id: Option<u32>,
    },
    FreezeInactiveTabs {
        id: u32,
        keep_target_id: Option<String>,
    },
    OptimizeMemory {
        profile_id: Option<u32>,
        include_manager: bool,
    },
}

pub type Reply = std::result::Result<Value, (u16, String)>;

pub struct ApiRequest {
    pub action: ApiAction,
    pub reply: SyncSender<Reply>,
    pub(crate) budget: DispatchBudget,
}

pub(crate) struct DispatchBudget {
    pub(super) stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) deadline: std::time::Instant,
}

impl DispatchBudget {
    pub(crate) fn cancelled(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Acquire)
            || std::time::Instant::now() >= self.deadline
    }
}

pub(super) type Parsed<T> = std::result::Result<T, u16>;
