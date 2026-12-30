use super::handlers::run_accept_loop;
use super::pairing::{build_pairing_uri, generate_pairing_code};
use super::peers::{
    load_or_create_secret_key, load_trusted_peers, merge_direct_addrs, sanitize_relay_url,
};
use super::types::{
    ALPN_BLOB, ALPN_EVENTS, ALPN_PAIR, ALPN_PROXY, ALPN_RPC, ActivePairingState, PAIRING_TTL_SECS,
    PEERS_FILE_NAME, PairingSession, SyncNode, SyncNodeConfig, SyncShared, TrustedPeer,
    now_unix_secs,
};
use crate::core::RecoverLock;
use crate::sync::crypto_provider::pure_rust_quic_crypto_provider;
use crate::sync::framing::{CLOSE_CODE_UNTRUSTED, SyncResult};
use iroh::address_lookup::{DnsAddressLookup, PkarrPublisher, PkarrResolver};
use iroh::endpoint::{AfterHandshakeOutcome, Connection, EndpointHooks, RelayMode, Side, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, TransportAddr};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::{Arc, Mutex, RwLock};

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
            peer_writer: Default::default(),
            peers_changed: Default::default(),
            revocations: tokio::sync::broadcast::channel(128).0,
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

    pub(in crate::sync) async fn peers_changed(&self) {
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

    pub(in crate::sync) async fn wait_for_revocation(&self, peer: EndpointId) {
        let mut changes = self.shared.revocations.subscribe();
        if !self.is_trusted(&peer) {
            return;
        }
        while let Ok(id) = changes.recv().await {
            if id == peer {
                break;
            }
        }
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
