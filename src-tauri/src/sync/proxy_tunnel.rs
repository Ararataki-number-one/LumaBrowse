//! `/lumapocket/proxy/1` encrypted same-IP proxy tunnel over Iroh QUIC.
//!
//! Wire handshake per QUIC bidirectional stream (coordinated with Android `CefriumProxyRelay`):
//! 1. Client writes 1 length-prefixed `[u32 BE][UTF-8 JSON]` request frame:
//!    `{ "syncUuid": "<uuid>", "host": "<canonicalHost>", "port": 443 }`
//! 2. Server validates peer trust, verifies `syncUuid` belongs to an active profile with
//!    `sync_to_phone == true`, enforces strict SSRF guards, and opens an upstream TCP tunnel via
//!    HTTP `CONNECT` through that profile's `ProxyBridge`.
//! 3. Server writes 1 length-prefixed `[u32 BE][UTF-8 JSON]` reply frame:
//!    `{ "ok": true }` OR `{ "ok": false, "code": "...", "message": "..." }`
//! 4. Immediately upon `{ "ok": true }`, raw bidirectional byte streaming begins until EOF/reset.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

use iroh::EndpointId;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::core::state::AppState;
use crate::network::proxy_bridge::ProxyBridge;
use crate::sync::node::{SyncResult, write_json_frame};

