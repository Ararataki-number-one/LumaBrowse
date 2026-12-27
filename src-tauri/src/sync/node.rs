//! LumaPocket Sync v2.0 Iroh transport node, DPAPI identity storage, pairing, and JSON-RPC framing.

use crate::core::RecoverLock;
use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::str::FromStr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zeroize::{Zeroize, Zeroizing};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use getrandom::rand_core::TryRng;
use iroh::address_lookup::{DnsAddressLookup, PkarrPublisher, PkarrResolver};
use iroh::endpoint::{
    AfterHandshakeOutcome, Connection, EndpointHooks, RelayMode, Side, TransportAddrUsage, presets,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey, TransportAddr};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::task::JoinHandle;
use url::{Url, form_urlencoded};

use crate::core::vault;
use crate::sync::crypto_provider::pure_rust_quic_crypto_provider;

pub type SyncResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// ALPN for initial QR-code pairing handshake (ONLY ALPN reachable by untrusted peers).
pub const ALPN_PAIR: &[u8] = b"/lumapocket/pair/1";
/// ALPN for length-prefixed UTF-8 JSON-RPC 2.0 channel (trusted peers only).
pub const ALPN_RPC: &[u8] = b"/lumapocket/rpc/1";
/// ALPN for peer-to-PC proxy tunnel (trusted peers only).
pub const ALPN_PROXY: &[u8] = b"/lumapocket/proxy/1";
/// ALPN for resumable ticketed blob transfer (trusted peers only).
pub const ALPN_EVENTS: &[u8] = b"/lumapocket/events/1";
pub const ALPN_BLOB: &[u8] = b"/lumapocket/blob/1";

/// Maximum permitted length for a single framed RPC message (8 MiB per SYNC_PROTOCOL_V2.md §3.2).
pub const MAX_RPC_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// One-time pairing session lifetime in seconds (5 minutes).
pub const PAIRING_TTL_SECS: u64 = 5 * 60;
/// Length of the CSPRNG one-time pairing code.
pub const PAIRING_CODE_LEN: usize = 32;
/// Maximum failed pairing attempts allowed against a single pairing session before revocation.
const MAX_PAIRING_ATTEMPTS: u32 = 5;
/// Maximum persisted direct socket addresses cached per trusted peer.
const MAX_PERSISTED_DIRECT_ADDRS: usize = 8;

const IDENTITY_FILE_NAME: &str = "identity.json";
const PEERS_FILE_NAME: &str = "trusted_peers.json";
const CODE_ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Close code sent when an untrusted peer attempts a non-pairing ALPN.
pub const CLOSE_CODE_UNTRUSTED: u32 = 403;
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
struct ActivePairingState {
    session: PairingSession,
    failed_attempts: u32,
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
    pub events: Arc<super::events::EventBus>,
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

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredIdentity {
    version: u32,
    node_id: String,
    encrypted_secret_key: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPeers {
    version: u32,
    peers: Vec<TrustedPeer>,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Constant-time byte slice equality check for pairing code verification.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Generates a 32-character CSPRNG one-time pairing code (~190.5 bits of entropy).
pub fn generate_pairing_code() -> SyncResult<String> {
    let mut rng = getrandom::SysRng;
    let mut code = String::with_capacity(PAIRING_CODE_LEN);
    let mut buf = [0u8; 64];
    // 248 = 62 * 4 -> unbiased rejection sampling over 62-char URL-safe alphabet
    const REJECT_THRESHOLD: u8 = 248;

    while code.len() < PAIRING_CODE_LEN {
        rng.try_fill_bytes(&mut buf)
            .map_err(|e| format!("CSPRNG failure: {e}"))?;
        for &byte in &buf {
            if byte < REJECT_THRESHOLD {
                code.push(CODE_ALPHABET[(byte % 62) as usize] as char);
                if code.len() == PAIRING_CODE_LEN {
                    break;
                }
            }
        }
    }
    Ok(code)
}

/// Builds a pairing QR URI per `SYNC_PROTOCOL_V2.md` §3.3.
pub fn build_pairing_uri(
    node_id: &EndpointId,
    code: &str,
    relay_url: Option<&str>,
    addrs: &[SocketAddr],
    device_name: &str,
    expires_at_sec: u64,
) -> String {
    let addrs_csv = addrs
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("node", &node_id.to_string())
        .append_pair("code", code)
        .append_pair("relay", relay_url.unwrap_or(""))
        .append_pair("addrs", &addrs_csv)
        .append_pair("name", device_name)
        .append_pair("exp", &expires_at_sec.to_string())
        .finish();
    format!("lumapocket://pair/v2?{query}")
}

/// Parses and validates a `lumapocket://pair/v2?...` QR URI.
pub fn parse_pairing_uri(uri: &str) -> SyncResult<ParsedPairingUri> {
    let parsed = Url::parse(uri)?;
    if parsed.scheme() != "lumapocket"
        || parsed.host_str() != Some("pair")
        || parsed.path() != "/v2"
    {
        return Err("invalid lumapocket pairing URI scheme/path".into());
    }

    let mut node = None;
    let mut code = None;
    let mut relay = None;
    let mut addrs_raw = None;
    let mut name = None;
    let mut exp = None;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "node" => node = Some(v.into_owned()),
            "code" => code = Some(v.into_owned()),
            "relay" => {
                if !v.is_empty() {
                    relay = Some(v.into_owned());
                }
            }
            "addrs" => addrs_raw = Some(v.into_owned()),
            "name" => name = Some(v.into_owned()),
            "exp" => exp = Some(v.into_owned()),
            _ => {}
        }
    }

    let node_str = node.ok_or("missing node parameter in pairing URI")?;
    let node_id = EndpointId::from_str(&node_str)?;
    let code = code
        .filter(|c| c.len() == PAIRING_CODE_LEN)
        .ok_or("missing or invalid pairing code in URI")?;
    let name = name.unwrap_or_else(|| "LumaBrowse".to_owned());
    let expires_at_sec: u64 = exp.ok_or("missing exp parameter in pairing URI")?.parse()?;

    let mut addrs = Vec::new();
    if let Some(csv) = addrs_raw {
        for part in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(addr) = SocketAddr::from_str(part) {
                addrs.push(addr);
            }
        }
    }

    Ok(ParsedPairingUri {
        node_id,
        code,
        relay_url: relay,
        addrs,
        name,
        expires_at_sec,
    })
}

/// Saves an Ed25519 `iroh::SecretKey` encrypted at rest with Windows DPAPI (`dpapi:v1:`).
pub fn save_secret_key_dpapi(path: &Path, secret_key: &SecretKey) -> SyncResult<()> {
    let mut raw = secret_key.to_bytes();
    let encoded_plain = Zeroizing::new(STANDARD.encode(raw.as_slice()));
    raw.zeroize();

    let protected = vault::protect_string(&encoded_plain)?;
    if !vault::is_protected(&protected) {
        return Err("DPAPI protection failed to produce protected prefix".into());
    }

    let stored = StoredIdentity {
        version: 1,
        node_id: secret_key.public().to_string(),
        encrypted_secret_key: protected,
    };
    let json = serde_json::to_vec_pretty(&stored)?;
    crate::core::storage::atomic_write(path, &json)
}

