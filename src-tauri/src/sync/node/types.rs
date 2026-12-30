use crate::sync::framing::SyncResult;
use iroh::endpoint::{Connection, RelayMode};
use iroh::{Endpoint, EndpointId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::task::JoinHandle;

/// ALPN for initial QR-code pairing handshake (ONLY ALPN reachable by untrusted peers).
pub const ALPN_PAIR: &[u8] = b"/lumapocket/pair/1";
/// ALPN for length-prefixed UTF-8 JSON-RPC 2.0 channel (trusted peers only).
pub const ALPN_RPC: &[u8] = b"/lumapocket/rpc/1";
/// ALPN for peer-to-PC proxy tunnel (trusted peers only).
pub const ALPN_PROXY: &[u8] = b"/lumapocket/proxy/1";
/// ALPN for resumable ticketed blob transfer (trusted peers only).
pub const ALPN_EVENTS: &[u8] = b"/lumapocket/events/1";
pub const ALPN_BLOB: &[u8] = b"/lumapocket/blob/1";

/// One-time pairing session lifetime in seconds (5 minutes).
pub const PAIRING_TTL_SECS: u64 = 5 * 60;
/// Length of the CSPRNG one-time pairing code.
pub const PAIRING_CODE_LEN: usize = 32;
/// Maximum failed pairing attempts allowed against a single pairing session before revocation.
pub(super) const MAX_PAIRING_ATTEMPTS: u32 = 5;
/// Maximum persisted direct socket addresses cached per trusted peer.
pub(super) const MAX_PERSISTED_DIRECT_ADDRS: usize = 8;

pub(super) const IDENTITY_FILE_NAME: &str = "identity.json";
pub(super) const PEERS_FILE_NAME: &str = "trusted_peers.json";
pub(super) const CODE_ALPHABET: &[u8; 62] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Close code sent for an unsupported ALPN.
pub const CLOSE_CODE_UNSUPPORTED_ALPN: u32 = 404;

/// A trusted peer persisted in the local whitelist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrustedPeer {
    pub node_id: String,
    pub name: String,
    pub platform: String,
    pub paired_at_ms: i64,
    pub last_seen_ms: i64,
    #[serde(default, rename = "relayUrl")]
    pub relay_url: Option<String>,
    #[serde(default, rename = "directAddrs")]
    pub direct_addrs: Vec<String>,
}

/// Active 5-minute CSPRNG one-time pairing session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSession {
    pub code: String,
    pub expires_at_sec: u64,
    pub uri: String,
}

#[derive(Debug, Clone)]
pub(super) struct ActivePairingState {
    pub(super) session: PairingSession,
    pub(super) failed_attempts: u32,
}

/// Parsed fields of a `lumapocket://pair/v2?...` QR URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPairingUri {
    pub node_id: EndpointId,
    pub code: String,
    pub relay_url: Option<String>,
    pub addrs: Vec<SocketAddr>,
    pub name: String,
    pub expires_at_sec: u64,
}

/// JSON-RPC 2.0 request frame (SYNC_PROTOCOL_V2.md §4.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

/// JSON-RPC 2.0 structured error payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