const MAX_PROXY_HEADER_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const DNS_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_CONNECT_RESP_HEAD: usize = 8 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyTunnelRequest {
    pub sync_uuid: String,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyTunnelReply {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl ProxyTunnelReply {
    pub fn ok() -> Self {
        Self {
            ok: true,
            code: None,
            message: None,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: Some(code.into()),
            message: Some(message.into()),
        }
    }
}

/// Manages pooled standby `ProxyBridge` instances for stopped synced profiles.
type StandbyBridge = (Zeroizing<String>, Arc<ProxyBridge>);
#[derive(Default)]
pub struct ProxyBridgePool {
    bridges: Mutex<HashMap<u32, StandbyBridge>>,
}

impl ProxyBridgePool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a loopback bridge port for `profile_id` matching `proxy_str`:
    /// reuses `running_bridge_port` if already running, otherwise uses a cached standby bridge.
    pub fn resolve_bridge_port(
        &self,
        running_bridge_port: Option<u16>,
        profile_id: u32,
        proxy_str: &str,
    ) -> SyncResult<u16> {
        if let Some(port) = running_bridge_port {
            return Ok(port);
        }

        let mut pool = self
            .bridges
            .lock()
            .map_err(|_| "proxy bridge pool lock poisoned")?;
        if let Some((cached_proxy, cached_bridge)) = pool.get(&profile_id)
            && cached_proxy.as_str() == proxy_str
        {
            return Ok(cached_bridge.port());
        }

        if let Some((_, old_bridge)) = pool.remove(&profile_id) {
            old_bridge.shutdown();
        }

        let bridge = Arc::new(ProxyBridge::start(proxy_str)?);
        let port = bridge.port();
        pool.insert(profile_id, (Zeroizing::new(proxy_str.to_owned()), bridge));
        Ok(port)
    }

    /// Shuts down all pooled standby bridges cleanly.
    pub fn shutdown_all(&self) {
        if let Ok(mut pool) = self.bridges.lock() {
            for (_, (_, bridge)) in pool.drain() {
                bridge.shutdown();
            }
        }
    }
}

/// Resolves `syncUuid` -> `(profile_id, proxy_str, running_bridge_port)` for `/lumapocket/proxy/1`.
pub type ProxyProfileResolver = Arc<
    dyn Fn(&str) -> Result<(u32, String, Option<u16>), (&'static str, &'static str)> + Send + Sync,
>;

/// Runtime options for `/lumapocket/proxy/1` tunnel handling.
#[derive(Clone)]
pub struct ProxyTunnelService {
    resolver: ProxyProfileResolver,
    pool: Arc<ProxyBridgePool>,
    #[cfg(test)]
    allow_loopback_for_test: bool,
}

impl ProxyTunnelService {
    /// Creates a production `ProxyTunnelService` backed by `AppState` (`Library` + live `sessions`).
    pub fn from_app_state(state: Arc<AppState>, pool: Arc<ProxyBridgePool>) -> Self {
        let resolver: ProxyProfileResolver = Arc::new(move |sync_uuid: &str| {
            let (profile_id, proxy_str) = match state.library.read() {
                Err(_) => return Err(("internal_error", "library lock poisoned")),
                Ok(lib) => match lib.find_by_sync_uuid(sync_uuid) {
                    Some(p) if !p.archived && p.trashed == 0 && p.sync_to_phone => {
                        (p.id, p.config.proxy.clone())
                    }
                    Some(_) => {
                        return Err((
                            "sync_disabled",
                            "Target profile is not authorized for phone sync tunnel",
                        ));
                    }
                    None => return Err(("unknown_profile", "Unknown syncUuid")),
                },
            };
            let running_port = state.sessions.lock().ok().and_then(|s| {
                s.get(&profile_id)
                    .and_then(|b| b.bridge.as_ref().map(|br| br.port()))
            });
            Ok((profile_id, proxy_str, running_port))
        });
        Self::with_resolver(resolver, pool)
    }

    /// Creates a `ProxyTunnelService` with an injected profile resolver (decoupled from `AppState`).
    pub fn with_resolver(resolver: ProxyProfileResolver, pool: Arc<ProxyBridgePool>) -> Self {
        Self {
            resolver,
            pool,
            #[cfg(test)]
            allow_loopback_for_test: false,
        }
    }

    #[cfg(test)]
    pub fn with_loopback_allowed_for_test(mut self, allow: bool) -> Self {
        self.allow_loopback_for_test = allow;
        self
    }

    /// Handles an authenticated `/lumapocket/proxy/1` QUIC connection (accepting concurrent streams).
    pub async fn handle_connection(self, _remote_id: EndpointId, conn: Connection) {
        static CONNECTIONS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(64);
        static STREAMS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(128);
        let Ok(_connection) = CONNECTIONS.try_acquire() else {
            conn.close(1u32.into(), b"busy");
            return;
        };
        while let Ok(Ok((send, recv))) =
            tokio::time::timeout(Duration::from_secs(180), conn.accept_bi()).await
        {
            let Ok(permit) = STREAMS.try_acquire() else {
                drop((send, recv));
                continue;
            };
            let svc = self.clone();
            tokio::spawn(async move {
                let _permit = permit;
                svc.handle_stream(send, recv).await;
            });
        }
    }

    async fn handle_stream(&self, mut send: SendStream, mut recv: RecvStream) {
        let Ok(header) =
            tokio::time::timeout(CONNECT_TIMEOUT, read_bounded_json_header(&mut recv)).await
        else {
            return;
        };
        let req: ProxyTunnelRequest = match header {
            Ok(v) if v == serde_json::json!({"type":"probe"}) => {
                let _ = write_json_frame(
                    &mut send,
                    &serde_json::json!({"ok":true,"type":"probe","alpn":"/lumapocket/proxy/1"}),
                )
                .await;
                let _ = send.finish();
                return;
            }
            Ok(v) => match serde_json::from_value(v) {
                Ok(req) => req,
                Err(_) => {
                    let _=write_json_frame(&mut send,&serde_json::json!({"ok":false,"code":"invalid_request","message":"Invalid header"})).await;
                    let _ = send.finish();
                    return;
                }
            },
            Err(e) => {
                let _ = write_json_frame(
                    &mut send,
                    &ProxyTunnelReply::err("invalid_request", e.to_string()),
                )
                .await;
                let _ = send.finish();
                return;
            }
        };

        // 1. Verify profile exists, is active, and explicitly enabled for phone sync.
        let (profile_id, proxy_str, running_bridge_port) = match (self.resolver)(&req.sync_uuid) {
            Ok(triple) => triple,
            Err((code, msg)) => {
                let _ = write_json_frame(&mut send, &ProxyTunnelReply::err(code, msg)).await;
                let _ = send.finish();
                return;
            }
        };

        let proxy_str = Zeroizing::new(proxy_str);
        // 2. Enforce strict SSRF guard (blocks loopback, private, link-local, metadata, ULA, CGNAT).
        #[cfg(test)]
        let allow_loopback = self.allow_loopback_for_test;
        #[cfg(not(test))]
        let allow_loopback = false;

        let canonical_host = match validate_tunnel_target(
            &req.host,
            req.port,
            !proxy_str.is_empty(),
            allow_loopback,
        )
        .await
        {
            Ok(h) => h,
            Err((code, msg)) => {
                let _ = write_json_frame(&mut send, &ProxyTunnelReply::err(code, msg)).await;
                let _ = send.finish();
                return;
            }
        };

        // 3. Resolve local ProxyBridge port for this profile (reuse running bridge or pooled standby).
        let bridge_port =
            match self
                .pool
                .resolve_bridge_port(running_bridge_port, profile_id, &proxy_str)
            {
                Ok(p) => p,
                Err(e) => {
                    let _ = write_json_frame(
                        &mut send,
                        &ProxyTunnelReply::err("bridge_error", e.to_string()),
                    )
                    .await;
                    let _ = send.finish();
                    return;
                }
            };

        // 4. Open HTTP CONNECT tunnel through the profile's ProxyBridge.
        let (mut tcp, early_bytes) =
            match open_bridge_connect_tunnel(bridge_port, &canonical_host, req.port).await {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = write_json_frame(
                        &mut send,
                        &ProxyTunnelReply::err("upstream_failed", e.to_string()),
                    )
                    .await;
                    let _ = send.finish();
                    return;
                }
            };

        // 5. Signal tunnel ready (`{ "ok": true }`) then enter raw bidirectional streaming.
        if write_json_frame(&mut send, &ProxyTunnelReply::ok())
            .await
            .is_err()
        {
            let _ = send.finish();
            return;
        }
        if !early_bytes.is_empty()
            && !matches!(
                tokio::time::timeout(CONNECT_TIMEOUT, send.write_all(&early_bytes)).await,
                Ok(Ok(()))
            )
        {
            return;
        }
        // Tokio shuts down only the exhausted direction. QUIC AsyncWrite
        // shutdown calls finish(), so a late response survives TCP/QUIC FIN.
        let activity = crate::network::idle::Activity::new();
        let mut quic = activity.track(tokio::io::join(recv, send));
        tokio::select! {
            _=activity.idle(Duration::from_secs(120))=>{},
            _=tokio::io::copy_bidirectional(&mut quic,&mut tcp)=>{}
        }
    }
}