/// Loads an Ed25519 `iroh::SecretKey` from a DPAPI-protected identity file.
///
/// Rejects any file whose `encryptedSecretKey` is missing the `dpapi:v1:` prefix.
pub fn load_secret_key_dpapi(path: &Path) -> SyncResult<SecretKey> {
    let raw = std::fs::read_to_string(path)?;
    let stored: StoredIdentity = serde_json::from_str(&raw)?;
    if !vault::is_protected(&stored.encrypted_secret_key) {
        return Err("refusing to load unencrypted sync identity secret key".into());
    }
    let plain_b64 = Zeroizing::new(vault::unprotect_string(&stored.encrypted_secret_key)?);
    let mut decoded = STANDARD.decode(plain_b64.trim())?;
    let result = (|| -> SyncResult<SecretKey> {
        let arr: &[u8; 32] = decoded
            .as_slice()
            .try_into()
            .map_err(|_| "invalid Ed25519 secret key length")?;
        let key = SecretKey::from_bytes(arr);
        if key.public().to_string() != stored.node_id {
            return Err("sync identity node_id does not match decrypted secret key".into());
        }
        Ok(key)
    })();
    decoded.zeroize();
    result
}

/// Loads the persisted DPAPI-encrypted `SecretKey` or generates and saves a new one.
pub fn load_or_create_secret_key(storage_dir: &Path) -> SyncResult<SecretKey> {
    let path = storage_dir.join(IDENTITY_FILE_NAME);
    if path.exists() {
        return load_secret_key_dpapi(&path);
    }
    let mut key_bytes = [0u8; 32];
    getrandom::SysRng
        .try_fill_bytes(&mut key_bytes)
        .map_err(|e| format!("CSPRNG failure generating Ed25519 key: {e}"))?;
    let key = SecretKey::from_bytes(&key_bytes);
    key_bytes.zeroize();
    save_secret_key_dpapi(&path, &key)?;
    Ok(key)
}

fn sanitize_relay_url(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    RelayUrl::from_str(trimmed).ok().map(|u| u.to_string())
}

fn merge_direct_addrs(primary: &[String], secondary: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(MAX_PERSISTED_DIRECT_ADDRS);
    for raw in primary.iter().chain(secondary.iter()) {
        let trimmed = raw.trim();
        let Ok(sock) = SocketAddr::from_str(trimmed) else {
            continue;
        };
        if sock.ip().is_unspecified() {
            continue;
        }
        let normalized = sock.to_string();
        if !out.contains(&normalized) {
            out.push(normalized);
            if out.len() >= MAX_PERSISTED_DIRECT_ADDRS {
                break;
            }
        }
    }
    out
}

async fn collect_observed_peer_addrs(
    endpoint: &Endpoint,
    conn: &Connection,
    remote_id: EndpointId,
    hint_relay_url: Option<&str>,
    hint_addrs: &[String],
) -> (Option<String>, Vec<String>) {
    let mut relay = sanitize_relay_url(hint_relay_url);
    let mut live_ips = Vec::new();

    for path in conn.paths().iter() {
        match path.remote_addr() {
            TransportAddr::Ip(sock) if !sock.ip().is_unspecified() => {
                live_ips.push(sock.to_string());
            }
            TransportAddr::Relay(url) if relay.is_none() => {
                relay = Some(url.to_string());
            }
            _ => {}
        }
    }

    let mut active_remote_ips = Vec::new();
    let mut inactive_remote_ips = Vec::new();
    if let Some(info) = endpoint.remote_info(remote_id).await {
        for addr_info in info.into_addrs() {
            let is_active = matches!(addr_info.usage(), TransportAddrUsage::Active);
            match addr_info.into_addr() {
                TransportAddr::Ip(sock) if !sock.ip().is_unspecified() => {
                    if is_active {
                        active_remote_ips.push(sock.to_string());
                    } else {
                        inactive_remote_ips.push(sock.to_string());
                    }
                }
                TransportAddr::Relay(url) if relay.is_none() => {
                    relay = Some(url.to_string());
                }
                _ => {}
            }
        }
    }

    let mut primary = Vec::new();
    primary.extend(hint_addrs.iter().cloned());
    primary.extend(live_ips);
    primary.extend(active_remote_ips);

    let merged = merge_direct_addrs(&primary, &inactive_remote_ips);
    (relay, merged)
}

pub(crate) fn should_start_transport(data_dir: &Path) -> bool {
    // Preserve startup error reporting for unreadable trust stores.
    load_trusted_peers(&data_dir.join("sync").join(PEERS_FILE_NAME))
        .map(|p| !p.is_empty())
        .unwrap_or(true)
}

fn load_trusted_peers(path: &Path) -> SyncResult<HashMap<EndpointId, TrustedPeer>> {
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let raw = std::fs::read_to_string(path)?;
    let stored: StoredPeers = serde_json::from_str(&raw)?;
    let mut map = HashMap::with_capacity(stored.peers.len());
    for peer in stored.peers {
        if let Ok(id) = EndpointId::from_str(&peer.node_id) {
            map.insert(id, peer);
        }
    }
    Ok(map)
}

fn save_trusted_peers(path: &Path, peers: &HashMap<EndpointId, TrustedPeer>) -> SyncResult<()> {
    let mut list: Vec<TrustedPeer> = peers.values().cloned().collect();
    list.sort_by(|a, b| a.node_id.cmp(&b.node_id));
    let stored = StoredPeers {
        version: 1,
        peers: list,
    };
    let json = serde_json::to_vec_pretty(&stored)?;
    crate::core::storage::atomic_write(path, &json)
}

/// Writes a length-prefixed (`u32 BE`) frame, enforcing `1 <= len <= MAX_RPC_FRAME_BYTES`.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, payload: &[u8]) -> SyncResult<()> {
    if payload.is_empty() {
        return Err("refusing to write empty RPC frame".into());
    }
    if payload.len() > MAX_RPC_FRAME_BYTES {
        return Err(format!(
            "RPC frame size {} exceeds maximum {} bytes",
            payload.len(),
            MAX_RPC_FRAME_BYTES
        )
        .into());
    }
    let len_be = (payload.len() as u32).to_be_bytes();
    writer.write_all(&len_be).await?;
    writer.write_all(payload).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads a length-prefixed (`u32 BE`) frame, enforcing `1 <= len <= MAX_RPC_FRAME_BYTES`
/// BEFORE allocating the payload buffer.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> SyncResult<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 {
        return Err("received empty RPC frame".into());
    }
    if len > MAX_RPC_FRAME_BYTES {
        return Err(format!(
            "incoming RPC frame size {} exceeds maximum {} bytes",
            len, MAX_RPC_FRAME_BYTES
        )
        .into());
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    Ok(buf)
}

/// Serializes `value` as UTF-8 JSON and writes it as a length-prefixed frame.
pub async fn write_json_frame<W: AsyncWrite + Unpin, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> SyncResult<()> {
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(value)?);
    tokio::time::timeout(Duration::from_secs(30), write_frame(writer, &bytes)).await?
}

/// Reads a length-prefixed UTF-8 JSON frame and deserializes it as `T`.
pub async fn read_json_frame<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    reader: &mut R,
) -> SyncResult<T> {
    let bytes = zeroize::Zeroizing::new(read_frame(reader).await?);
    let text = std::str::from_utf8(&bytes)?;
    Ok(serde_json::from_str(text)?)
}

/// Handshake-level security gate rejecting any untrusted `EndpointId` on every ALPN except `/lumapocket/pair/1`.
#[derive(Debug)]
struct TrustGateHook {
    trusted_peers: Arc<RwLock<HashMap<EndpointId, TrustedPeer>>>,
}

