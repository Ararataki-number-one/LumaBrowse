//! AppState-wired integration tests for LumaPocket Sync v2.0 Phase 1 (Step 1B + Step 1C):
//! - Interactive pairing confirmation (approve & reject) + SyncEventEmitter notifications
//! - Full 2-node Iroh loopback RPCs (`device.info`, `env.list`, `env.pull`, `env.push`, `env.handoff_acquire`, `vault.sync`)
//! - AppState-backed `/lumapocket/proxy/1` strict SSRF & `sync_to_phone` gate

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumabrowse_lib::accounts::PlatformAccount;
use lumabrowse_lib::browser::cookies::{self, CookieItem};
use lumabrowse_lib::core::model::{BookmarkItem, ProfileConfig, now};
use lumabrowse_lib::core::state::AppState;
use lumabrowse_lib::sync::manager::SyncManager;
use lumabrowse_lib::sync::node::{
    ALPN_PROXY, PairRequest, RpcRequest, SyncNode, SyncNodeConfig, SyncResult, TrustedPeer,
    client_pair, client_rpc_call, read_json_frame, write_json_frame,
};
use lumabrowse_lib::sync::payload::{SyncedCookie, SyncedEnvPayload};
use lumabrowse_lib::sync::proxy_tunnel::{ProxyTunnelReply, ProxyTunnelRequest};
use lumabrowse_lib::sync::rpc::unpack_env_pull_result;
use serde_json::json;