async fn read_bounded_json_header(recv: &mut RecvStream) -> SyncResult<serde_json::Value> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_PROXY_HEADER_BYTES {
        return Err(format!("invalid proxy tunnel header length: {len}").into());
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await?;
    let text = std::str::from_utf8(&buf)?;
    Ok(serde_json::from_str(text)?)
}

/// Checks whether an IPv4 address is non-public / forbidden for SSRF protection.
pub fn is_forbidden_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0 // 0.0.0.0/8 ("this" network)
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 (CGNAT RFC 6598)
        || o[0] >= 240 // 240.0.0.0/4 (reserved/future use)
}

/// Checks whether an IPv6 address (including IPv4-mapped IPv6!) is non-public / forbidden.
pub fn is_forbidden_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_forbidden_ipv4(v4);
    }
    let s = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // fc00::/7 Unique Local Address (ULA)
        || (s[0] & 0xffc0) == 0xfe80 // fe80::/10 Link-Local
        || (s[0] & 0xffc0) == 0xfec0 // fec0::/10 Deprecated Site-Local
}

/// Returns `true` if `ip` must be blocked by the `/lumapocket/proxy/1` SSRF guard.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => is_forbidden_ipv6(v6),
    }
}

fn is_forbidden_hostname(host_lower: &str) -> bool {
    let h = host_lower.trim_end_matches('.');
    h == "localhost"
        || h == "ip6-localhost"
        || h == "ip6-loopback"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".localdomain")
        || h.ends_with(".internal")
}