impl EndpointHooks for TrustGateHook {
    async fn after_handshake<'a>(&'a self, conn: &'a Connection) -> AfterHandshakeOutcome {
        if conn.side() == Side::Client {
            return AfterHandshakeOutcome::Accept;
        }
        if conn.alpn() == ALPN_PAIR {
            return AfterHandshakeOutcome::Accept;
        }
        let remote_id = conn.remote_id();
        let is_trusted = self
            .trusted_peers
            .read()
            .map(|guard| guard.contains_key(&remote_id))
            .unwrap_or(false);
        if is_trusted {
            AfterHandshakeOutcome::Accept
        } else {
            AfterHandshakeOutcome::Reject {
                error_code: CLOSE_CODE_UNTRUSTED.into(),
                reason: b"untrusted peer".to_vec(),
            }
        }
    }
}

struct SyncShared {
    peers_changed: tokio::sync::Notify,
    #[cfg(test)]
    accepted_rpc: Mutex<Vec<Connection>>,
    events: Arc<super::events::EventBus>,
    device_name: String,
    peers_path: PathBuf,
    trusted_peers: Arc<RwLock<HashMap<EndpointId, TrustedPeer>>>,
    active_pairing: Mutex<Option<ActivePairingState>>,
    pair_confirm: Option<PairConfirmHook>,
    rpc_handler: Option<RpcMethodHandler>,
    proxy_handler: Option<ProxyConnectionHandler>,
    blob_handler: Option<BlobConnectionHandler>,
}

impl SyncShared {
    fn is_trusted(&self, id: &EndpointId) -> bool {
        self.trusted_peers
            .read()
            .map(|guard| guard.contains_key(id))
            .unwrap_or(false)
    }

    fn add_trusted_peer(&self, id: EndpointId, peer: TrustedPeer) -> SyncResult<()> {
        let mut guard = self
            .trusted_peers
            .write()
            .map_err(|_| "trusted_peers lock poisoned")?;
        let previous = guard.insert(id, peer);
        if let Err(err) = save_trusted_peers(&self.peers_path, &guard) {
            if let Some(old) = previous {
                guard.insert(id, old);
            } else {
                guard.remove(&id);
            }
            return Err(err);
        }
        self.peers_changed.notify_one();
        Ok(())
    }

    fn remove_trusted_peer(&self, id: &EndpointId) -> SyncResult<bool> {
        let mut guard = self
            .trusted_peers
            .write()
            .map_err(|_| "trusted_peers lock poisoned")?;
        let Some(old) = guard.remove(id) else {
            return Ok(false);
        };
        if let Err(err) = save_trusted_peers(&self.peers_path, &guard) {
            guard.insert(*id, old);
            return Err(err);
        }
        self.peers_changed.notify_one();
        Ok(true)
    }

    fn touch_peer_seen_with_addrs(
        &self,
        id: &EndpointId,
        observed_relay: Option<String>,
        observed_addrs: Vec<String>,
    ) {
        if let Ok(mut guard) = self.trusted_peers.write()
            && let Some(peer) = guard.get_mut(id)
        {
            peer.last_seen_ms = now_unix_ms();
            if let Some(relay) = observed_relay {
                peer.relay_url = Some(relay);
            }
            if !observed_addrs.is_empty() {
                peer.direct_addrs = merge_direct_addrs(&observed_addrs, &peer.direct_addrs);
            }
            let _ = save_trusted_peers(&self.peers_path, &guard);
        }
    }

    fn device_info_payload(&self, host_id: EndpointId) -> serde_json::Value {
        serde_json::json!({
            "nodeId": host_id.to_string(),
            "deviceName": self.device_name,
            "platform": "windows",
            "appName": "LumaBrowse",
            "appVersion": env!("CARGO_PKG_VERSION"),
            "protocolVersion": "2.0",
            "capabilities": [
                "synced_browser",
                "proxy_tunnel",
                "vault_sync",
                "lpenv_v2",
                "remote_download",
                "file_transfer",
                "bento_sync",
                "inbox_send",
                "remote_tabs", "pc_control", "apollo_companion", "scrcpy_companion", "cloud_sync_age","events_stream","ai_quota_radar","ai_quota_v2","pc_health","batch_group","link_diagnostics"
            ],
            "capabilityMap": {
                "synced_browser": true,
                "proxy_tunnel": true,
                "vault_sync": true,
                "lpenv_v2": true,
                "remote_download": true,
                "file_transfer": true,
                "bento_sync": true,
                "inbox_send": true,
                "remote_tabs": true,
                "pc_control":true,"apollo_companion":true,"scrcpy_companion":true,"cloud_sync_age":true,"events_stream":true,"ai_quota_radar":true,"ai_quota_v2":true,"pc_health":true,"batch_group":true,"link_diagnostics":true
            }
        })
    }
}

#[derive(Default)]
struct RpcSlot {
    dial: Arc<tokio::sync::Mutex<()>>,
    live: Option<Arc<Connection>>,
}

#[derive(Default)]
struct RpcPool {
    closed: bool,
    slots: HashMap<EndpointId, RpcSlot>,
}

