use super::client::{client_pair, client_rpc_call};
use super::pairing::{build_pairing_uri, generate_pairing_code, parse_pairing_uri};
use super::peers::{load_or_create_secret_key, load_secret_key_dpapi, load_trusted_peers};
use super::types::{
    ALPN_BLOB, ALPN_EVENTS, ALPN_PROXY, ALPN_RPC, IDENTITY_FILE_NAME, MAX_PERSISTED_DIRECT_ADDRS,
    PAIRING_CODE_LEN, PEERS_FILE_NAME, PairRequest, RpcRequest, SyncNode, SyncNodeConfig,
    TrustedPeer, now_unix_ms,
};
use crate::core::{RecoverLock, vault};
use crate::sync::framing::{
    CLOSE_CODE_UNTRUSTED, MAX_RPC_FRAME_BYTES, SyncResult, read_frame, read_json_frame,
    write_json_frame,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use iroh::endpoint::ConnectionError;
use iroh::{Endpoint, EndpointAddr, SecretKey};
use std::io::Cursor;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn rpc_pool_single_flight_latency_and_server_disconnect() -> SyncResult<()> {
    let root = temp_sync_dir("pool");
    let server = SyncNode::start(SyncNodeConfig::loopback(root.join("server"), "server")).await?;
    let client = SyncNode::start(SyncNodeConfig::loopback(root.join("client"), "client")).await?;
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
    let connection = client.rpc.lock().or_recover().slots[&peer]
        .live
        .clone()
        .unwrap();
    assert!(server.remove_trusted_peer(&client.node_id())?);
    let _ = tokio::time::timeout(limit, connection.closed()).await?;
    assert!(client.rpc_call(peer, &request(62), limit).await.is_err());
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
    let addrs: Vec<SocketAddr> = vec!["192.168.1.42:54321".parse()?, "127.0.0.1:12345".parse()?];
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
async fn trusted_peer_persists_relay_and_direct_addrs_across_reload_and_resolves() -> SyncResult<()>
{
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