/// Validates and canonicalizes a proxy tunnel `(host, port)` target against SSRF attacks.
pub async fn validate_tunnel_target(
    raw_host: &str,
    port: u16,
    has_explicit_proxy: bool,
    allow_loopback_test_only: bool,
) -> std::result::Result<String, (&'static str, String)> {
    if port == 0 {
        return Err(("invalid_port", "Port must be in range 1..=65535".to_owned()));
    }
    let trimmed = raw_host.trim();
    if trimmed.is_empty()
        || trimmed.len() > 253
        || trimmed.chars().any(|c| {
            c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '@' | '?' | '#' | ';')
        })
    {
        return Err(("invalid_host", "Invalid target host".to_owned()));
    }

    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);

    // Case 1: literal IPv4 or IPv6 address
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        if allow_loopback_test_only && ip.is_loopback() {
            return Ok(ip.to_string());
        }
        if is_forbidden_ip(ip) {
            return Err((
                "ssrf_blocked",
                format!("Blocked non-public IP target: {ip}"),
            ));
        }
        return Ok(ip.to_string());
    }

    // Reject stray brackets or colons on non-IPv6 hostnames
    if trimmed.contains(['[', ']', ':']) {
        return Err(("invalid_host", "Malformed hostname".to_owned()));
    }

    let host_lower = trimmed.to_ascii_lowercase();
    if is_forbidden_hostname(&host_lower) {
        return Err((
            "ssrf_blocked",
            format!("Blocked local/internal hostname: {host_lower}"),
        ));
    }

    // Validate DNS label syntax
    let labels_target = host_lower.strip_suffix('.').unwrap_or(&host_lower);
    if labels_target.is_empty()
        || labels_target.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(("invalid_host", "Invalid DNS hostname syntax".to_owned()));
    }

    // Resolve DNS to catch DNS-rebinding / split-horizon private IP aliases
    match tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((labels_target, port))).await {
        Ok(Ok(addrs)) => {
            let mut saw_any = false;
            for sock in addrs {
                saw_any = true;
                let ip = sock.ip();
                if allow_loopback_test_only && ip.is_loopback() {
                    continue;
                }
                if is_forbidden_ip(ip) {
                    return Err((
                        "ssrf_blocked",
                        format!("Target hostname resolved to forbidden IP: {ip}"),
                    ));
                }
            }
            if !saw_any && !has_explicit_proxy {
                return Err((
                    "dns_failed",
                    "Hostname resolved to zero addresses".to_owned(),
                ));
            }
        }
        Ok(Err(e)) => {
            // If an explicit remote proxy is configured, allow remote DNS resolution on the proxy;
            // for direct mode, fail closed on unresolvable hostnames.
            if !has_explicit_proxy {
                return Err(("dns_failed", format!("DNS resolution failed: {e}")));
            }
        }
        Err(_) => {
            if !has_explicit_proxy {
                return Err(("dns_timeout", "DNS resolution timed out".to_owned()));
            }
        }
    }

    Ok(labels_target.to_owned())
}