impl RpcPool {
    fn invalidate(&mut self, peer: Option<&EndpointId>) {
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
    fn current(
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

impl SyncNode {
    pub(super) fn reset_rpc(&self) {
        self.rpc.lock().or_recover().invalidate(None);
    }

    pub async fn rpc_call(
        &self,
        peer_id: EndpointId,
        req: &RpcRequest,
        timeout: Duration,
    ) -> SyncResult<RpcResponse> {
        self.rpc_with_connection(peer_id, req, timeout)
            .await
            .map(|(resp, _)| resp)
    }

    pub(super) async fn rpc_with_connection(
        &self,
        peer: EndpointId,
        req: &RpcRequest,
        timeout: Duration,
    ) -> SyncResult<(RpcResponse, Arc<Connection>)> {
        let deadline = tokio::time::Instant::now()
            .checked_add(timeout)
            .ok_or("invalid RPC timeout")?;
        let gate = {
            let mut pool = self.rpc.lock().or_recover();
            if pool.closed || !self.is_trusted(&peer) {
                return Err("RPC unavailable or peer untrusted".into());
            }
            pool.slots.entry(peer).or_default().dial.clone()
        };
        let payload = zeroize::Zeroizing::new(serde_json::to_vec(req)?);
        if payload.len() > MAX_RPC_FRAME_BYTES {
            return Err("RPC request too large".into());
        }
        let mut retried = false;
        loop {
            let guard = tokio::time::timeout_at(deadline, gate.lock()).await?;
            let cached = self
                .rpc
                .lock()
                .or_recover()
                .current(peer, &gate)?
                .live
                .clone();
            let reused = cached.is_some();
            let conn = if let Some(c) = cached {
                c
            } else {
                let c = Arc::new(
                    tokio::time::timeout_at(deadline, async {
                        self.endpoint
                            .connect(self.resolve_peer_addr(peer).await, ALPN_RPC)
                            .await
                    })
                    .await??,
                );
                let mut pool = self.rpc.lock().or_recover();
                let Ok(slot) = pool.current(peer, &gate) else {
                    c.close(0u32.into(), b"rpc invalidated");
                    return Err("RPC transport reset".into());
                };
                slot.live = Some(c.clone());
                c
            };
            drop(guard);
            let result = tokio::time::timeout_at(deadline, async {
                let (mut send, mut recv) = conn.open_bi().await?;
                write_frame(&mut send, &payload).await?;
                send.finish()?;
                read_json_frame::<_, RpcResponse>(&mut recv).await
            })
            .await;
            let err = match result {
                Ok(Ok(resp)) => return Ok((resp, conn)),
                Ok(Err(e)) => e,
                Err(e) => e.into(),
            };
            // A lagging failed stream must never evict a newer connection.
            let mut pool = self.rpc.lock().or_recover();
            let slot = pool.current(peer, &gate)?;
            if slot.live.as_ref().is_some_and(|c| Arc::ptr_eq(c, &conn)) {
                slot.live.take();
                // Other in-flight streams may still be healthy. Drop the last
                // reference naturally when they finish.
            }
            if retried || !reused || tokio::time::Instant::now() >= deadline {
                return Err(err);
            }
            retried = true;
        }
    }
}

/// Running LumaPocket Sync v2.0 Iroh node.
pub struct SyncNode {
    pub local_only: bool,
    pub(super) inbound_events: Mutex<HashMap<EndpointId, super::events::Cursor>>,
    rpc: Mutex<RpcPool>,
    endpoint: Endpoint,
    shared: Arc<SyncShared>,
    accept_task: Mutex<Option<JoinHandle<()>>>,
}

impl SyncNode {
    /// Starts a new [`SyncNode`] using pure-Rust QUIC cryptography and DPAPI-protected identity.
    pub async fn start(config: SyncNodeConfig) -> SyncResult<Self> {
        std::fs::create_dir_all(&config.storage_dir)?;
        let secret_key = load_or_create_secret_key(&config.storage_dir)?;
        let peers_path = config.storage_dir.join(PEERS_FILE_NAME);
        let peers_map = load_trusted_peers(&peers_path)?;
        let trusted_peers = Arc::new(RwLock::new(peers_map));

        let mut builder = Endpoint::builder(presets::Empty)
            .crypto_provider(pure_rust_quic_crypto_provider())
            .secret_key(secret_key)
            .alpns(vec![
                ALPN_PAIR.to_vec(),
                ALPN_RPC.to_vec(),
                ALPN_PROXY.to_vec(),
                ALPN_BLOB.to_vec(),
                ALPN_EVENTS.to_vec(),
            ])
            .relay_mode(config.relay_mode)
            .hooks(TrustGateHook {
                trusted_peers: trusted_peers.clone(),
            });

        if config.local_only {
            builder = builder
                .relay_mode(RelayMode::Disabled)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")?;
        } else {
            if rustls::crypto::CryptoProvider::get_default().is_none() {
                let _ = Arc::unwrap_or_clone(pure_rust_quic_crypto_provider()).install_default();
            }
            builder = builder
                .address_lookup(PkarrPublisher::n0_dns())
                .address_lookup(PkarrResolver::n0_dns())
                .address_lookup(DnsAddressLookup::n0_dns());
        }

        let endpoint = builder.bind().await?;

        let shared = Arc::new(SyncShared {
            peers_changed: Default::default(),
            #[cfg(test)]
            accepted_rpc: Mutex::default(),
            device_name: config.device_name,
            peers_path,
            trusted_peers,
            active_pairing: Mutex::new(None),
            pair_confirm: config.pair_confirm,
            rpc_handler: config.rpc_handler,
            proxy_handler: config.proxy_handler,
            blob_handler: config.blob_handler,
            events: config.events,
        });

        let accept_ep = endpoint.clone();
        let accept_shared = shared.clone();
        let handle = tokio::spawn(async move {
            run_accept_loop(accept_ep, accept_shared).await;
        });

        Ok(Self {
            local_only: config.local_only,
            inbound_events: Mutex::default(),
            rpc: Mutex::default(),
            endpoint,
            shared,
            accept_task: Mutex::new(Some(handle)),
        })
    }

    /// Returns this node's cryptographic Ed25519 `EndpointId`.
    pub fn node_id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// Returns the underlying Iroh `Endpoint` (e.g., for outbound dialing).
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// Returns a direct-dial `EndpointAddr` containing currently bound sockets and home relay URLs.
    pub fn local_endpoint_addr(&self) -> EndpointAddr {
        let mut addr = self.endpoint.addr();
        for sock in self.endpoint.bound_sockets() {
            if !sock.ip().is_unspecified() {
                addr.addrs.insert(TransportAddr::Ip(sock));
            }
        }
        addr
    }

    /// Resolves an `EndpointAddr` for dialing a peer by `EndpointId`, enriched with:
    /// 1. Cached `TrustedPeer` `relay_url` and `direct_addrs`,
    /// 2. Live `endpoint.remote_info(id)` addresses if currently known.
    pub async fn resolve_peer_addr(&self, id: EndpointId) -> EndpointAddr {
        let mut addr = EndpointAddr::new(id);

        if let Ok(guard) = self.shared.trusted_peers.read()
            && let Some(peer) = guard.get(&id)
        {
            if let Some(ref relay_str) = peer.relay_url
                && let Ok(relay_url) = RelayUrl::from_str(relay_str.trim())
            {
                addr.addrs.insert(TransportAddr::Relay(relay_url));
            }
            for raw in &peer.direct_addrs {
                if let Ok(sock) = SocketAddr::from_str(raw.trim())
                    && !sock.ip().is_unspecified()
                {
                    addr.addrs.insert(TransportAddr::Ip(sock));
                }
            }
        }

        if let Some(info) = self.endpoint.remote_info(id).await {
            for addr_info in info.into_addrs() {
                match addr_info.into_addr() {
                    TransportAddr::Ip(sock) if sock.ip().is_unspecified() => {}
                    other => {
                        addr.addrs.insert(other);
                    }
                }
            }
        }

        addr
    }

    /// Inserts or updates a trusted peer entry and persists `trusted_peers.json`.
    pub fn upsert_trusted_peer(&self, mut peer: TrustedPeer) -> SyncResult<()> {
        let id = EndpointId::from_str(peer.node_id.trim())?;
        peer.node_id = id.to_string();
        peer.relay_url = sanitize_relay_url(peer.relay_url.as_deref());
        peer.direct_addrs = merge_direct_addrs(&peer.direct_addrs, &[]);
        self.shared.add_trusted_peer(id, peer)
    }

    pub(super) async fn peers_changed(&self) {
        self.shared.peers_changed.notified().await;
    }

    /// Lists all persisted trusted peers.
    pub fn list_trusted_peers(&self) -> Vec<TrustedPeer> {
        let mut peers = self
            .shared
            .trusted_peers
            .read()
            .map(|g| g.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        peers.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        peers
    }

    /// Checks whether a given `EndpointId` is currently trusted.
    pub fn is_trusted(&self, id: &EndpointId) -> bool {
        self.shared.is_trusted(id)
    }

    /// Removes a peer from the trusted whitelist and persists the update.
    pub fn remove_trusted_peer(&self, id: &EndpointId) -> SyncResult<bool> {
        let removed = self.shared.remove_trusted_peer(id);
        self.rpc.lock().or_recover().invalidate(Some(id));
        self.inbound_events.lock().or_recover().remove(id);
        removed
    }

    /// Starts (or rotates) a 5-minute CSPRNG one-time pairing session and builds its QR URI.
    pub fn start_pairing_session(&self) -> SyncResult<PairingSession> {
        let code = generate_pairing_code()?;
        let expires_at_sec = now_unix_secs().saturating_add(PAIRING_TTL_SECS);
        let addr = self.local_endpoint_addr();
        let relay_url = addr.relay_urls().next().map(ToString::to_string);
        let direct_addrs: Vec<SocketAddr> = addr.ip_addrs().copied().collect();

        let uri = build_pairing_uri(
            &self.node_id(),
            &code,
            relay_url.as_deref(),
            &direct_addrs,
            &self.shared.device_name,
            expires_at_sec,
        );
        let session = PairingSession {
            code,
            expires_at_sec,
            uri,
        };
        let mut guard = self
            .shared
            .active_pairing
            .lock()
            .map_err(|_| "active_pairing lock poisoned")?;
        *guard = Some(ActivePairingState {
            session: session.clone(),
            failed_attempts: 0,
        });
        Ok(session)
    }

    /// Returns the currently active pairing session if it has not expired.
    pub fn active_pairing_session(&self) -> Option<PairingSession> {
        let mut guard = self.shared.active_pairing.lock().ok()?;
        let now = now_unix_secs();
        if let Some(state) = guard.as_ref() {
            if now <= state.session.expires_at_sec {
                return Some(state.session.clone());
            }
            *guard = None;
        }
        None
    }

    /// Cancels any active pairing session.
    pub fn cancel_pairing_session(&self) {
        if let Ok(mut guard) = self.shared.active_pairing.lock() {
            *guard = None;
        }
    }

    /// Gracefully closes the Iroh endpoint and waits for the accept loop to stop.
    pub async fn close(&self) {
        {
            let mut pool = self.rpc.lock().or_recover();
            pool.closed = true;
            pool.invalidate(None);
        }
        self.endpoint.close().await;
        let handle = self
            .accept_task
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.await;
        }
    }

    /// Gracefully shuts down the Iroh endpoint and waits for the accept loop to stop.
    pub async fn shutdown(self) {
        self.close().await;
    }
}

async fn run_accept_loop(endpoint: Endpoint, shared: Arc<SyncShared>) {
    let host_id = endpoint.id();
    while let Some(incoming) = endpoint.accept().await {
        let shared = shared.clone();
        let ep = endpoint.clone();
        tokio::spawn(async move {
            let Ok(conn) = incoming.await else {
                return;
            };
            let remote_id = conn.remote_id();
            let alpn = conn.alpn().to_vec();

            if alpn.as_slice() == ALPN_PAIR {
                handle_pair_connection(ep, conn, host_id, shared).await;
                return;
            }

            // Defense in depth: verify trust again even though TrustGateHook already enforced it.
            if !shared.is_trusted(&remote_id) {
                conn.close(CLOSE_CODE_UNTRUSTED.into(), b"untrusted peer");
                return;
            }

            let (observed_relay, observed_addrs) =
                collect_observed_peer_addrs(&ep, &conn, remote_id, None, &[]).await;
            shared.touch_peer_seen_with_addrs(&remote_id, observed_relay, observed_addrs);

            match alpn.as_slice() {
                ALPN_EVENTS => {
                    let _ = shared
                        .events
                        .serve(conn, || shared.is_trusted(&remote_id))
                        .await;
                }
                ALPN_RPC => {
                    #[cfg(test)]
                    shared.accepted_rpc.lock().or_recover().push(conn.clone());
                    handle_rpc_connection(conn, host_id, remote_id, shared).await
                }
                ALPN_PROXY => {
                    if let Some(handler) = &shared.proxy_handler {
                        (handler)(remote_id, conn).await;
                    } else {
                        handle_proxy_connection(conn, remote_id).await;
                    }
                }
                ALPN_BLOB => {
                    if let Some(handler) = &shared.blob_handler {
                        (handler)(remote_id, conn).await;
                    } else {
                        handle_blob_unconfigured(conn, remote_id).await;
                    }
                }
                _ => {
                    conn.close(CLOSE_CODE_UNSUPPORTED_ALPN.into(), b"unsupported alpn");
                }
            }
        });
    }
}

async fn handle_pair_connection(
    endpoint: Endpoint,
    conn: Connection,
    host_id: EndpointId,
    shared: Arc<SyncShared>,
) {
    let remote_id = conn.remote_id();
    let Ok((mut send, mut recv)) = conn.accept_bi().await else {
        return;
    };

    let req: PairRequest = match read_json_frame(&mut recv).await {
        Ok(r) => r,
        Err(err) => {
            let _ = write_json_frame(
                &mut send,
                &PairResponse {
                    ok: false,
                    node_id: None,
                    device_name: None,
                    error: Some(RpcError {
                        code: "invalid_request".to_owned(),
                        message: err.to_string(),
                    }),
                },
            )
            .await;
            let _ = send.finish();
            return;
        }
    };

    // Validate active pairing session + TTL + constant-time code match.
    let validation: Result<(), (&'static str, &'static str)> = {
        let mut guard = match shared.active_pairing.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let now = now_unix_secs();
        match guard.as_mut() {
            None => Err(("no_active_pairing", "No active pairing session on host")),
            Some(state) if now > state.session.expires_at_sec => {
                *guard = None;
                Err(("pairing_expired", "Pairing session has expired"))
            }
            Some(state) => {
                if constant_time_eq(req.code.as_bytes(), state.session.code.as_bytes()) {
                    Ok(())
                } else {
                    state.failed_attempts = state.failed_attempts.saturating_add(1);
                    if state.failed_attempts >= MAX_PAIRING_ATTEMPTS {
                        *guard = None;
                    }
                    Err(("invalid_code", "Invalid pairing code"))
                }
            }
        }
    };

    if let Err((code, msg)) = validation {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: code.to_owned(),
                    message: msg.to_owned(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        conn.closed().await;
        return;
    }

    let pending = PendingPairRequest {
        remote_node_id: remote_id,
        name: req.name.clone(),
        platform: req.platform.clone(),
    };
    let approved = match &shared.pair_confirm {
        Some(hook) => (hook)(pending).await,
        None => false, // Fail-closed if no confirmation hook is installed.
    };

    if !approved {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: "pairing_rejected".to_owned(),
                    message: "Host rejected pairing request".to_owned(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        conn.closed().await;
        return;
    }

    // Consume one-time pairing session atomically so it can never be replayed.
    let consumed_ok = {
        let mut guard = match shared.active_pairing.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let now = now_unix_secs();
        match guard.as_ref() {
            Some(state)
                if now <= state.session.expires_at_sec
                    && constant_time_eq(req.code.as_bytes(), state.session.code.as_bytes()) =>
            {
                *guard = None;
                true
            }
            _ => false,
        }
    };

    if !consumed_ok {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: "pairing_expired".to_owned(),
                    message: "Pairing session was already consumed or expired".to_owned(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        conn.closed().await;
        return;
    }

    let (relay_url, direct_addrs) = collect_observed_peer_addrs(
        &endpoint,
        &conn,
        remote_id,
        req.relay_url.as_deref(),
        &req.addrs,
    )
    .await;

    let now_ms = now_unix_ms();
    let peer = TrustedPeer {
        node_id: remote_id.to_string(),
        name: req.name,
        platform: req.platform,
        paired_at_ms: now_ms,
        last_seen_ms: now_ms,
        relay_url,
        direct_addrs,
    };
    if let Err(err) = shared.add_trusted_peer(remote_id, peer) {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: "persist_error".to_owned(),
                    message: err.to_string(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        conn.closed().await;
        return;
    }

    let _ = write_json_frame(
        &mut send,
        &PairResponse {
            ok: true,
            node_id: Some(host_id.to_string()),
            device_name: Some(shared.device_name.clone()),
            error: None,
        },
    )
    .await;
    let _ = send.finish();
    conn.closed().await;
}

async fn handle_rpc_connection(
    conn: Connection,
    host_id: EndpointId,
    remote_id: EndpointId,
    shared: Arc<SyncShared>,
) {
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let shared = shared.clone();
        tokio::spawn(async move {
            let req: RpcRequest = match read_json_frame(&mut recv).await {
                Ok(r) => r,
                Err(err) => {
                    let resp = RpcResponse::err("", "invalid_frame", err.to_string());
                    let _ = write_json_frame(&mut send, &resp).await;
                    let _ = send.finish();
                    return;
                }
            };

            if !shared.is_trusted(&remote_id) {
                return;
            }
            let resp = if req.method == "device.info" {
                RpcResponse::ok(req.id, shared.device_info_payload(host_id))
            } else if let Some(handler) = &shared.rpc_handler {
                let req_id = req.id.clone();
                let req_method = req.method.clone();
                match (handler)(remote_id, req).await {
                    Some(custom_resp) => custom_resp,
                    None => RpcResponse::err(
                        req_id,
                        "method_not_found",
                        format!("Unsupported RPC method: {req_method}"),
                    ),
                }
            } else {
                RpcResponse::err(
                    req.id,
                    "method_not_found",
                    format!("Unsupported RPC method: {}", req.method),
                )
            };

            let _ = write_json_frame(&mut send, &resp).await;
            let _ = send.finish();
        });
    }
}

async fn handle_proxy_connection(conn: Connection, _remote_id: EndpointId) {
    // Fallback when no ProxyTunnelService is attached.
    if let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let _ = read_frame(&mut recv).await;
        let _ = write_json_frame(
            &mut send,
            &serde_json::json!({
                "ok": false,
                "code": "proxy_not_configured",
                "message": "Proxy tunnel handler is not configured"
            }),
        )
        .await;
        let _ = send.finish();
    }
    conn.closed().await;
}

async fn handle_blob_unconfigured(conn: Connection, _remote_id: EndpointId) {
    if let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let _ = read_frame(&mut recv).await;
        let _ = write_json_frame(
            &mut send,
            &serde_json::json!({
                "ok": false,
                "code": "blob_not_configured",
                "message": "Blob transfer handler is not configured"
            }),
        )
        .await;
        let _ = send.finish();
    }
    conn.closed().await;
}

/// Client helper: performs `/lumapocket/pair/1` handshake with a host node.
pub async fn client_pair(
    client_ep: &Endpoint,
    host_addr: EndpointAddr,
    req: &PairRequest,
) -> SyncResult<PairResponse> {
    let conn = client_ep.connect(host_addr, ALPN_PAIR).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_json_frame(&mut send, req).await?;
    send.finish()?;
    let resp: PairResponse = read_json_frame(&mut recv).await?;
    conn.close(0u32.into(), b"pair done");
    Ok(resp)
}

/// Client helper: calls a single JSON-RPC 2.0 method over `/lumapocket/rpc/1`.
pub async fn client_rpc_call(
    client_ep: &Endpoint,
    host_addr: EndpointAddr,
    req: &RpcRequest,
) -> SyncResult<RpcResponse> {
    let conn = client_ep.connect(host_addr, ALPN_RPC).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_json_frame(&mut send, req).await?;
    send.finish()?;
    let resp: RpcResponse = read_json_frame(&mut recv).await?;
    conn.close(0u32.into(), b"rpc done");
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::endpoint::ConnectionError;
    use std::io::Cursor;
    use std::time::Duration;

    #[tokio::test]
    async fn rpc_pool_single_flight_latency_and_server_disconnect() -> SyncResult<()> {
        let root = temp_sync_dir("pool");
        let server =
            SyncNode::start(SyncNodeConfig::loopback(root.join("server"), "server")).await?;
        let client =
            SyncNode::start(SyncNodeConfig::loopback(root.join("client"), "client")).await?;
        for (local, remote) in [(&client, &server), (&server, &client)] {
            local.upsert_trusted_peer(TrustedPeer {
                node_id: remote.node_id().to_string(),
                name: "peer".into(),
                platform: "windows".into(),
                paired_at_ms: 0,
                last_seen_ms: 0,
                relay_url: None,
                direct_addrs: remote
                    .local_endpoint_addr()
                    .ip_addrs()
                    .map(ToString::to_string)
                    .collect(),
            })?;
        }
        let peer = server.node_id();
        let request = |i| RpcRequest {
            id: format!("pool-{i}"),
            method: "device.info".into(),
            params: serde_json::json!({}),
        };
        let limit = Duration::from_secs(8);
        let count = || server.shared.accepted_rpc.lock().or_recover().len();
        let start = std::time::Instant::now();
        let batch = futures_util::future::try_join_all((0..20).map(|i| {
            let client = &client;
            async move {
                let req = request(i);
                let resp = client.rpc_call(peer, &req, limit).await?;
                assert!(resp.ok && resp.id == req.id);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
            }
        }))
        .await;
        batch?;
        let concurrent = start.elapsed();
        assert_eq!(count(), 1);
        let start = std::time::Instant::now();
        for i in 20..40 {
            assert!(client.rpc_call(peer, &request(i), limit).await?.ok);
        }
        let warm = start.elapsed();
        assert_eq!(count(), 1);
        let old = client.rpc.lock().or_recover().slots[&peer]
            .live
            .clone()
            .unwrap();
        server.shared.accepted_rpc.lock().or_recover()[0].close(0u32.into(), b"server disconnect");
        tokio::time::timeout(limit, old.closed()).await?;
        assert!(client.rpc_call(peer, &request(40), limit).await?.ok);
        assert_eq!(count(), 2);
        client.reset_rpc();
        assert!(client.rpc.lock().or_recover().slots.is_empty());
        let start = std::time::Instant::now();
        for i in 41..61 {
            assert!(
                client_rpc_call(client.endpoint(), server.local_endpoint_addr(), &request(i))
                    .await?
                    .ok
            );
        }
        let cold = start.elapsed();
        assert_eq!(count(), 22);
        println!(
            "Loopback: 20 concurrent {concurrent:?}, 20 warm {warm:?}, 1 connection total, reconnect +1, 20 one-shot {cold:?}"
        );
        assert!(warm < cold);
        assert!(client.rpc_call(peer, &request(61), limit).await?.ok);
        client.remove_trusted_peer(&peer)?;
        assert!(client.rpc_call(peer, &request(62), limit).await.is_err());
        assert!(client.rpc.lock().or_recover().slots.is_empty());
        client.shutdown().await;
        server.shutdown().await;
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
    fn temp_sync_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumabrowse-sync-test-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("create temp sync dir");
        dir
    }

    async fn assert_untrusted_alpn_rejected(
        client_ep: &Endpoint,
        host_addr: EndpointAddr,
        alpn: &[u8],
    ) {
        let connect_res =
            tokio::time::timeout(Duration::from_secs(10), client_ep.connect(host_addr, alpn))
                .await
                .expect("connect should not hang");

        match connect_res {
            Err(_) => {
                // Rejected before connect completed.
            }
            Ok(conn) => {
                // On loopback, QUIC client may complete handshake slightly before the server's
                // immediate CONNECTION_CLOSE(403) arrives. Verify the connection is rejected with 403.
                if let Ok((mut send, mut recv)) = conn.open_bi().await {
                    let _ = write_json_frame(
                        &mut send,
                        &RpcRequest {
                            id: "untrusted-probe".to_owned(),
                            method: "device.info".to_owned(),
                            params: serde_json::json!({}),
                        },
                    )
                    .await;
                    let _ = send.finish();
                    assert!(
                        read_frame(&mut recv).await.is_err(),
                        "untrusted peer must NEVER receive a valid frame on {}",
                        String::from_utf8_lossy(alpn)
                    );
                }
                let reason = tokio::time::timeout(Duration::from_secs(5), conn.closed())
                    .await
                    .expect("rejected connection must close promptly");
                match reason {
                    ConnectionError::ApplicationClosed(close) => {
                        assert_eq!(
                            close.error_code.into_inner(),
                            u64::from(CLOSE_CODE_UNTRUSTED),
                            "expected HTTP-like 403 untrusted close code"
                        );
                    }
                    other => panic!("expected ApplicationClosed(403), got: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn dpapi_ed25519_secret_key_save_load_roundtrip() -> SyncResult<()> {
        let dir = temp_sync_dir("dpapi-key");
        let path = dir.join(IDENTITY_FILE_NAME);

        let key1 = load_or_create_secret_key(&dir)?;
        let raw_bytes = key1.to_bytes();
        let raw_b64 = STANDARD.encode(raw_bytes);
        let raw_hex: String = raw_bytes.iter().map(|b| format!("{b:02x}")).collect();

        let disk_text = std::fs::read_to_string(&path)?;
        assert!(
            disk_text.contains(vault::PREFIX),
            "identity file must contain dpapi:v1: encrypted payload"
        );
        assert!(
            !disk_text.contains(&raw_b64),
            "identity file must NEVER contain base64 raw secret key"
        );
        assert!(
            !disk_text.contains(&raw_hex),
            "identity file must NEVER contain hex raw secret key"
        );

        let key2 = load_or_create_secret_key(&dir)?;
        assert_eq!(key1.public(), key2.public());
        assert_eq!(key1.to_bytes(), key2.to_bytes());

        // Plaintext secret key on disk must be strictly rejected
        let bad_path = dir.join("plaintext_identity.json");
        std::fs::write(
            &bad_path,
            serde_json::json!({
                "version": 1,
                "nodeId": key1.public().to_string(),
                "encryptedSecretKey": raw_b64,
            })
            .to_string(),
        )?;
        assert!(load_secret_key_dpapi(&bad_path).is_err());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn pairing_uri_build_and_parse_roundtrip() -> SyncResult<()> {
        let key = SecretKey::generate();
        let code = generate_pairing_code()?;
        assert_eq!(code.len(), PAIRING_CODE_LEN);
        let addrs: Vec<SocketAddr> =
            vec!["192.168.1.42:54321".parse()?, "127.0.0.1:12345".parse()?];
        let uri = build_pairing_uri(
            &key.public(),
            &code,
            Some("https://apse1-1.relay.n0.iroh-canary.iroh.link/"),
            &addrs,
            "LumaBrowse 工作站",
            1_800_000_000,
        );
        assert!(uri.starts_with("lumapocket://pair/v2?"));

        let parsed = parse_pairing_uri(&uri)?;
        assert_eq!(parsed.node_id, key.public());
        assert_eq!(parsed.code, code);
        assert_eq!(
            parsed.relay_url.as_deref(),
            Some("https://apse1-1.relay.n0.iroh-canary.iroh.link/")
        );
        assert_eq!(parsed.addrs, addrs);
        assert_eq!(parsed.name, "LumaBrowse 工作站");
        assert_eq!(parsed.expires_at_sec, 1_800_000_000);
        Ok(())
    }

    #[tokio::test]
    async fn rpc_framing_roundtrip_and_8mib_guard() -> SyncResult<()> {
        let req = RpcRequest {
            id: "req-1".to_owned(),
            method: "device.info".to_owned(),
            params: serde_json::json!({"ping": true}),
        };
        let mut wire = Vec::new();
        write_json_frame(&mut wire, &req).await?;
        let mut cursor = Cursor::new(wire);
        let decoded: RpcRequest = read_json_frame(&mut cursor).await?;
        assert_eq!(decoded.id, "req-1");
        assert_eq!(decoded.method, "device.info");

        // Reject oversized frame header (> 8 MiB) without allocating
        let huge_len = ((MAX_RPC_FRAME_BYTES as u32) + 1).to_be_bytes();
        let mut huge_cursor = Cursor::new(huge_len.to_vec());
        assert!(read_frame(&mut huge_cursor).await.is_err());

        // Reject zero-length frame
        let mut zero_cursor = Cursor::new([0u8; 4].to_vec());
        assert!(read_frame(&mut zero_cursor).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn two_node_iroh_loopback_wire_spike() -> SyncResult<()> {
        let dir_a = temp_sync_dir("node-a");
        let dir_b = temp_sync_dir("node-b");

        let mut cfg_a = SyncNodeConfig::loopback(dir_a.clone(), "LumaBrowse-Desktop-Host");
        cfg_a.pair_confirm = Some(Arc::new(|pending| {
            Box::pin(async move { pending.platform == "android" })
        }));
        let node_a = SyncNode::start(cfg_a).await?;
        let host_addr = node_a.local_endpoint_addr();
        assert!(
            host_addr.ip_addrs().next().is_some(),
            "host must have a loopback socket address"
        );

        let cfg_b = SyncNodeConfig::loopback(dir_b.clone(), "PocketChat-Android-Peer");
        let node_b = SyncNode::start(cfg_b).await?;

        // 1. Untrusted Node B calling /lumapocket/rpc/1 MUST be REJECTED
        assert_untrusted_alpn_rejected(node_b.endpoint(), host_addr.clone(), ALPN_RPC).await;

        // 2. Untrusted Node B calling /lumapocket/proxy/1 MUST be REJECTED
        assert_untrusted_alpn_rejected(node_b.endpoint(), host_addr.clone(), ALPN_PROXY).await;

        // 2b. Untrusted Node B calling /lumapocket/blob/1 MUST be REJECTED
        assert_untrusted_alpn_rejected(node_b.endpoint(), host_addr.clone(), ALPN_BLOB).await;
        assert_untrusted_alpn_rejected(node_b.endpoint(), host_addr.clone(), ALPN_EVENTS).await;

        // 3. Wrong pairing code on /lumapocket/pair/1 MUST be REJECTED
        let session = node_a.start_pairing_session()?;
        let parsed_uri = parse_pairing_uri(&session.uri)?;
        assert_eq!(parsed_uri.node_id, node_a.node_id());

        let wrong_resp = client_pair(
            node_b.endpoint(),
            host_addr.clone(),
            &PairRequest {
                code: "00000000000000000000000000000000".to_owned(),
                name: "OPPO Find X8".to_owned(),
                platform: "android".to_owned(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await?;
        assert!(!wrong_resp.ok);
        assert_eq!(
            wrong_resp.error.as_ref().map(|e| e.code.as_str()),
            Some("invalid_code")
        );
        assert!(!node_a.is_trusted(&node_b.node_id()));

        // 4. Valid 5-min CSPRNG code on /lumapocket/pair/1 -> PAIRED and persisted
        let pair_resp = client_pair(
            node_b.endpoint(),
            host_addr.clone(),
            &PairRequest {
                code: session.code.clone(),
                name: "OPPO Find X8".to_owned(),
                platform: "android".to_owned(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await?;
        assert!(pair_resp.ok, "valid pairing code must succeed");
        assert_eq!(
            pair_resp.node_id.as_deref(),
            Some(node_a.node_id().to_string().as_str())
        );
        assert!(node_a.is_trusted(&node_b.node_id()));

        // Verify persisted trusted_peers.json contains Node B
        let persisted = load_trusted_peers(&dir_a.join(PEERS_FILE_NAME))?;
        assert!(persisted.contains_key(&node_b.node_id()));

        // Replaying the consumed one-time code MUST fail
        let replay_resp = client_pair(
            node_b.endpoint(),
            host_addr.clone(),
            &PairRequest {
                code: session.code,
                name: "OPPO Find X8".to_owned(),
                platform: "android".to_owned(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await?;
        assert!(!replay_resp.ok);

        // 5. Trusted Node B calls /lumapocket/rpc/1 `device.info` -> 200 OK JSON-RPC 2.0
        let rpc_resp = client_rpc_call(
            node_b.endpoint(),
            host_addr.clone(),
            &RpcRequest {
                id: "req-device-info-1".to_owned(),
                method: "device.info".to_owned(),
                params: serde_json::json!({}),
            },
        )
        .await?;
        assert!(rpc_resp.ok, "trusted device.info RPC must succeed");
        assert_eq!(rpc_resp.id, "req-device-info-1");
        let result = rpc_resp.result.expect("device.info result payload");
        assert_eq!(result["nodeId"], node_a.node_id().to_string());
        assert_eq!(result["deviceName"], "LumaBrowse-Desktop-Host");
        assert_eq!(result["appName"], "LumaBrowse");
        assert_eq!(result["protocolVersion"], "2.0");
        assert!(
            result["capabilities"]
                .as_array()
                .expect("capabilities array")
                .iter()
                .any(|c| c == "synced_browser")
        );

        node_b.shutdown().await;
        node_a.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
        Ok(())
    }

    #[tokio::test]
    async fn trusted_peer_persists_relay_and_direct_addrs_across_reload_and_resolves()
    -> SyncResult<()> {
        let dir = temp_sync_dir("peer-addr-persist");
        let peer_key = SecretKey::generate();
        let peer_id = peer_key.public();

        // 1. Legacy JSON without relayUrl/directAddrs still deserializes cleanly
        let legacy_json = serde_json::json!({
            "version": 1,
            "peers": [{
                "nodeId": peer_id.to_string(),
                "name": "Legacy Phone",
                "platform": "android",
                "pairedAtMs": 1_700_000_000_000_i64,
                "lastSeenMs": 1_700_000_000_000_i64
            }]
        });
        std::fs::write(dir.join(PEERS_FILE_NAME), legacy_json.to_string())?;
        let loaded_legacy = load_trusted_peers(&dir.join(PEERS_FILE_NAME))?;
        assert_eq!(loaded_legacy[&peer_id].relay_url, None);
        assert!(loaded_legacy[&peer_id].direct_addrs.is_empty());

        // 2. Persist relayUrl + deduplicated/capped directAddrs and reload in a fresh SyncNode
        let node1 = SyncNode::start(SyncNodeConfig::loopback(dir.clone(), "Host-Reload-1")).await?;
        node1.upsert_trusted_peer(TrustedPeer {
            node_id: peer_id.to_string(),
            name: "OPPO Find X8".into(),
            platform: "android".into(),
            paired_at_ms: 1_800_000_000_000,
            last_seen_ms: 1_800_000_000_000,
            relay_url: Some("https://apse1-1.relay.n0.iroh.link/".into()),
            direct_addrs: vec![
                "192.168.1.50:54321".into(),
                "192.168.1.50:54321".into(), // duplicate
                "0.0.0.0:9999".into(),       // unspecified -> filtered
                "10.0.0.12:41001".into(),
                "10.0.0.13:41002".into(),
                "10.0.0.14:41003".into(),
                "10.0.0.15:41004".into(),
                "10.0.0.16:41005".into(),
                "10.0.0.17:41006".into(),
                "10.0.0.18:41007".into(),
                "10.0.0.19:41008".into(), // beyond cap of 8
            ],
        })?;
        node1.shutdown().await;

        let node2 = SyncNode::start(SyncNodeConfig::loopback(dir.clone(), "Host-Reload-2")).await?;
        let peers = node2.list_trusted_peers();
        assert_eq!(peers.len(), 1);
        assert_eq!(
            peers[0].relay_url.as_deref(),
            Some("https://apse1-1.relay.n0.iroh.link/")
        );
        assert_eq!(peers[0].direct_addrs.len(), MAX_PERSISTED_DIRECT_ADDRS);
        assert!(
            peers[0]
                .direct_addrs
                .contains(&"192.168.1.50:54321".to_owned())
        );
        assert!(!peers[0].direct_addrs.contains(&"0.0.0.0:9999".to_owned()));

        let resolved = node2.resolve_peer_addr(peer_id).await;
        assert_eq!(resolved.id, peer_id);
        assert_eq!(
            resolved
                .relay_urls()
                .next()
                .map(ToString::to_string)
                .as_deref(),
            Some("https://apse1-1.relay.n0.iroh.link/")
        );
        let resolved_ips: Vec<String> = resolved.ip_addrs().map(ToString::to_string).collect();
        assert!(resolved_ips.contains(&"192.168.1.50:54321".to_owned()));
        assert!(resolved_ips.contains(&"10.0.0.12:41001".to_owned()));

        node2.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[tokio::test]
    async fn two_node_host_dials_back_paired_peer_via_persisted_addrs() -> SyncResult<()> {
        let dir_a = temp_sync_dir("dialback-a");
        let dir_b = temp_sync_dir("dialback-b");

        let mut cfg_a = SyncNodeConfig::loopback(dir_a.clone(), "Host-A");
        cfg_a.pair_confirm = Some(Arc::new(|_| Box::pin(async { true })));
        let node_a = SyncNode::start(cfg_a).await?;
        let node_b = SyncNode::start(SyncNodeConfig::loopback(dir_b.clone(), "Phone-B")).await?;

        // Node B pairs with Node A (providing its direct addrs + observed live socket)
        let sess = node_a.start_pairing_session()?;
        let peer_b_addrs: Vec<String> = node_b
            .local_endpoint_addr()
            .ip_addrs()
            .map(ToString::to_string)
            .collect();
        assert!(!peer_b_addrs.is_empty());

        let pair_resp = client_pair(
            node_b.endpoint(),
            node_a.local_endpoint_addr(),
            &PairRequest {
                code: sess.code,
                name: "Phone-B".into(),
                platform: "android".into(),
                relay_url: None,
                addrs: peer_b_addrs.clone(),
            },
        )
        .await?;
        assert!(pair_resp.ok);

        // Phone B trusts Host A mutually after pairing succeeds
        node_b.upsert_trusted_peer(TrustedPeer {
            node_id: node_a.node_id().to_string(),
            name: "Host-A".into(),
            platform: "windows".into(),
            paired_at_ms: now_unix_ms(),
            last_seen_ms: now_unix_ms(),
            relay_url: None,
            direct_addrs: Vec::new(),
        })?;

        // Restart Host A completely from disk so in-memory remote_info is empty
        let node_b_id = node_b.node_id();
        node_a.shutdown().await;

        let node_a_reloaded =
            SyncNode::start(SyncNodeConfig::loopback(dir_a.clone(), "Host-A")).await?;
        let resolved_b = node_a_reloaded.resolve_peer_addr(node_b_id).await;
        assert!(
            resolved_b.ip_addrs().next().is_some(),
            "reloaded Host A must populate Phone B direct addrs from trusted_peers.json"
        );

        // Host A dials BACK to Phone B purely using persisted TrustedPeer addrs!
        let dialback_resp = client_rpc_call(
            node_a_reloaded.endpoint(),
            resolved_b,
            &RpcRequest {
                id: "dialback-1".into(),
                method: "device.info".into(),
                params: serde_json::json!({}),
            },
        )
        .await?;
        assert!(dialback_resp.ok, "reverse dial device.info must succeed");
        assert_eq!(dialback_resp.result.unwrap()["deviceName"], "Phone-B");

        node_a_reloaded.shutdown().await;
        node_b.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
        Ok(())
    }
}
