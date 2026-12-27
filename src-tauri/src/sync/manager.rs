//! Desktop `SyncManager`: lifecycle coordination for the Iroh `SyncNode`, interactive human
//! pairing confirmation (`sync-pair-request`), pure-Rust SVG QR rendering, and `ProxyBridgePool`.

use crate::core::RecoverLock;
use std::collections::{HashMap, VecDeque};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use iroh::{EndpointAddr, EndpointId};
use qrcode::QrCode;
use qrcode::render::svg;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::oneshot;

use crate::browser::win32_layout;
use crate::core::model::now;
use crate::core::state::AppState;
use crate::sync::SyncEventEmitter;
use crate::sync::blob::{BlobService, BlobTicketStore};
use crate::sync::node::{
    PairConfirmHook, PairingSession, PendingPairRequest, SyncNode, SyncNodeConfig, SyncResult,
    TrustedPeer,
};
use crate::sync::proxy_tunnel::{ProxyBridgePool, ProxyTunnelService};
use crate::sync::rpc::build_rpc_handler;

const PAIR_CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);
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

type PendingMap = HashMap<String, (PendingPairView, oneshot::Sender<bool>)>;

/// Renders a crisp pure-Rust SVG QR code for a pairing URI (zero external CDN).
pub fn render_qr_svg(content: &str) -> SyncResult<String> {
    let code = QrCode::new(content.as_bytes())?;
    let image = code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .dark_color(svg::Color("#111827"))
        .light_color(svg::Color("#ffffff"))
        .build();
    Ok(image)
}

fn resolve_desktop_device_name(state: &AppState) -> String {
    let ws = state
        .library
        .read()
        .ok()
        .map(|l| l.prefs.workspace.trim().to_owned())
        .filter(|s| !s.is_empty());
    let host = std::env::var("COMPUTERNAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    match (host, ws) {
        (Some(h), _) => format!("LumaBrowse · {h}"),
        (None, Some(w)) => format!("LumaBrowse · {w}"),
        _ => "LumaBrowse Desktop".to_owned(),
    }
}

pub struct SyncManager {
    pub(crate) group_lock: Mutex<()>,
    events_emitter: Mutex<Option<SyncEventEmitter>>,
    pub ai: super::ai_quota::Radar,
    pub auto_cloud: super::cloud_sync::AutoCloud,
    pub events: Arc<super::events::EventBus>,
    readers: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub companions: super::companions::Companions,
    pub cloud: tokio::sync::Mutex<Option<String>>,
    node: Mutex<Option<Arc<SyncNode>>>,
    proxy_pool: Arc<ProxyBridgePool>,
    blob_tickets: Arc<BlobTicketStore>,
    inbox: Mutex<VecDeque<InboxItem>>,
    pending_pairs: Arc<Mutex<PendingMap>>,
    starting: AtomicBool,
    last_error: Mutex<Option<String>>,
    start_lock: tokio::sync::Mutex<()>,
}