/// JSON-RPC 2.0 response frame (SYNC_PROTOCOL_V2.md §4.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    pub fn ok(id: impl Into<String>, result: serde_json::Value) -> Self {
        Self {
            id: id.into(),
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: impl Into<String>, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            ok: false,
            result: None,
            error: Some(RpcError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

/// Payload sent by a connecting peer on `/lumapocket/pair/1`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequest {
    pub code: String,
    pub name: String,
    pub platform: String,
    #[serde(default, rename = "relayUrl")]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub addrs: Vec<String>,
}

/// Payload returned by the host on `/lumapocket/pair/1`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

/// Details passed to the host confirmation hook when a peer submits a valid pairing code.
#[derive(Debug, Clone)]
pub struct PendingPairRequest {
    pub remote_node_id: EndpointId,
    pub name: String,
    pub platform: String,
}

/// Async host-side confirmation hook for pairing requests (UI prompt in production, hook in tests).
pub type PairConfirmHook =
    Arc<dyn Fn(PendingPairRequest) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// Optional custom RPC dispatcher hook for higher-level methods (Step 1B/1C).
pub type RpcMethodHandler = Arc<
    dyn Fn(EndpointId, RpcRequest) -> Pin<Box<dyn Future<Output = Option<RpcResponse>> + Send>>
        + Send
        + Sync,
>;

/// Optional handler for authenticated `/lumapocket/proxy/1` tunnel connections (Step 1C).
pub type ProxyConnectionHandler =
    Arc<dyn Fn(EndpointId, Connection) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Optional handler for authenticated `/lumapocket/blob/1` resumable blob transfers (Phase 2).
pub type BlobConnectionHandler =
    Arc<dyn Fn(EndpointId, Connection) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Configuration for starting a [`SyncNode`].
pub struct SyncNodeConfig {
    pub events: Arc<crate::sync::event_bus::EventBus>,
    pub storage_dir: PathBuf,
    pub device_name: String,
    pub local_only: bool,
    pub relay_mode: RelayMode,
    pub pair_confirm: Option<PairConfirmHook>,
    pub rpc_handler: Option<RpcMethodHandler>,
    pub proxy_handler: Option<ProxyConnectionHandler>,
    pub blob_handler: Option<BlobConnectionHandler>,
}

impl SyncNodeConfig {
    /// Production configuration for desktop host (IPv4 + IPv6 + Iroh relays).
    pub fn desktop(storage_dir: PathBuf, device_name: impl Into<String>) -> Self {
        Self {
            storage_dir,
            device_name: device_name.into(),
            local_only: false,
            relay_mode: RelayMode::Default,
            pair_confirm: None,
            rpc_handler: None,
            proxy_handler: None,
            blob_handler: None,
            events: Default::default(),
        }
    }

    /// Hermetic loopback-only configuration (127.0.0.1:0, no external relay) for tests.
    pub fn loopback(storage_dir: PathBuf, device_name: impl Into<String>) -> Self {
        Self {
            storage_dir,
            device_name: device_name.into(),
            local_only: true,
            relay_mode: RelayMode::Disabled,
            pair_confirm: None,
            rpc_handler: None,
            proxy_handler: None,
            blob_handler: None,
            events: Default::default(),
        }
    }
}

pub(super) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(super) struct SyncShared {
    pub(super) peer_writer: crate::core::transaction::Gate,
    pub(super) peers_changed: tokio::sync::Notify,
    pub(super) revocations: tokio::sync::broadcast::Sender<EndpointId>,
    #[cfg(test)]
    pub(super) accepted_rpc: Mutex<Vec<Connection>>,
    pub(super) events: Arc<crate::sync::event_bus::EventBus>,
    pub(super) device_name: String,
    pub(super) peers_path: PathBuf,
    pub(super) trusted_peers: Arc<RwLock<HashMap<EndpointId, TrustedPeer>>>,
    pub(super) active_pairing: Mutex<Option<ActivePairingState>>,
    pub(super) pair_confirm: Option<PairConfirmHook>,
    pub(super) rpc_handler: Option<RpcMethodHandler>,
    pub(super) proxy_handler: Option<ProxyConnectionHandler>,
    pub(super) blob_handler: Option<BlobConnectionHandler>,
}

#[derive(Default)]
pub(super) struct RpcSlot {
    pub(super) dial: Arc<tokio::sync::Mutex<()>>,
    pub(super) live: Option<Arc<Connection>>,
}

#[derive(Default)]
pub(super) struct RpcPool {
    pub(super) closed: bool,
    pub(super) slots: HashMap<EndpointId, RpcSlot>,
}

impl RpcPool {
    pub(super) fn invalidate(&mut self, peer: Option<&EndpointId>) {
        self.slots.retain(|id, slot| {
            if peer.is_some_and(|target| target != id) {
                return true;
            }
            if let Some(conn) = slot.live.take() {
                conn.close(0u32.into(), b"rpc invalidated");
            }
            false
        });
    }

    // The gate doubles as the generation token. An in-flight dial cannot
    // repopulate a slot after unpair, transport reset or shutdown.
    pub(super) fn current(
        &mut self,
        peer: EndpointId,
        gate: &Arc<tokio::sync::Mutex<()>>,
    ) -> SyncResult<&mut RpcSlot> {
        self.slots
            .get_mut(&peer)
            .filter(|slot| Arc::ptr_eq(&slot.dial, gate))
            .ok_or_else(|| "RPC transport reset".into())
    }
}

/// Running LumaPocket Sync v2.0 Iroh node.
pub struct SyncNode {
    pub local_only: bool,
    pub(in crate::sync) inbound_events: Mutex<HashMap<EndpointId, crate::sync::event_bus::Cursor>>,
    pub(super) rpc: Mutex<RpcPool>,
    pub(super) endpoint: Endpoint,
    pub(super) shared: Arc<SyncShared>,
    pub(super) accept_task: Mutex<Option<JoinHandle<()>>>,
}
