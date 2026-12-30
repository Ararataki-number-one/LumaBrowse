use super::types::{
    IDENTITY_FILE_NAME, MAX_PERSISTED_DIRECT_ADDRS, PEERS_FILE_NAME, SyncShared, TrustedPeer,
    now_unix_ms,
};
use crate::core::vault;
use crate::sync::framing::SyncResult;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use getrandom::rand_core::TryRng;
use iroh::endpoint::{Connection, TransportAddrUsage};
use iroh::{Endpoint, EndpointId, RelayUrl, SecretKey, TransportAddr};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::str::FromStr;
use zeroize::{Zeroize, Zeroizing};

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
    let raw = crate::core::paths::read_optional(path, 64 * 1024)?.ok_or("missing identity")?;
    let stored: StoredIdentity = serde_json::from_slice(&raw)?;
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

pub(super) fn sanitize_relay_url(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    RelayUrl::from_str(trimmed).ok().map(|u| u.to_string())
}

pub(super) fn merge_direct_addrs(primary: &[String], secondary: &[String]) -> Vec<String> {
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

pub(super) async fn collect_observed_peer_addrs(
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

pub(super) fn load_trusted_peers(path: &Path) -> SyncResult<HashMap<EndpointId, TrustedPeer>> {
    let Some(raw) = crate::core::paths::read_optional(path, 4 * 1024 * 1024)? else {
        return Ok(HashMap::new());
    };
    let stored: StoredPeers = serde_json::from_slice(&raw)?;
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
    if json.len() > 4 * 1024 * 1024 {
        return Err("peer history exceeds local limit".into());
    }
    crate::core::storage::atomic_write(path, &json)
}

impl SyncShared {
    pub(super) fn is_trusted(&self, id: &EndpointId) -> bool {
        self.trusted_peers
            .read()
            .map(|guard| guard.contains_key(id))
            .unwrap_or(false)
    }

    pub(super) fn add_trusted_peer(&self, id: EndpointId, peer: TrustedPeer) -> SyncResult<()> {
        let _turn = self.peer_writer.reserve();
        let mut next = self
            .trusted_peers
            .read()
            .map_err(|_| "peer registry unavailable")?
            .clone();
        next.insert(id, peer);
        save_trusted_peers(&self.peers_path, &next)?;
        *self
            .trusted_peers
            .write()
            .map_err(|_| "peer registry unavailable")? = next;
        self.peers_changed.notify_one();
        Ok(())
    }

    pub(super) fn remove_trusted_peer(&self, id: &EndpointId) -> SyncResult<bool> {
        let _turn = self.peer_writer.reserve();
        let mut next = self
            .trusted_peers
            .read()
            .map_err(|_| "peer registry unavailable")?
            .clone();
        if next.remove(id).is_none() {
            return Ok(false);
        }
        save_trusted_peers(&self.peers_path, &next)?;
        *self
            .trusted_peers
            .write()
            .map_err(|_| "peer registry unavailable")? = next;
        let _ = self.revocations.send(*id);
        self.events.forget_peer(id);
        self.peers_changed.notify_one();
        Ok(true)
    }

    pub(super) fn touch_peer_seen_with_addrs(
        &self,
        id: &EndpointId,
        observed_relay: Option<String>,
        observed_addrs: Vec<String>,
    ) {
        let _turn = self.peer_writer.reserve();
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
            let next = guard.clone();
            drop(guard);
            let _ = save_trusted_peers(&self.peers_path, &next);
        }
    }

    pub(super) fn device_info_payload(&self, host_id: EndpointId) -> serde_json::Value {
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