async fn open_bridge_connect_tunnel(
    bridge_port: u16,
    host: &str,
    port: u16,
) -> SyncResult<(TcpStream, Vec<u8>)> {
    let mut stream = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect(("127.0.0.1", bridge_port)),
    )
    .await
    .map_err(|_| "local ProxyBridge connect timed out")??;
    let _ = stream.set_nodelay(true);

    let authority = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    tokio::time::timeout(CONNECT_TIMEOUT, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| "ProxyBridge CONNECT write timed out")??;

    let mut head = Vec::with_capacity(256);
    let mut chunk = [0u8; 512];
    let header_end = loop {
        let n = tokio::time::timeout(CONNECT_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| "ProxyBridge CONNECT response timed out")??;
        if n == 0 {
            return Err("ProxyBridge closed connection during CONNECT".into());
        }
        head.extend_from_slice(&chunk[..n]);
        if let Some(pos) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if head.len() > MAX_CONNECT_RESP_HEAD {
            return Err("ProxyBridge CONNECT response headers too large".into());
        }
    };

    let status_line = std::str::from_utf8(&head[..header_end])?
        .lines()
        .next()
        .unwrap_or("");
    let status_code = status_line.split_whitespace().nth(1).unwrap_or("");
    if status_code != "200" {
        return Err(format!("ProxyBridge CONNECT rejected: {status_line}").into());
    }

    let early_bytes = head[header_end..].to_vec();
    Ok((stream, early_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::node::{
        ALPN_PROXY, PairRequest, SyncNode, SyncNodeConfig, client_pair, read_json_frame,
    };
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn ssrf_guard_blocks_all_private_loopback_metadata_and_local_targets() {
        let blocked_hosts = [
            "127.0.0.1",
            "127.255.255.254",
            "0.0.0.0",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.1",
            "169.254.169.254", // cloud metadata
            "100.64.0.1",      // CGNAT
            "224.0.0.1",       // multicast
            "::1",
            "[::1]",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "::ffff:127.0.0.1",       // IPv4-mapped loopback
            "::ffff:169.254.169.254", // IPv4-mapped metadata
            "::ffff:192.168.1.1",     // IPv4-mapped RFC1918
            "localhost",
            "LOCALHOST.",
            "sub.localhost",
            "printer.local",
            "metadata.internal",
            "",
            "example.com/evil",
            "user@example.com",
        ];
        for h in blocked_hosts {
            let res = validate_tunnel_target(h, 443, true, false).await;
            assert!(res.is_err(), "SSRF guard MUST block host `{h}`");
        }
        // Port 0 blocked even for public IP
        assert!(
            validate_tunnel_target("1.1.1.1", 0, true, false)
                .await
                .is_err()
        );
        // Public IPv4 and IPv6 allowed
        assert_eq!(
            validate_tunnel_target("1.1.1.1", 443, true, false)
                .await
                .unwrap(),
            "1.1.1.1"
        );
        assert_eq!(
            validate_tunnel_target("[2606:4700:4700::1111]", 443, true, false)
                .await
                .unwrap(),
            "2606:4700:4700::1111"
        );
    }

    #[tokio::test]
    async fn iroh_proxy_tunnel_ssrf_and_end_to_end_bidirectional_streaming() -> SyncResult<()> {
        let base_dir = std::env::temp_dir().join(format!(
            "lumabrowse-proxy-tunnel-test-{}",
            uuid::Uuid::new_v4()
        ));
        let sync_a = base_dir.join("sync-a");
        let sync_b = base_dir.join("sync-b");

        // Spin up a local mock TCP HTTP target server on 127.0.0.1
        let target_listener = TcpListener::bind("127.0.0.1:0").await?;
        let target_port = target_listener.local_addr()?.port();
        let target_task = tokio::spawn(async move {
            if let Ok((mut sock, _)) = target_listener.accept().await {
                let mut req_buf = [0u8; 512];
                let n = sock.read(&mut req_buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&req_buf[..n]);
                assert!(req_str.starts_with("GET /ip-check HTTP/1.1"));
                let mut rest = Vec::new();
                // Reply only after the client FIN has traversed both relays.
                tokio::time::timeout(Duration::from_secs(5), sock.read_to_end(&mut rest))
                    .await
                    .unwrap()
                    .unwrap();
                let body = r#"{"exit":"desktop-proxy-bridge-verified"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });

        // Spin up a local mock HTTP CONNECT upstream proxy verifying ProxyBridge routes through it!
        let upstream_listener = TcpListener::bind("127.0.0.1:0").await?;
        let upstream_port = upstream_listener.local_addr()?.port();
        let upstream_hit = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let upstream_hit_clone = upstream_hit.clone();
        let upstream_task = tokio::spawn(async move {
            if let Ok((mut client, _)) = upstream_listener.accept().await {
                let mut buf = [0u8; 1024];
                let n = client.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                if head.contains(&format!("CONNECT 127.0.0.1:{target_port}")) {
                    upstream_hit_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                    let mut target = TcpStream::connect(("127.0.0.1", target_port))
                        .await
                        .expect("connect mock target");
                    client
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .await
                        .unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut target).await;
                }
            }
        });

        // Pure decoupled resolver (no AppState/Tauri needed in unit test!)
        let synced_uuid = uuid::Uuid::new_v4().to_string();
        let unsynced_uuid = uuid::Uuid::new_v4().to_string();
        let upstream_proxy_url = format!("http://127.0.0.1:{upstream_port}");
        let s_u1 = synced_uuid.clone();
        let s_u2 = unsynced_uuid.clone();
        let resolver: ProxyProfileResolver = Arc::new(move |uuid_req: &str| {
            if uuid_req == s_u1 {
                Ok((1, upstream_proxy_url.clone(), None))
            } else if uuid_req == s_u2 {
                Err((
                    "sync_disabled",
                    "Target profile is not authorized for phone sync tunnel",
                ))
            } else {
                Err(("unknown_profile", "Unknown syncUuid"))
            }
        });

        let pool = Arc::new(ProxyBridgePool::new());

        // First test strict SSRF mode (allow_loopback = false)
        let strict_svc = ProxyTunnelService::with_resolver(resolver.clone(), pool.clone());
        let mut cfg_a = SyncNodeConfig::loopback(sync_a.clone(), "Host-A");
        cfg_a.pair_confirm = Some(Arc::new(|_| Box::pin(async { true })));
        cfg_a.proxy_handler = Some(Arc::new(move |remote_id, conn| {
            let svc = strict_svc.clone();
            Box::pin(async move { svc.handle_connection(remote_id, conn).await })
        }));
        let node_a = SyncNode::start(cfg_a).await?;
        let node_b = SyncNode::start(SyncNodeConfig::loopback(sync_b.clone(), "Peer-B")).await?;

        // Pair B -> A
        let sess = node_a.start_pairing_session()?;
        let pr = client_pair(
            node_b.endpoint(),
            node_a.local_endpoint_addr(),
            &PairRequest {
                code: sess.code,
                name: "Phone".into(),
                platform: "android".into(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await?;
        assert!(pr.ok);

        // 1. Non-synced syncUuid MUST be rejected
        let conn = node_b
            .endpoint()
            .connect(node_a.local_endpoint_addr(), ALPN_PROXY)
            .await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        write_json_frame(
            &mut send,
            &ProxyTunnelRequest {
                sync_uuid: unsynced_uuid,
                host: "1.1.1.1".into(),
                port: 443,
            },
        )
        .await?;
        let reply: ProxyTunnelReply = read_json_frame(&mut recv).await?;
        assert!(!reply.ok);
        assert_eq!(reply.code.as_deref(), Some("sync_disabled"));

        // 2. SSRF against 127.0.0.1 / 169.254.169.254 / 192.168.1.1 MUST be blocked
        for evil in ["127.0.0.1", "169.254.169.254", "192.168.1.1", "localhost"] {
            let (mut send, mut recv) = conn.open_bi().await?;
            write_json_frame(
                &mut send,
                &ProxyTunnelRequest {
                    sync_uuid: synced_uuid.clone(),
                    host: evil.into(),
                    port: 80,
                },
            )
            .await?;
            let reply: ProxyTunnelReply = read_json_frame(&mut recv).await?;
            assert!(!reply.ok, "SSRF host {evil} must fail");
            assert_eq!(reply.code.as_deref(), Some("ssrf_blocked"));
        }
        conn.close(0u32.into(), b"done strict");
        node_a.shutdown().await;

        // 3. Now start Node A2 with test-only loopback allowed to prove full QUIC -> ProxyBridge -> upstream proxy -> target HTTP byte stream!
        let e2e_svc = ProxyTunnelService::with_resolver(resolver, pool.clone())
            .with_loopback_allowed_for_test(true);
        let mut cfg_a2 = SyncNodeConfig::loopback(sync_a.clone(), "Host-A");
        cfg_a2.proxy_handler = Some(Arc::new(move |remote_id, conn| {
            let svc = e2e_svc.clone();
            Box::pin(async move { svc.handle_connection(remote_id, conn).await })
        }));
        let node_a2 = SyncNode::start(cfg_a2).await?;
        // Node B is already persisted as trusted in sync_a/trusted_peers.json!
        assert!(node_a2.is_trusted(&node_b.node_id()));

        let conn2 = node_b
            .endpoint()
            .connect(node_a2.local_endpoint_addr(), ALPN_PROXY)
            .await?;
        let (mut send, mut recv) = conn2.open_bi().await?;
        write_json_frame(
            &mut send,
            &ProxyTunnelRequest {
                sync_uuid: synced_uuid,
                host: "127.0.0.1".into(),
                port: target_port,
            },
        )
        .await?;
        let reply: ProxyTunnelReply = read_json_frame(&mut recv).await?;
        assert!(reply.ok, "tunnel open must succeed: {reply:?}");

        // Send raw HTTP request over the Iroh QUIC stream!
        send.write_all(b"GET /ip-check HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await?;
        send.finish()?;
        let raw_resp = recv.read_to_end(8192).await?;
        let resp_text = String::from_utf8(raw_resp)?;
        assert!(resp_text.contains("200 OK"));
        assert!(resp_text.contains("desktop-proxy-bridge-verified"));
        assert!(
            upstream_hit.load(std::sync::atomic::Ordering::SeqCst),
            "traffic MUST have traversed the profile's bound ProxyBridge upstream proxy!"
        );

        conn2.close(0u32.into(), b"e2e ok");
        let _ = target_task.await;
        let _ = upstream_task.await;
        pool.shutdown_all();
        node_b.shutdown().await;
        node_a2.shutdown().await;
        let _ = std::fs::remove_dir_all(&base_dir);
        Ok(())
    }
}