impl Default for SyncManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncManager {
    pub fn new() -> Self {
        Self {
            group_lock: Default::default(),
            events_emitter: Default::default(),
            companions: Default::default(),
            events: Default::default(),
            readers: Default::default(),
            ai: Default::default(),
            auto_cloud: Default::default(),
            cloud: Default::default(),
            node: Mutex::new(None),
            proxy_pool: Arc::new(ProxyBridgePool::new()),
            blob_tickets: Arc::new(BlobTicketStore::new()),
            inbox: Mutex::new(VecDeque::with_capacity(MAX_INBOX_ITEMS)),
            pending_pairs: Arc::new(Mutex::new(HashMap::new())),
            starting: AtomicBool::new(false),
            last_error: Mutex::new(None),
            start_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub async fn reset_connections(&self, node: &Arc<SyncNode>) {
        let _guard = self.start_lock.lock().await;
        if let Some(reader) = self.readers.lock().or_recover().take() {
            reader.abort()
        }
        self.proxy_pool.shutdown_all();
        node.reset_rpc();
        node.endpoint().network_change().await;
        if let Some(emit) = self.events_emitter.lock().or_recover().clone() {
            *self.readers.lock().or_recover() =
                Some(tokio::spawn(super::events::supervise(node.clone(), emit)));
        }
    }
    pub fn current_node(&self) -> Option<Arc<SyncNode>> {
        self.node.lock().ok().and_then(|g| g.clone())
    }

    /// Returns the shared peer-bound blob ticket store backing `/lumapocket/blob/1`.
    pub fn blob_tickets(&self) -> Arc<BlobTicketStore> {
        self.blob_tickets.clone()
    }

    /// Appends an incoming inbox item into the bounded memory-only ring (`<= 50` items).
    pub fn push_inbox_item(&self, item: InboxItem) {
        if let Ok(mut ring) = self.inbox.lock() {
            ring.retain(|existing| existing.id != item.id);
            ring.push_front(item);
            while ring.len() > MAX_INBOX_ITEMS {
                ring.pop_back();
            }
        }
    }

    /// Lists all in-memory inbox items (newest first).
    pub fn list_inbox(&self) -> Vec<InboxItem> {
        self.inbox
            .lock()
            .map(|ring| ring.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Dismisses a single inbox item by `id`, or clears all items when `id == "*"`.
    pub fn dismiss_inbox_item(&self, id: &str) -> bool {
        let Ok(mut ring) = self.inbox.lock() else {
            return false;
        };
        if id.trim() == "*" {
            let had_any = !ring.is_empty();
            ring.clear();
            return had_any;
        }
        let before = ring.len();
        ring.retain(|item| item.id != id);
        ring.len() != before
    }

    /// Ensures the desktop Iroh `SyncNode` is running (idempotent, concurrency-safe).
    pub async fn ensure_started(
        &self,
        state: Arc<AppState>,
        emitter: Option<SyncEventEmitter>,
        local_only_override: Option<bool>,
    ) -> SyncResult<Arc<SyncNode>> {
        if let Some(existing) = self.current_node() {
            return Ok(existing);
        }

        let _guard = self.start_lock.lock().await;
        if let Some(existing) = self.current_node() {
            return Ok(existing);
        }

        self.starting.store(true, Ordering::SeqCst);
        let storage_dir = state.data_dir.join("sync");
        let device_name = resolve_desktop_device_name(&state);
        let local_only = local_only_override.unwrap_or_else(win32_layout::background_test_mode);

        if let Some(e) = emitter.clone() {
            self.ai.set_emitter(e);
        }
        let mut cfg = if local_only {
            SyncNodeConfig::loopback(storage_dir, device_name)
        } else {
            SyncNodeConfig::desktop(storage_dir, device_name)
        };

        cfg.events = self.events.clone();
        cfg.pair_confirm = Some(self.build_interactive_pair_hook(emitter.clone()));
        cfg.rpc_handler = Some(build_rpc_handler(state.clone(), emitter.clone()));

        let tunnel_svc = ProxyTunnelService::from_app_state(state.clone(), self.proxy_pool.clone());
        cfg.proxy_handler = Some(Arc::new(move |remote_id, conn| {
            let svc = tunnel_svc.clone();
            Box::pin(async move { svc.handle_connection(remote_id, conn).await })
        }));

        let blob_svc = BlobService::new(self.blob_tickets.clone());
        cfg.blob_handler = Some(Arc::new(move |remote_id, conn| {
            let svc = blob_svc.clone();
            Box::pin(async move { svc.handle_connection(remote_id, conn).await })
        }));

        let start_res = SyncNode::start(cfg).await;
        self.starting.store(false, Ordering::SeqCst);

        match start_res {
            Ok(node) => {
                let arc = Arc::new(node);
                if let Some(emit) = emitter.clone() {
                    *self.events_emitter.lock().or_recover() = Some(emit.clone());
                    *self.readers.lock().or_recover() =
                        Some(tokio::spawn(super::events::supervise(arc.clone(), emit)));
                }
                if let Ok(mut slot) = self.node.lock() {
                    *slot = Some(arc.clone());
                }
                if let Ok(mut err_slot) = self.last_error.lock() {
                    *err_slot = None;
                }
                if let Some(ref emit) = emitter {
                    emit(
                        "sync-state-changed",
                        json!({ "reason": "sync_node_started" }),
                    );
                }
                Ok(arc)
            }
            Err(e) => {
                let msg = e.to_string();
                if let Ok(mut err_slot) = self.last_error.lock() {
                    *err_slot = Some(msg.clone());
                }
                Err(msg.into())
            }
        }
    }

    fn build_interactive_pair_hook(&self, emitter: Option<SyncEventEmitter>) -> PairConfirmHook {
        let pending_pairs = self.pending_pairs.clone();
        Arc::new(move |req: PendingPairRequest| {
            let pending_pairs = pending_pairs.clone();
            let emitter = emitter.clone();
            Box::pin(async move {
                let request_id = uuid::Uuid::new_v4().to_string();
                let view = PendingPairView {
                    request_id: request_id.clone(),
                    node_id: req.remote_node_id.to_string(),
                    device_name: req.name,
                    platform: req.platform,
                    expires_at_sec: now().saturating_add(PAIR_CONFIRM_TIMEOUT.as_secs()),
                };
                let (tx, rx) = oneshot::channel::<bool>();
                {
                    let Ok(mut map) = pending_pairs.lock() else {
                        return false;
                    };
                    map.insert(request_id.clone(), (view.clone(), tx));
                }
                if let Some(ref emit) = emitter {
                    if let Ok(v) = serde_json::to_value(&view) {
                        emit("sync-pair-request", v);
                    }
                    emit(
                        "sync-state-changed",
                        json!({ "reason": "pair_request_received" }),
                    );
                }

                let approved = tokio::time::timeout(PAIR_CONFIRM_TIMEOUT, rx)
                    .await
                    .ok()
                    .and_then(|res| res.ok())
                    .unwrap_or(false);

                if let Ok(mut map) = pending_pairs.lock() {
                    map.remove(&request_id);
                }
                if let Some(ref emit) = emitter {
                    emit(
                        "sync-state-changed",
                        json!({ "reason": if approved { "pair_approved" } else { "pair_rejected" } }),
                    );
                }
                approved
            })
        })
    }

    /// Resolves a pending interactive pairing confirmation from Desktop UI.
    pub fn respond_pair_request(
        &self,
        request_id: &str,
        approve: bool,
    ) -> SyncResult<PendingPairView> {
        let entry = self
            .pending_pairs
            .lock()
            .map_err(|_| "pending_pairs lock poisoned")?
            .remove(request_id)
            .ok_or("配对确认请求不存在或已过期")?;
        let (view, tx) = entry;
        let _ = tx.send(approve);
        Ok(view)
    }

    /// Lists all currently pending pairing confirmation requests.
    pub fn list_pending_pair_requests(&self) -> Vec<PendingPairView> {
        let now_sec = now();
        let Ok(map) = self.pending_pairs.lock() else {
            return Vec::new();
        };
        map.values()
            .map(|(v, _)| v.clone())
            .filter(|v| v.expires_at_sec >= now_sec)
            .collect()
    }

    /// Builds an `ActivePairingView` including a pure-Rust SVG QR code.
    pub fn build_active_pairing_view(
        node: &SyncNode,
        session: &PairingSession,
    ) -> SyncResult<ActivePairingView> {
        let addr = node.local_endpoint_addr();
        let relay_url = addr.relay_urls().next().map(ToString::to_string);
        let direct_addrs: Vec<String> = addr.ip_addrs().map(ToString::to_string).collect();
        let qr_svg = render_qr_svg(&session.uri)?;
        Ok(ActivePairingView {
            uri: session.uri.clone(),
            qr_svg,
            expires_at_sec: session.expires_at_sec,
            node_id: node.node_id().to_string(),
            relay_url,
            direct_addrs,
        })
    }

    /// Returns the full desktop sync status snapshot.
    pub fn status_view(&self, state: &AppState) -> SyncStatusView {
        let device_name = resolve_desktop_device_name(state);
        let (synced_profiles_count, handoff_pending_profile_ids) = {
            if let Ok(lib) = state.library.read() {
                let mut synced = 0usize;
                let mut handoff_ids = Vec::new();
                for p in &lib.profiles {
                    if p.archived || p.trashed > 0 {
                        continue;
                    }
                    if p.sync_to_phone {
                        synced += 1;
                    }
                    if p.phone_handoff_pending {
                        handoff_ids.push(p.id);
                    }
                }
                (synced, handoff_ids)
            } else {
                (0, Vec::new())
            }
        };

        let last_error = self.last_error.lock().ok().and_then(|g| g.clone());
        let pending_pair_requests = self.list_pending_pair_requests();

        if let Some(node) = self.current_node() {
            let addr = node.local_endpoint_addr();
            let relay_url = addr.relay_urls().next().map(ToString::to_string);
            let direct_addrs: Vec<String> = addr.ip_addrs().map(ToString::to_string).collect();
            let active_pairing = node
                .active_pairing_session()
                .and_then(|sess| Self::build_active_pairing_view(&node, &sess).ok());
            SyncStatusView {
                running: true,
                starting: false,
                node_id: node.node_id().to_string(),
                device_name,
                relay_url,
                direct_addrs,
                trusted_peers: node.list_trusted_peers(),
                active_pairing,
                pending_pair_requests,
                synced_profiles_count,
                handoff_pending_profile_ids,
                last_error,
            }
        } else {
            SyncStatusView {
                running: false,
                starting: self.starting.load(Ordering::SeqCst),
                node_id: String::new(),
                device_name,
                relay_url: None,
                direct_addrs: Vec::new(),
                trusted_peers: Vec::new(),
                active_pairing: None,
                pending_pair_requests,
                synced_profiles_count,
                handoff_pending_profile_ids,
                last_error,
            }
        }
    }

    /// Resolves an `EndpointAddr` for dialing a trusted peer by `node_id`, enriched with
    /// cached `TrustedPeer` relay/direct addresses and live Iroh `remote_info`.
    pub async fn resolve_peer_addr(&self, node_id_str: &str) -> SyncResult<EndpointAddr> {
        let id: EndpointId = node_id_str
            .trim()
            .parse()
            .map_err(|_| "无效的对端节点 ID")?;
        if let Some(node) = self.current_node() {
            Ok(node.resolve_peer_addr(id).await)
        } else {
            Ok(EndpointAddr::new(id))
        }
    }

    /// Async graceful shutdown: awaits Iroh endpoint close so all handles release deterministically.
    pub async fn stop(&self) {
        if let Ok(mut pending) = self.pending_pairs.lock() {
            for (_, (_, tx)) in pending.drain() {
                let _ = tx.send(false);
            }
        }
        if let Some(t) = self.readers.lock().or_recover().take() {
            t.abort()
        }
        self.proxy_pool.shutdown_all();
        if let Some(node) = self.node.lock().ok().and_then(|mut g| g.take()) {
            node.close().await;
        }
    }

    /// Cleanly cancels pending pairing requests, shuts down pooled proxy bridges, and closes Iroh.
    pub fn shutdown_sync(&self) {
        if let Ok(mut pending) = self.pending_pairs.lock() {
            for (_, (_, tx)) in pending.drain() {
                let _ = tx.send(false);
            }
        }
        if let Some(t) = self.readers.lock().or_recover().take() {
            t.abort()
        }
        self.proxy_pool.shutdown_all();
        if let Some(node) = self.node.lock().ok().and_then(|mut g| g.take()) {
            // Fire-and-forget close on current tokio runtime if available, otherwise spawn short helper.
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    node.close().await;
                });
            } else {
                let _ = std::thread::Builder::new()
                    .name("sync-shutdown".into())
                    .spawn(move || {
                        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        {
                            rt.block_on(async move {
                                let _ = tokio::time::timeout(Duration::from_secs(3), node.close())
                                    .await;
                            });
                        }
                    });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_svg_renders_valid_vector_markup() -> SyncResult<()> {
        let svg =
            render_qr_svg("lumapocket://pair/v2?node=abc&code=12345678901234567890123456789012")?;
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
        assert!(svg.contains("<svg") && svg.contains("</svg>"));
        assert!(svg.contains("<path"));
        Ok(())
    }
}