#[tokio::test]
async fn interactive_pairing_reject_and_approve_flow() -> SyncResult<()> {
    let base_dir = std::env::temp_dir().join(format!(
        "lumabrowse-interactive-pair-test-{}",
        uuid::Uuid::new_v4()
    ));
    let data_dir = base_dir.join("data");
    let peer_dir = base_dir.join("peer");

    let events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let events_sink = events.clone();
    let emitter = Arc::new(move |event: &str, _payload: serde_json::Value| {
        if let Ok(mut list) = events_sink.lock() {
            list.push(event.to_owned());
        }
    });

    let state = AppState::init(data_dir.clone(), base_dir.clone())?;
    let host_node = state
        .sync
        .ensure_started(state.clone(), Some(emitter), Some(true))
        .await?;
    let peer_node = SyncNode::start(SyncNodeConfig::loopback(
        peer_dir.clone(),
        "Phone-Interactive",
    ))
    .await?;

    let host_addr = host_node.local_endpoint_addr();

    // 1. Start pairing session & verify SVG QR generation
    let sess1 = host_node.start_pairing_session()?;
    let active_view = SyncManager::build_active_pairing_view(&host_node, &sess1)?;
    assert!(active_view.qr_svg.contains("<svg"));

    // Peer submits valid code; Host user REJECTS interactively!
    let ep_b = peer_node.endpoint().clone();
    let addr_a = host_addr.clone();
    let code1 = sess1.code.clone();
    let pair_task_reject = tokio::spawn(async move {
        client_pair(
            &ep_b,
            addr_a,
            &PairRequest {
                code: code1,
                name: "Suspicious Phone".into(),
                platform: "android".into(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await
    });

    let req_id_1 = loop {
        let pending = state.sync.list_pending_pair_requests();
        if let Some(first) = pending.first() {
            assert_eq!(first.device_name, "Suspicious Phone");
            break first.request_id.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    state.sync.respond_pair_request(&req_id_1, false)?;
    let resp_reject = pair_task_reject.await.unwrap()?;
    assert!(!resp_reject.ok);
    assert_eq!(
        resp_reject.error.as_ref().map(|e| e.code.as_str()),
        Some("pairing_rejected")
    );
    assert!(!host_node.is_trusted(&peer_node.node_id()));

    // 2. Now Peer retries with valid code and Host user APPROVES interactively!
    let ep_b2 = peer_node.endpoint().clone();
    let addr_a2 = host_addr.clone();
    let code2 = sess1.code.clone();
    let pair_task_approve = tokio::spawn(async move {
        client_pair(
            &ep_b2,
            addr_a2,
            &PairRequest {
                code: code2,
                name: "My OPPO Find X8".into(),
                platform: "android".into(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await
    });

    let req_id_2 = loop {
        let pending = state.sync.list_pending_pair_requests();
        if let Some(first) = pending.first() {
            assert_eq!(first.device_name, "My OPPO Find X8");
            break first.request_id.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    state.sync.respond_pair_request(&req_id_2, true)?;
    let resp_approve = pair_task_approve.await.unwrap()?;
    assert!(resp_approve.ok);
    assert!(host_node.is_trusted(&peer_node.node_id()));

    let status = state.sync.status_view(&state);
    assert!(status.running);
    assert_eq!(status.trusted_peers.len(), 1);
    assert_eq!(status.trusted_peers[0].name, "My OPPO Find X8");
    {
        let emitted = events.lock().unwrap();
        assert!(emitted.iter().any(|e| e == "sync-pair-request"));
        assert!(emitted.iter().any(|e| e == "sync-state-changed"));
    }

    peer_node.shutdown().await;
    host_node.close().await;
    state.sync.shutdown_sync();
    let _ = std::fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test]
async fn two_node_iroh_phase1_rpc_env_handoff_and_vault_sync() -> SyncResult<()> {
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-rpc-p1-int-{}", uuid::Uuid::new_v4()));
    let data_dir = base_dir.join("data");
    let sync_b = base_dir.join("sync-b");

    let state = AppState::init(data_dir.clone(), base_dir.clone())?;
    let (sync_uuid, unsynced_uuid, orig_fp_json, profile_id) = {
        let mut lib = state.library.write().unwrap();
        let pid = lib.profiles[0].id;
        lib.profiles[0].config.name = "美区主力-RPC".into();
        lib.profiles[0].config.proxy = "socks5://u1:p1@203.0.113.55:1080".into();
        lib.profiles[0].sync_to_phone = true;
        lib.profiles[0]
            .set_bookmarks(vec![BookmarkItem {
                title: "Seller".into(),
                url: "https://example.com/seller".into(),
            }])
            .unwrap();
        let other_ids = lib
            .save_profile(
                0,
                ProfileConfig {
                    name: "LocalOnly".into(),
                    ..Default::default()
                },
                1,
            )
            .unwrap();
        let unsynced = lib.get(other_ids[0]).unwrap().sync_uuid.clone();

        lib.save_account(
            PlatformAccount {
                id: "vault-shared-1".into(),
                profile_id: pid,
                platform: "Amazon".into(),
                url: "https://sellercentral.amazon.com/".into(),
                username: "ops@rpc.test".into(),
                password: "DesktopPassword!1".into(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                note: "desktop".into(),
                updated: 1_700_000_000,
                updated_ms: 1_700_000_000_000,
            },
            false,
            false,
        )
        .unwrap();
        lib.accounts[0].updated = 1_700_000_000;
        lib.accounts[0].updated_ms = 1_700_000_000_000;
        let fp = serde_json::to_string(&lib.profiles[0].config.fingerprint).unwrap();
        let uuid = lib.profiles[0].sync_uuid.clone();
        (uuid, unsynced, fp, pid)
    };
    cookies::stage_pending(
        &state.data_dir,
        profile_id,
        &[CookieItem {
            name: "sid".into(),
            value: "desktop_cookie_123".into(),
            domain: ".example.com".into(),
            path: "/".into(),
            expires: Some((now() as f64) + 7200.0),
            http_only: true,
            secure: true,
            same_site: "lax".into(),
        }],
    )?;

    // Start full production SyncManager on loopback!
    let node_a = state
        .sync
        .ensure_started(state.clone(), None, Some(true))
        .await?;
    let node_b = SyncNode::start(SyncNodeConfig::loopback(sync_b.clone(), "Android-Peer")).await?;

    // Interactive pairing via SyncManager
    let sess = node_a.start_pairing_session()?;
    let host_addr = node_a.local_endpoint_addr();
    let ep_b = node_b.endpoint().clone();
    let addr_pair = host_addr.clone();
    let pair_handle = tokio::spawn(async move {
        client_pair(
            &ep_b,
            addr_pair,
            &PairRequest {
                code: sess.code,
                name: "OPPO Find X8".into(),
                platform: "android".into(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await
    });
    let req_id = loop {
        if let Some(first) = state.sync.list_pending_pair_requests().first() {
            break first.request_id.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    state.sync.respond_pair_request(&req_id, true)?;
    assert!(pair_handle.await.unwrap()?.ok);

    // 1. device.info returns v3.2.0 + Phase 1 capabilityMap
    let info_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "1".into(),
            method: "device.info".into(),
            params: json!({}),
        },
    )
    .await?;
    assert!(info_resp.ok);
    let info = info_resp.result.unwrap();
    assert_eq!(info["appVersion"], "3.2.0");
    assert_eq!(info["capabilityMap"]["proxy_tunnel"], true);
    assert_eq!(info["capabilityMap"]["remote_download"], false);

    // 2. env.list returns ONLY synced profile
    let list_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "2".into(),
            method: "env.list".into(),
            params: json!({}),
        },
    )
    .await?;
    assert!(list_resp.ok);
    let list_res = list_resp.result.unwrap();
    assert_eq!(list_res["count"], 1);
    assert_eq!(list_res["environments"][0]["syncUuid"], sync_uuid);

    // 3. env.pull returns unified { "payload": SyncedEnvPayload } wrapper with cookies, vault, proxy, bookmarks
    let pull_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "3".into(),
            method: "env.pull".into(),
            params: json!({ "syncUuid": sync_uuid }),
        },
    )
    .await?;
    assert!(pull_resp.ok);
    let pull_res = pull_resp.result.unwrap();
    assert!(
        pull_res.get("payload").is_some(),
        "env.pull must return unified {{ \"payload\": ... }} wrapper"
    );
    let mut pulled: SyncedEnvPayload = serde_json::from_value(pull_res["payload"].clone())?;
    assert_eq!(pulled.schema, "lumapocket.env.v2");
    assert_eq!(pulled.cookies.len(), 1);
    assert_eq!(pulled.vault.len(), 1);
    assert_eq!(pulled.network.standard.as_ref().unwrap().port, 1080);

    // 4. env.push from phone updates mobile_fingerprint & cookies while desktop 46-item fingerprint stays 0-byte changed!
    pulled.fingerprints.mobile = Some(json!({ "model": "OPPO Find X8", "sdk": 35 }));
    pulled.fingerprints.desktop = Some(json!({ "os": "tampered" }));
    pulled.cookies.push(SyncedCookie {
        name: "mobile_token".into(),
        value: "from_phone_xyz".into(),
        domain: ".example.com".into(),
        host_only: true,
        path: "/".into(),
        expires: Some((now() as f64) + 7200.0),
        http_only: true,
        secure: false,
        same_site: "None".into(),
    });
    pulled.tabs.urls = vec!["https://example.com/phone-session".into()];

    let push_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "4".into(),
            method: "env.push".into(),
            params: json!({ "payload": pulled, "handoff": true }),
        },
    )
    .await?;
    assert!(push_resp.ok, "env.push failed: {:?}", push_resp.error);
    let push_res = push_resp.result.unwrap();
    assert_eq!(push_res["desktopFingerprintPreserved"], true);
    {
        let lib = state.library.read().unwrap();
        let p = lib.get(profile_id).unwrap();
        let after_fp = serde_json::to_string(&p.config.fingerprint).unwrap();
        assert_eq!(orig_fp_json, after_fp, "desktop 46-item fp must not change");
        assert_eq!(
            p.mobile_fingerprint.as_ref().unwrap()["model"],
            "OPPO Find X8"
        );
        assert!(p.phone_handoff_pending);
    }
    let staged = cookies::read_pending(&state.data_dir, profile_id)?;
    let mob_c = staged.iter().find(|c| c.name == "mobile_token").unwrap();
    assert!(mob_c.secure, "SameSite=None forced secure=true");
    assert_eq!(mob_c.domain, "example.com");

    // 5. env.handoff_acquire returns fresh payload & desktop status
    let handoff_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "5".into(),
            method: "env.handoff_acquire".into(),
            params: json!({ "syncUuid": sync_uuid, "closeDesktop": true }),
        },
    )
    .await?;
    assert!(handoff_resp.ok);
    let h_res = handoff_resp.result.unwrap();
    assert_eq!(h_res["desktopWasRunning"], false);
    assert_eq!(h_res["payload"]["syncUuid"], sync_uuid);

    // 6. vault.sync merges phone password update -> creates conflict copy + handles tombstones
    let vault_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "6".into(),
            method: "vault.sync".into(),
            params: json!({
                "sinceMs": 0,
                "items": [
                    {
                        "id": "vault-shared-1",
                        "title": "Amazon",
                        "url": "https://sellercentral.amazon.com/",
                        "domain": "sellercentral.amazon.com",
                        "username": "ops@rpc.test",
                        "password": "PhoneUpdatedPassword!2",
                        "totpSecret": "jbsw y3dp ehpk 3pxp",
                        "note": "phone edit",
                        "updatedAtMs": 1_850_000_000_000_i64,
                        "deleted": false
                    },
                    {
                        "id": "vault-phone-tomb",
                        "updatedAtMs": 1_850_000_000_000_i64,
                        "deleted": true
                    }
                ]
            }),
        },
    )
    .await?;
    assert!(vault_resp.ok);
    let v_res = vault_resp.result.unwrap();
    assert_eq!(v_res["stats"]["conflicts"], 1);
    {
        let lib = state.library.read().unwrap();
        assert!(
            lib.accounts
                .iter()
                .any(|a| a.platform.contains("冲突副本") && a.password == "DesktopPassword!1")
        );
        assert!(lib.accounts.iter().any(|a| a.id == "vault-shared-1"
            && a.password == "PhoneUpdatedPassword!2"
            && a.totp_secret == "JBSWY3DPEHPK3PXP"));
        assert!(lib.deleted_accounts.contains_key("vault-phone-tomb"));
    }

    // 6b. vault.sync also accepts legacy "entries" alias and responds with canonical "items"
    let vault_alias_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "6b".into(),
            method: "vault.sync".into(),
            params: json!({
                "sinceMs": 0,
                "entries": [
                    {
                        "id": "vault-alias-entry-2",
                        "title": "Stripe",
                        "url": "https://dashboard.stripe.com/",
                        "domain": "dashboard.stripe.com",
                        "username": "billing@rpc.test",
                        "password": "AliasPassword!9",
                        "totpSecret": "",
                        "note": "sent via entries alias",
                        "updatedAtMs": 1_860_000_000_000_i64,
                        "deleted": false
                    }
                ]
            }),
        },
    )
    .await?;
    assert!(
        vault_alias_resp.ok,
        "vault.sync with entries alias failed: {:?}",
        vault_alias_resp.error
    );
    let va_res = vault_alias_resp.result.unwrap();
    assert_eq!(va_res["stats"]["added"], 1);
    assert!(
        va_res["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "vault-alias-entry-2"),
        "vault.sync response must always serialize canonical items array"
    );

    // 7. Production AppState-wired /lumapocket/proxy/1 strictly enforces sync_to_phone + SSRF guard
    let proxy_conn = node_b
        .endpoint()
        .connect(host_addr.clone(), ALPN_PROXY)
        .await?;
    let (mut send, mut recv) = proxy_conn.open_bi().await?;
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

    let (mut send2, mut recv2) = proxy_conn.open_bi().await?;
    write_json_frame(
        &mut send2,
        &ProxyTunnelRequest {
            sync_uuid,
            host: "169.254.169.254".into(),
            port: 80,
        },
    )
    .await?;
    let reply2: ProxyTunnelReply = read_json_frame(&mut recv2).await?;
    assert!(!reply2.ok);
    assert_eq!(reply2.code.as_deref(), Some("ssrf_blocked"));
    proxy_conn.close(0u32.into(), b"done");

    node_b.shutdown().await;
    node_a.close().await;
    state.sync.shutdown_sync();
    let _ = std::fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test]
async fn two_node_manager_resolves_persisted_peer_addrs_and_pulls_wrapped_env() -> SyncResult<()> {
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-dialback-pull-{}", uuid::Uuid::new_v4()));
    let data_a = base_dir.join("data-a");
    let data_b = base_dir.join("data-b");

    let state_a = AppState::init(data_a.clone(), base_dir.clone())?;
    let state_b = AppState::init(data_b.clone(), base_dir.clone())?;

    // Seed a synced profile on Node B so Node A can pull it back over Iroh RPC
    let peer_sync_uuid = {
        let mut lib_b = state_b.library.write().unwrap();
        lib_b.profiles[0].config.name = "Phone-Side-Profile".into();
        lib_b.profiles[0].sync_to_phone = true;
        lib_b.profiles[0].sync_uuid.clone()
    };

    let node_a = state_a
        .sync
        .ensure_started(state_a.clone(), None, Some(true))
        .await?;
    let node_b = state_b
        .sync
        .ensure_started(state_b.clone(), None, Some(true))
        .await?;

    // Node B pairs with Node A (including its direct socket addrs in PairRequest)
    let sess = node_a.start_pairing_session()?;
    let addr_a = node_a.local_endpoint_addr();
    let addrs_b: Vec<String> = node_b
        .local_endpoint_addr()
        .ip_addrs()
        .map(ToString::to_string)
        .collect();
    let ep_b = node_b.endpoint().clone();
    let pair_task = tokio::spawn(async move {
        client_pair(
            &ep_b,
            addr_a,
            &PairRequest {
                code: sess.code,
                name: "Peer-Node-B".into(),
                platform: "android".into(),
                relay_url: None,
                addrs: addrs_b,
            },
        )
        .await
    });
    let req_id = loop {
        if let Some(first) = state_a.sync.list_pending_pair_requests().first() {
            break first.request_id.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    state_a.sync.respond_pair_request(&req_id, true)?;
    assert!(pair_task.await.unwrap()?.ok);

    // Mutually trust Node A on Node B so Node A can dial back
    node_b.upsert_trusted_peer(TrustedPeer {
        node_id: node_a.node_id().to_string(),
        name: "Desktop-A".into(),
        platform: "windows".into(),
        paired_at_ms: (now() as i64) * 1000,
        last_seen_ms: (now() as i64) * 1000,
        relay_url: None,
        direct_addrs: Vec::new(),
    })?;

    // Restart Node A completely via a fresh AppState to verify persisted trusted_peers.json reload
    let node_b_id_str = node_b.node_id().to_string();
    state_a.sync.stop().await;
    drop(node_a);
    drop(state_a);

    let state_a2 = AppState::init(data_a.clone(), base_dir.clone())?;
    let node_a2 = state_a2
        .sync
        .ensure_started(state_a2.clone(), None, Some(true))
        .await?;

    let resolved_b = state_a2.sync.resolve_peer_addr(&node_b_id_str).await?;
    assert!(
        resolved_b.ip_addrs().next().is_some(),
        "SyncManager::resolve_peer_addr must enrich EndpointAddr from persisted TrustedPeer"
    );

    // Dial back device.info + env.pull using the resolved persisted EndpointAddr!
    let info_resp = client_rpc_call(
        node_a2.endpoint(),
        resolved_b.clone(),
        &RpcRequest {
            id: "dialback-info".into(),
            method: "device.info".into(),
            params: json!({}),
        },
    )
    .await?;
    assert!(info_resp.ok);

    let pull_resp = client_rpc_call(
        node_a2.endpoint(),
        resolved_b,
        &RpcRequest {
            id: "dialback-pull".into(),
            method: "env.pull".into(),
            params: json!({ "syncUuid": peer_sync_uuid }),
        },
    )
    .await?;
    assert!(
        pull_resp.ok,
        "dialback env.pull failed: {:?}",
        pull_resp.error
    );
    let pull_res = pull_resp.result.unwrap();
    assert!(pull_res.get("payload").is_some());
    let pulled = unpack_env_pull_result(pull_res)?;
    assert_eq!(pulled.identity.name, "Phone-Side-Profile");

    state_a2.sync.stop().await;
    drop(node_a2);
    drop(state_a2);
    state_b.sync.stop().await;
    drop(node_b);
    drop(state_b);
    let _ = std::fs::remove_dir_all(&base_dir);
    Ok(())
}
