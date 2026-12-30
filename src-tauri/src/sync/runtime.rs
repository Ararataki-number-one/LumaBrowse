//! Runtime storage only. The cloud owner is weak and supplied by the application.
use super::{
    blob::BlobTicketStore,
    bridge_pool::ProxyBridgePool,
    emitter::SyncEventEmitter,
    node::{SyncNode, TrustedPeer},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock, Weak, atomic::AtomicBool},
};
use tokio::sync::oneshot;
/// Maximum number of recent inbox items kept in memory (NEVER persisted to disk).
pub const MAX_INBOX_ITEMS: usize = 50;

/// In-memory scoped clipboard/link/TOTP inbox item received via `/lumapocket/rpc/1` `inbox.send`.
///
/// SECURITY INVARIANT: Stored strictly in bounded RAM (never written to disk), and whenever
/// `scope != "clipboard"`, NEVER written to the Windows system clipboard (`clipboard_written == false`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
    pub title: String,
    pub created_at_ms: i64,
    pub from_node_id: String,
    pub profile_id: Option<u32>,
    pub profile_name: String,
    pub clipboard_written: bool,
}

/// Pending pairing request waiting for user approval in Desktop UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPairView {
    pub request_id: String,
    pub node_id: String,
    pub device_name: String,
    pub platform: String,
    pub expires_at_sec: u64,
}

/// Active pairing QR payload rendered for Desktop UI (no raw pairing code logged).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePairingView {
    pub uri: String,
    pub qr_svg: String,
    pub expires_at_sec: u64,
    pub node_id: String,
    pub relay_url: Option<String>,
    pub direct_addrs: Vec<String>,
}

/// Complete live status snapshot for the Desktop "手机互联" hub.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusView {
    pub running: bool,
    pub starting: bool,
    pub node_id: String,
    pub device_name: String,
    pub relay_url: Option<String>,
    pub direct_addrs: Vec<String>,
    pub trusted_peers: Vec<TrustedPeer>,
    pub active_pairing: Option<ActivePairingView>,
    pub pending_pair_requests: Vec<PendingPairView>,
    pub synced_profiles_count: usize,
    pub handoff_pending_profile_ids: Vec<u32>,
    pub last_error: Option<String>,
}

pub(super) type PendingMap = HashMap<String, (PendingPairView, oneshot::Sender<bool>)>;

pub struct Runtime<T> {
    pub(crate) group_lock: crate::core::transaction::Gate,
    pub(super) events_emitter: Mutex<Option<SyncEventEmitter>>,
    pub ai: super::ai_quota::types::Radar,
    pub auto_cloud: CloudState<T>,
    pub events: Arc<super::event_bus::EventBus>,
    pub(super) readers: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub companions: super::companions::Companions,
    pub cloud: tokio::sync::Mutex<Option<String>>,
    pub(crate) offline_preview: Mutex<Option<([u8; 32], std::time::Instant)>>,
    pub(crate) offline_operations: Arc<tokio::sync::Semaphore>,
    pub(super) cloud_operations: tokio::sync::Semaphore,
    pub(super) node: Mutex<Option<Arc<SyncNode>>>,
    pub(super) proxy_pool: Arc<ProxyBridgePool>,
    pub(super) blob_tickets: Arc<BlobTicketStore>,
    pub(super) inbox: Mutex<VecDeque<InboxItem>>,
    pub(super) pending_pairs: Arc<Mutex<PendingMap>>,
    pub(super) starting: AtomicBool,
    pub(super) last_error: Mutex<Option<String>>,
    pub(super) start_lock: tokio::sync::Mutex<()>,
}

pub struct CloudState<T> {
    pub(super) wake: Arc<tokio::sync::Notify>,
    pub(super) enabled: AtomicBool,
    pub(super) progress_writer: crate::core::transaction::Gate,
    pub(super) progress: Mutex<BackupProgress>,
    pub(super) owner: OnceLock<Weak<T>>,
    pub(super) library: Mutex<Option<String>>,
    pub(super) board: Mutex<Option<String>>,
    pub(super) exiting: AtomicBool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct BackupProgress {
    pub(super) local_generation: u64,
    pub(super) uploaded_generation: u64,
    pub(super) last_change_at_ms: i64,
    pub(super) remote_revision: Option<String>,
}

impl<T> Default for CloudState<T> {
    fn default() -> Self {
        Self {
            wake: Default::default(),
            enabled: Default::default(),
            progress_writer: Default::default(),
            progress: Default::default(),
            owner: Default::default(),
            library: Default::default(),
            board: Default::default(),
            exiting: Default::default(),
        }
    }
}
