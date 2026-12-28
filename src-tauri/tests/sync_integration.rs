//! AppState-wired integration tests for LumaPocket Sync v2.0 Phase 1 (Step 1B + Step 1C):
//! - Interactive pairing confirmation (approve & reject) + SyncEventEmitter notifications
//! - Full 2-node Iroh loopback RPCs (`device.info`, `env.list`, `env.pull`, `env.push`, `env.handoff_acquire`, `vault.sync`)
//! - AppState-backed `/lumapocket/proxy/1` strict SSRF & `sync_to_phone` gate

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64},
};
use std::time::Duration;

use lumabrowse_lib::accounts::PlatformAccount;
use lumabrowse_lib::browser::cdp::CdpTarget;
use lumabrowse_lib::browser::cookies::{self, CookieItem};
use lumabrowse_lib::core::model::{BookmarkItem, ProfileConfig, now, now_ms};
use lumabrowse_lib::core::state::{AppState, LiveBrowser};
use lumabrowse_lib::sync::blob::{compute_file_sha256, pull_blob_from_peer};
use lumabrowse_lib::sync::manager::SyncManager;
use lumabrowse_lib::sync::node::{
    ALPN_PROXY, PairRequest, RpcRequest, SyncNode, SyncNodeConfig, SyncResult, TrustedPeer,
    client_pair, client_rpc_call, read_json_frame, write_json_frame,
};
use lumabrowse_lib::sync::payload::{SyncedCookie, SyncedEnvPayload};
use lumabrowse_lib::sync::proxy_tunnel::{ProxyTunnelReply, ProxyTunnelRequest};
use lumabrowse_lib::sync::rpc::{fetch_remote_tabs_from_peers, unpack_env_pull_result};
use lumabrowse_lib::sync::workbench_sync::{
    SyncedCloudBookmark, SyncedMemo, SyncedMemoCheckItem, SyncedWebTool, WorkbenchSyncResponse,
};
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

    // 1. device.info returns v3.4.0 + Phase 1 & Phase 2 capabilityMap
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
    assert_eq!(info["appVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["capabilityMap"]["proxy_tunnel"], true);
    assert_eq!(info["capabilityMap"]["remote_download"], true);
    assert_eq!(info["capabilityMap"]["file_transfer"], true);
    assert_eq!(info["capabilityMap"]["bento_sync"], true);
    assert_eq!(info["capabilityMap"]["inbox_send"], true);
    assert_eq!(info["capabilityMap"]["remote_tabs"], true);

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

/// Helper: starts two full `AppState`-backed loopback nodes and pairs them mutually.
async fn start_mutually_paired_nodes(
    base_dir: &std::path::Path,
    emitter_a: Option<lumabrowse_lib::sync::SyncEventEmitter>,
    emitter_b: Option<lumabrowse_lib::sync::SyncEventEmitter>,
) -> SyncResult<(Arc<AppState>, Arc<SyncNode>, Arc<AppState>, Arc<SyncNode>)> {
    let data_a = base_dir.join("data-a");
    let data_b = base_dir.join("data-b");
    let state_a = AppState::init(data_a.clone(), base_dir.to_path_buf())?;
    let state_b = AppState::init(data_b.clone(), base_dir.to_path_buf())?;

    // Route default workbench download dir inside isolated temp folder so tests leave zero residue in ~/Downloads
    {
        let mut wb_a = state_a.workbench.write().unwrap();
        wb_a.download_dir = data_a.join("downloads").display().to_string();
    }
    {
        let mut wb_b = state_b.workbench.write().unwrap();
        wb_b.download_dir = data_b.join("downloads").display().to_string();
    }
    state_a.persist_workbench()?;
    state_b.persist_workbench()?;

    let node_a = state_a
        .sync
        .ensure_started(state_a.clone(), emitter_a, Some(true))
        .await?;
    let node_b = state_b
        .sync
        .ensure_started(state_b.clone(), emitter_b, Some(true))
        .await?;

    let sess = node_a.start_pairing_session()?;
    let addr_a = node_a.local_endpoint_addr();
    let addrs_a: Vec<String> = addr_a.ip_addrs().map(ToString::to_string).collect();
    let addrs_b: Vec<String> = node_b
        .local_endpoint_addr()
        .ip_addrs()
        .map(ToString::to_string)
        .collect();

    let ep_b = node_b.endpoint().clone();
    let addr_a_pair = addr_a.clone();
    let pair_handle = tokio::spawn(async move {
        client_pair(
            &ep_b,
            addr_a_pair,
            &PairRequest {
                code: sess.code,
                name: "OPPO Find X8 (Phase2)".into(),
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
        tokio::time::sleep(Duration::from_millis(15)).await;
    };
    state_a.sync.respond_pair_request(&req_id, true)?;
    assert!(pair_handle.await.unwrap()?.ok);

    // Mutually trust A on B (with A's direct addresses) so B accepts A's dialbacks over /blob/1 & /rpc/1
    node_b.upsert_trusted_peer(TrustedPeer {
        node_id: node_a.node_id().to_string(),
        name: "LumaBrowse Desktop".into(),
        platform: "windows".into(),
        paired_at_ms: now_ms(),
        last_seen_ms: now_ms(),
        relay_url: None,
        direct_addrs: addrs_a,
    })?;

    Ok((state_a, node_a, state_b, node_b))
}

#[tokio::test]
async fn two_node_iroh_phase2_remote_download_submit_status_and_blob_pull_sha256_match()
-> SyncResult<()> {
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-p2-remote-dl-{}", uuid::Uuid::new_v4()));
    let (state_a, node_a, state_b, node_b) =
        start_mutually_paired_nodes(&base_dir, None, None).await?;
    let host_addr = node_a.local_endpoint_addr();

    let synced_uuid = {
        let mut lib = state_a.library.write().unwrap();
        lib.profiles[0].sync_to_phone = true;
        lib.profiles[0].config.proxy.clear();
        lib.profiles[0].sync_uuid.clone()
    };

    // Real loopback HTTP file server serving 196 KiB deterministic payload
    let file_bytes: Vec<u8> = (0..(196 * 1024usize))
        .map(|i| ((i.wrapping_mul(17) + 43) & 0xff) as u8)
        .collect();
    let expected_src = base_dir.join("expected.bin");
    fs::write(&expected_src, &file_bytes)?;
    let (_, expected_sha256) = compute_file_sha256(&expected_src)?;

    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let served_bytes = file_bytes.clone();
    std::thread::spawn(move || {
        for stream_res in listener.incoming().take(2) {
            let Ok(mut stream) = stream_res else {
                break;
            };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"remote-asset.bin\"\r\nConnection: close\r\n\r\n",
                served_bytes.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&served_bytes);
            let _ = stream.flush();
        }
    });

    // 1. Cloud share page (non-direct) returns clean structured error (never panics!)
    let share_err = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "dl-share-err".into(),
            method: "download.submit".into(),
            params: json!({
                "kind": "cloud",
                "rawText": "链接：https://pan.baidu.com/s/1AbCdEfGhIjK 提取码：xy9z",
                "syncUuid": "",
                "quality": "",
                "autoPullBack": false
            }),
        },
    )
    .await?;
    assert!(!share_err.ok);
    assert_eq!(
        share_err.error.as_ref().map(|e| e.code.as_str()),
        Some("direct_url_required")
    );

    // Subscribe before submitting to exercise the actual event path, not just status polling.
    let (_events, mut rx) =
        lumabrowse_lib::sync::events::subscribe(&node_b, node_a.node_id(), 0).await?;
    // 2. Submit real HTTP direct download from Phone -> Desktop!
    let submit_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "dl-submit-1".into(),
            method: "download.submit".into(),
            params: json!({
                "kind": "cloud",
                "rawText": format!("帮我高速代下 http://127.0.0.1:{port}/remote-asset.bin 谢谢"),
                "syncUuid": synced_uuid,
                "quality": "",
                "autoPullBack": true
            }),
        },
    )
    .await?;
    assert!(
        submit_resp.ok,
        "download.submit failed: {:?}",
        submit_resp.error
    );
    let submit_res = submit_resp.result.unwrap();
    let task_id = submit_res["taskId"].as_str().unwrap().to_owned();
    assert!(!task_id.is_empty());

    let event = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let event: serde_json::Value = read_json_frame(&mut rx).await?;
            if event["kind"] == "download_completed" {
                break Ok::<_, Box<dyn std::error::Error + Send + Sync>>(event);
            }
        }
    })
    .await??;
    assert_eq!(event["topic"], "transfer");
    let payload = &event["payload"];
    assert_eq!(payload["taskId"], task_id);
    assert_eq!(payload["sha256"], expected_sha256);
    assert_eq!(payload["autoPullBack"], true);
    assert_eq!(payload["syncUuid"], synced_uuid);
    assert!(
        state_a
            .sync
            .blob_tickets()
            .validate_ticket(
                payload["blobTicketId"].as_str().unwrap(),
                &node_a.node_id().to_string()
            )
            .is_err()
    );
    let owner_record = state_a
        .workbench
        .read()
        .unwrap()
        .transfer_history
        .iter()
        .find(|r| r.id == task_id)
        .unwrap()
        .clone();
    assert_eq!(owner_record.submitted_by, node_b.node_id().to_string());
    assert!(owner_record.auto_pull_back);
    // 3. Poll "download.status" until status == "completed" and valid `blobTicketId` + `sha256` appear!
    let (blob_ticket_id, server_sha256, file_name) = {
        let mut found = None;
        for _ in 0..80 {
            let st_resp = client_rpc_call(
                node_b.endpoint(),
                host_addr.clone(),
                &RpcRequest {
                    id: "dl-status-poll".into(),
                    method: "download.status".into(),
                    params: json!({ "taskId": task_id, "limit": 20 }),
                },
            )
            .await?;
            assert!(st_resp.ok);
            let tasks = st_resp.result.unwrap()["tasks"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(tasks.len(), 1);
            let t = &tasks[0];
            assert_eq!(t["syncUuid"], synced_uuid);
            if t["status"] == "completed" {
                found = Some((
                    t["blobTicketId"].as_str().unwrap_or("").to_owned(),
                    t["sha256"].as_str().unwrap_or("").to_owned(),
                    t["fileName"].as_str().unwrap_or("").to_owned(),
                ));
                break;
            }
            if t["status"] == "failed" {
                panic!("remote download failed unexpectedly: {t}");
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        found.expect("remote download should complete within 4s")
    };

    assert!(
        !blob_ticket_id.is_empty(),
        "completed task must mint blobTicketId"
    );
    assert_eq!(server_sha256, expected_sha256);
    assert_eq!(file_name, "remote-asset.bin");

    // 4. Phone pulls the finished file over `/lumapocket/blob/1` and verifies 100% SHA-256 match!
    let phone_dl_dir = base_dir.join("phone-downloads");
    let pulled = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr,
        &blob_ticket_id,
        &phone_dl_dir,
        &file_name,
        Some(&server_sha256),
        None,
        |_| {},
    )
    .await?;
    assert_eq!(pulled.sha256, expected_sha256);
    assert_eq!(pulled.size_bytes as usize, file_bytes.len());
    assert_eq!(fs::read(&pulled.saved_path)?, file_bytes);

    state_a.sync.stop().await;
    state_b.sync.stop().await;
    drop(node_a);
    drop(node_b);
    let _ = fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test]
async fn two_node_iroh_phase2_file_offer_auto_pull_sanitization_isolation_and_tamper_rejection()
-> SyncResult<()> {
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-p2-file-offer-{}", uuid::Uuid::new_v4()));
    let events_a: Arc<Mutex<Vec<(String, serde_json::Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let events_sink = events_a.clone();
    let emitter_a = Arc::new(move |ev: &str, payload: serde_json::Value| {
        if let Ok(mut list) = events_sink.lock() {
            list.push((ev.to_owned(), payload));
        }
    });

    let (state_a, node_a, state_b, node_b) =
        start_mutually_paired_nodes(&base_dir, Some(emitter_a), None).await?;
    let host_addr = node_a.local_endpoint_addr();

    let synced_uuid = {
        let mut lib = state_a.library.write().unwrap();
        lib.profiles[0].sync_to_phone = true;
        lib.profiles[0].sync_uuid.clone()
    };

    // Prepare a real file on Phone (Node B)
    let phone_src_dir = base_dir.join("phone-src");
    fs::create_dir_all(&phone_src_dir)?;
    let payload: Vec<u8> = (0..(140 * 1024usize))
        .map(|i| ((i.wrapping_mul(13) ^ 0x5A) & 0xff) as u8)
        .collect();
    let phone_file = phone_src_dir.join("airdrop-deck.pdf");
    fs::write(&phone_file, &payload)?;

    // Mint a ticket on Phone (Node B) bound strictly to Desktop (Node A)
    let ticket_ok = state_b
        .sync
        .blob_tickets()
        .mint_ticket(&node_a.node_id().to_string(), &phone_file)?;

    // 1. Send `file.offer` with path-traversal filename `../../evil.exe` -> MUST sanitize to `evil.exe`
    //    inside profile-isolated `<data_dir>/transfers/<syncUuid>/`!
    let offer_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "offer-traversal-1".into(),
            method: "file.offer".into(),
            params: json!({
                "ticketId": ticket_ok.ticket_id,
                "fileName": "../../evil.exe",
                "sizeBytes": ticket_ok.size_bytes,
                "sha256": ticket_ok.sha256,
                "mime": "application/octet-stream",
                "targetScope": synced_uuid,
            }),
        },
    )
    .await?;
    assert!(offer_resp.ok, "file.offer failed: {:?}", offer_resp.error);
    let offer_res = offer_resp.result.unwrap();
    assert_eq!(offer_res["accepted"], true);
    assert_eq!(offer_res["autoPullStarted"], true);
    assert_eq!(offer_res["savedName"], "evil.exe");

    // Wait for Desktop auto-pull to complete and emit `sync-file-received`!
    let isolated_dir = base_dir.join("data-a").join("transfers").join(&synced_uuid);
    let expected_saved = isolated_dir.join("evil.exe");
    for _ in 0..80 {
        if expected_saved.is_file() {
            let received = events_a
                .lock()
                .unwrap()
                .iter()
                .any(|(e, _)| e == "sync-file-received");
            if received {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        expected_saved.is_file(),
        "sanitized file must be saved strictly inside <data_dir>/transfers/<syncUuid>/evil.exe"
    );
    assert!(
        !base_dir.join("data-a").join("evil.exe").exists(),
        "path traversal MUST NOT escape isolated destination dir"
    );
    let (_, actual_sha) = compute_file_sha256(&expected_saved)?;
    assert_eq!(actual_sha, ticket_ok.sha256);

    // 2. Tampered SHA-256 in `file.offer` -> Desktop MUST reject, delete `.luma.part`, and mark transfer failed!
    let bad_sha = "0000000000000000000000000000000000000000000000000000000000000000";
    let tamper_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr,
        &RpcRequest {
            id: "offer-tamper-2".into(),
            method: "file.offer".into(),
            params: json!({
                "ticketId": ticket_ok.ticket_id,
                "fileName": "tampered.bin",
                "sizeBytes": ticket_ok.size_bytes,
                "sha256": bad_sha,
                "mime": "application/octet-stream",
                "targetScope": "workbench",
            }),
        },
    )
    .await?;
    assert!(tamper_resp.ok);

    let dl_dir = base_dir.join("data-a").join("downloads");
    let mut marked_failed = false;
    for _ in 0..80 {
        let is_failed = {
            let wb = state_a.workbench.read().unwrap();
            wb.transfer_history
                .iter()
                .any(|t| t.file_name == "tampered.bin" && t.status == "failed")
        };
        if is_failed {
            marked_failed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        marked_failed,
        "tampered SHA-256 offer MUST mark transfer failed"
    );
    assert!(
        !dl_dir.join("tampered.bin").exists(),
        "tampered file must never be finalized"
    );
    assert!(
        !dl_dir.join("tampered.bin.luma.part").exists(),
        "tampered transfer MUST delete .luma.part"
    );

    state_a.sync.stop().await;
    state_b.sync.stop().await;
    drop(node_a);
    drop(node_b);
    let _ = fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test]
async fn two_node_iroh_phase2_workbench_sync_bidirectional_conflict_and_tombstones()
-> SyncResult<()> {
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-p2-wb-sync-{}", uuid::Uuid::new_v4()));
    let events_a: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let ev_sink = events_a.clone();
    let emitter_a = Arc::new(move |ev: &str, _payload: serde_json::Value| {
        if let Ok(mut set) = ev_sink.lock() {
            set.insert(ev.to_owned());
        }
    });

    let (state_a, node_a, state_b, node_b) =
        start_mutually_paired_nodes(&base_dir, Some(emitter_a), None).await?;
    let host_addr = node_a.local_endpoint_addr();

    // Seed an existing sticky-note widget on Desktop
    {
        let mut wb = state_a.workbench.write().unwrap();
        wb.canvas_layout = json!({
            "version": 1,
            "activeBoardId": "board-main",
            "boards": [{
                "id": "board-main",
                "name": "主桌面",
                "wallpaper": "dots",
                "widgets": [{
                    "id": "memo-rpc-shared",
                    "type": "sticky-note",
                    "title": "项目里程碑",
                    "size": "S",
                    "tone": "amber",
                    "noteContent": "桌面端笔记：准备发布 v3.3.0"
                }]
            }]
        });
    }
    state_a.persist_workbench()?;

    let newer_ts = now_ms() + 120_000;
    let wb_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "wb-sync-1".into(),
            method: "workbench.sync".into(),
            params: json!({
                "memos": [
                    SyncedMemo {
                        id: "memo-rpc-shared".into(),
                        title: "项目里程碑".into(),
                        content: "手机端笔记：已完成工作台同步".into(),
                        items: vec![SyncedMemoCheckItem {
                            id: "chk-a".into(),
                            text: "核对双端字段名".into(),
                            done: true,
                        }],
                        updated_at_ms: newer_ts,
                        deleted: false,
                    }
                ],
                "cloudBookmarks": [
                    SyncedCloudBookmark {
                        id: "cbm-rpc-1".into(),
                        title: "夸克资料合集".into(),
                        provider_id: "quark".into(),
                        provider_name: "夸克网盘".into(),
                        clean_url: "https://pan.quark.cn/s/p2sync".into(),
                        extract_code: "6688".into(),
                        note: "phone bookmark".into(),
                        updated_at_ms: newer_ts,
                        deleted: false,
                    }
                ],
                "webTools": [
                    SyncedWebTool {
                        id: "tool.p2-ai".into(),
                        title: "AI 科研台".into(),
                        url: "https://example.com/ai".into(),
                        description: "跨端同步工具".into(),
                        accent_hex: "#7C3AED".into(),
                        icon: "sparkles".into(),
                        updated_at_ms: newer_ts,
                        deleted: false,
                    }
                ]
            }),
        },
    )
    .await?;
    assert!(wb_resp.ok, "workbench.sync failed: {:?}", wb_resp.error);
    let parsed: WorkbenchSyncResponse = serde_json::from_value(wb_resp.result.unwrap())?;
    assert_eq!(parsed.stats.memos_merged, 1);
    assert_eq!(parsed.stats.bookmarks_merged, 1);
    assert_eq!(parsed.stats.tools_merged, 1);

    // Conflict copy preserved + checklist items preserved!
    assert!(
        parsed
            .memos
            .iter()
            .any(|m| m.title.contains("（冲突副本）") && m.content.contains("桌面端笔记"))
    );
    let shared = parsed
        .memos
        .iter()
        .find(|m| m.id == "memo-rpc-shared")
        .unwrap();
    assert_eq!(shared.items.len(), 1);
    assert_eq!(shared.items[0].text, "核对双端字段名");
    assert!(events_a.lock().unwrap().contains("sync-workbench-updated"));
    assert!(events_a.lock().unwrap().contains("state-changed"));

    // Tombstone deletion of bookmark & tool + anti-resurrection check
    let del_ts = newer_ts + 50_000;
    let del_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr,
        &RpcRequest {
            id: "wb-sync-del".into(),
            method: "workbench.sync".into(),
            params: json!({
                "memos": [],
                "cloudBookmarks": [{
                    "id": "cbm-rpc-1",
                    "updatedAtMs": del_ts,
                    "deleted": true
                }],
                "webTools": [{
                    "id": "tool.p2-ai",
                    "updatedAtMs": del_ts,
                    "deleted": true
                }]
            }),
        },
    )
    .await?;
    assert!(del_resp.ok);
    {
        let wb = state_a.workbench.read().unwrap();
        assert!(!wb.cloud_bookmarks.iter().any(|b| b.id == "cbm-rpc-1"));
        assert!(!wb.custom_plugins.iter().any(|p| p.id == "tool.p2-ai"));
    }

    state_a.sync.stop().await;
    state_b.sync.stop().await;
    drop(node_a);
    drop(node_b);
    let _ = fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test]
async fn two_node_iroh_phase2_inbox_scoped_anti_collision_and_clipboard_delivery() -> SyncResult<()>
{
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-p2-inbox-{}", uuid::Uuid::new_v4()));
    let received_events: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = received_events.clone();
    let emitter_a = Arc::new(move |ev: &str, payload: serde_json::Value| {
        if ev == "sync-inbox-received"
            && let Ok(mut list) = sink.lock()
        {
            list.push(payload);
        }
    });

    let (state_a, node_a, state_b, node_b) =
        start_mutually_paired_nodes(&base_dir, Some(emitter_a), None).await?;
    let host_addr = node_a.local_endpoint_addr();

    let (profile_id, profile_name, synced_uuid) = {
        let mut lib = state_a.library.write().unwrap();
        lib.profiles[0].config.name = "跨境美区店铺-01".into();
        lib.profiles[0].sync_to_phone = true;
        (
            lib.profiles[0].id,
            lib.profiles[0].config.name.clone(),
            lib.profiles[0].sync_uuid.clone(),
        )
    };

    // 1. Scoped delivery (`scope = <syncUuid>`) -> MUST NEVER write Windows clipboard (`clipboard_written == false`)!
    let scoped_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "inbox-scoped-1".into(),
            method: "inbox.send".into(),
            params: json!({
                "id": "msg-scoped-1",
                "scope": synced_uuid,
                "kind": "totp",
                "content": "849201",
                "title": "Amazon 2FA 验证码",
                "createdAtMs": now_ms(),
            }),
        },
    )
    .await?;
    assert!(scoped_resp.ok);
    let s_res = scoped_resp.result.unwrap();
    assert_eq!(s_res["delivered"], true);
    assert_eq!(s_res["scope"], synced_uuid);

    // 2. Global clipboard delivery (`scope = "clipboard"`)
    let clip_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr.clone(),
        &RpcRequest {
            id: "inbox-clip-2".into(),
            method: "inbox.send".into(),
            params: json!({
                "id": "msg-clip-2",
                "scope": "clipboard",
                "kind": "url",
                "content": "https://example.com/shared-article",
                "title": "手机剪贴板链接",
                "createdAtMs": now_ms(),
            }),
        },
    )
    .await?;
    assert!(clip_resp.ok);
    assert_eq!(clip_resp.result.unwrap()["scope"], "clipboard");

    // 3. Oversized payload (> 64 KiB) MUST be rejected!
    let huge = "A".repeat(65 * 1024);
    let huge_resp = client_rpc_call(
        node_b.endpoint(),
        host_addr,
        &RpcRequest {
            id: "inbox-huge-3".into(),
            method: "inbox.send".into(),
            params: json!({
                "id": "msg-huge-3",
                "scope": "clipboard",
                "kind": "text",
                "content": huge,
                "title": "Too Big",
                "createdAtMs": now_ms(),
            }),
        },
    )
    .await?;
    assert!(!huge_resp.ok);
    assert_eq!(
        huge_resp.error.as_ref().map(|e| e.code.as_str()),
        Some("payload_too_large")
    );

    // Verify bounded in-memory ring + anti-collision invariants + zero secret leak in activity logs!
    let inbox = state_a.sync.list_inbox();
    assert_eq!(inbox.len(), 2);
    let scoped_item = inbox.iter().find(|i| i.id == "msg-scoped-1").unwrap();
    assert!(!scoped_item.clipboard_written);
    assert_eq!(scoped_item.profile_id, Some(profile_id));
    assert_eq!(scoped_item.profile_name, profile_name);
    assert_eq!(scoped_item.content, "849201");

    let clip_item = inbox.iter().find(|i| i.id == "msg-clip-2").unwrap();
    assert_eq!(clip_item.scope, "clipboard");
    assert!(!clip_item.clipboard_written);

    // TOTP content MUST NEVER appear in activity logs!
    {
        let acts = state_a.activities.lock().unwrap();
        assert!(
            acts.iter()
                .all(|a| !a.message.contains("849201") && !a.detail.contains("849201")),
            "TOTP code MUST NEVER leak into activity logs"
        );
    }
    assert_eq!(received_events.lock().unwrap().len(), 2);
    assert!(state_a.sync.dismiss_inbox_item("msg-scoped-1"));
    assert_eq!(state_a.sync.list_inbox().len(), 1);

    state_a.sync.stop().await;
    state_b.sync.stop().await;
    drop(node_a);
    drop(node_b);
    let _ = fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test]
async fn two_node_iroh_phase2_tabs_list_and_remote_tab_aggregation() -> SyncResult<()> {
    let base_dir =
        std::env::temp_dir().join(format!("lumabrowse-p2-tabs-list-{}", uuid::Uuid::new_v4()));
    let (state_a, node_a, state_b, node_b) =
        start_mutually_paired_nodes(&base_dir, None, None).await?;

    // On Peer B, create 1 synced profile + 1 non-synced profile and attach mock LiveBrowser sessions
    let (synced_pid, synced_uuid, unsynced_pid) = {
        let mut lib_b = state_b.library.write().unwrap();
        let pid1 = lib_b.profiles[0].id;
        lib_b.profiles[0].config.name = "手机互通主力窗".into();
        lib_b.profiles[0].sync_to_phone = true;
        let uuid1 = lib_b.profiles[0].sync_uuid.clone();

        let ids = lib_b
            .save_profile(
                0,
                ProfileConfig {
                    name: "本地私密窗".into(),
                    ..Default::default()
                },
                1,
            )
            .unwrap();
        (pid1, uuid1, ids[0])
    };

    // Populate live session tabs (including filtered dashboard/devtools/extension/about:blank URLs!)
    {
        let mut sessions = state_b.sessions.lock().unwrap();
        sessions.insert(
            synced_pid,
            Arc::new(LiveBrowser {
                profile_id: synced_pid,
                engine_family: "chromium".into(),
                engine_label: "Chromium".into(),
                pid: 99991,
                cdp_port: None,
                webdriver_port: None,
                webdriver_session: Mutex::new(None),
                bridge: None,
                alive: Arc::new(AtomicBool::new(true)),
                control: Mutex::new(None),
                tabs: Mutex::new(vec![
                    CdpTarget {
                        id: "t-dash".into(),
                        title: "Luma Dashboard".into(),
                        url: "http://127.0.0.1:45123/dashboard.html?token=abc".into(),
                        ws_url: String::new(),
                    },
                    CdpTarget {
                        id: "t-dev".into(),
                        title: "DevTools".into(),
                        url: "devtools://devtools/bundled/inspector.html".into(),
                        ws_url: String::new(),
                    },
                    CdpTarget {
                        id: "t-ext".into(),
                        title: "Ext".into(),
                        url: "chrome-extension://abcdef/popup.html".into(),
                        ws_url: String::new(),
                    },
                    CdpTarget {
                        id: "t-blank".into(),
                        title: "Blank".into(),
                        url: "about:blank".into(),
                        ws_url: String::new(),
                    },
                    CdpTarget {
                        id: "t-real-1".into(),
                        title: "Amazon Seller Central".into(),
                        url: "https://sellercentral.amazon.com/orders".into(),
                        ws_url: String::new(),
                    },
                    CdpTarget {
                        id: "t-real-2".into(),
                        title: "Stripe Dashboard".into(),
                        url: "https://dashboard.stripe.com/payments".into(),
                        ws_url: String::new(),
                    },
                ]),
                started_at: now(),
                launch_ms: AtomicU64::new(120),
                launch_mode: Mutex::new(Default::default()),
            }),
        );
        sessions.insert(
            unsynced_pid,
            Arc::new(LiveBrowser {
                profile_id: unsynced_pid,
                engine_family: "chromium".into(),
                engine_label: "Chromium".into(),
                pid: 99992,
                cdp_port: None,
                webdriver_port: None,
                webdriver_session: Mutex::new(None),
                bridge: None,
                alive: Arc::new(AtomicBool::new(true)),
                control: Mutex::new(None),
                tabs: Mutex::new(vec![CdpTarget {
                    id: "t-secret".into(),
                    title: "Private Local Tab".into(),
                    url: "https://private.internal.example/".into(),
                    ws_url: String::new(),
                }]),
                started_at: now(),
                launch_ms: AtomicU64::new(100),
                launch_mode: Mutex::new(Default::default()),
            }),
        );
    }

    // Desktop Node A aggregates live remote tabs from paired Peer B via `fetch_remote_tabs_from_peers`!
    let remote_tabs = fetch_remote_tabs_from_peers(&node_a).await;
    assert_eq!(
        remote_tabs.len(),
        2,
        "must filter out dashboard/devtools/extension/about:blank AND unsynced profiles: {remote_tabs:?}"
    );
    assert_eq!(remote_tabs[0].peer_node_id, node_b.node_id().to_string());
    assert_eq!(remote_tabs[0].sync_uuid, synced_uuid);
    assert_eq!(remote_tabs[0].env_name, "手机互通主力窗");
    assert_eq!(remote_tabs[0].title, "Amazon Seller Central");
    assert_eq!(
        remote_tabs[0].url,
        "https://sellercentral.amazon.com/orders"
    );
    assert!(remote_tabs[0].active);
    assert_eq!(remote_tabs[1].title, "Stripe Dashboard");
    assert!(!remote_tabs[1].active);

    // Clear mock sessions before shutdown so Drop doesn't try to kill fake PIDs
    state_b.sessions.lock().unwrap().clear();

    state_a.sync.stop().await;
    state_b.sync.stop().await;
    drop(node_a);
    drop(node_b);
    let _ = fs::remove_dir_all(&base_dir);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phase3_authenticated_pc_and_apollo() -> SyncResult<()> {
    use lumabrowse_lib::{network::proxy_bridge::ProxyBridge, sync::node::ALPN_RPC};
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let (a, host, b, phone) = start_mutually_paired_nodes(&dir, None, None).await?;
    let (pid, key) = {
        let mut lib = a.library.write().unwrap();
        let x = &mut lib.profiles[0];
        x.config.proxy = "socks5://alice:neverLeak@localhost:8888".into();
        x.last_tabs = vec![
            "file:///private".into(),
            "https://site.test/dashboard.html".into(),
            "https://user:neverLeak@site.test/account?token=neverLeak".into(),
        ];
        (x.id, x.sync_uuid.clone())
    };
    let call = |method: &str, params| {
        let r = RpcRequest {
            id: "p3".into(),
            method: method.into(),
            params,
        };
        let addr = host.local_endpoint_addr();
        let ep = phone.endpoint().clone();
        async move { client_rpc_call(&ep, addr, &r).await }
    };
    let info = call("device.info", json!({})).await?.result.unwrap();
    assert_eq!(info["appVersion"], env!("CARGO_PKG_VERSION"));
    for k in [
        "ai_quota_v2",
        "pc_health",
        "batch_group",
        "link_diagnostics",
        "events_stream",
        "ai_quota_radar",
        "pc_control",
        "apollo_companion",
        "scrcpy_companion",
        "cloud_sync_age",
    ] {
        assert_eq!(info["capabilityMap"][k], true);
        assert!(info["capabilities"].as_array().unwrap().contains(&json!(k)))
    }
    for mock in [false, true] {
        if mock {
            a.sync
                .companions
                .mock_apollo
                .lock()
                .unwrap()
                .replace(Default::default());
        }
        let v = call("companion.apollo_info", json!({}))
            .await?
            .result
            .unwrap();
        assert_eq!(
            v.as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<HashSet<_>>(),
            HashSet::from([
                "installed",
                "running",
                "serviceName",
                "version",
                "networkEndpoints",
                "hostAddresses",
                "httpsPort",
                "httpPort",
                "webUiUrl",
                "virtualDisplayRecommended",
                "downloadUrl",
                "artemisDownloadUrl",
                "moonlightDownloadUrl",
                "apps",
                "guidance"
            ])
        );
        if mock {
            let endpoints = v["networkEndpoints"].as_array().unwrap();
            assert_eq!(
                endpoints
                    .iter()
                    .map(|v| v["kind"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                vec!["lan", "tailscale", "zerotier", "wireguard"]
            );
            assert_eq!(v["hostAddresses"].as_array().unwrap().len(), 4);
            for (i, e) in endpoints.iter().enumerate() {
                assert_eq!(e["address"], v["hostAddresses"][i]);
                assert_eq!(e["priority"], i + 1);
            }
        }
        assert_eq!(v["httpsPort"], 47984);
        if mock {
            assert_eq!(v["installed"], true);
            assert_eq!(v["running"], true);
            assert_eq!(v["version"], "0.4.6-mock")
        }
    }
    let pc = |p| call("pc.control", p);
    let status = pc(json!({"action":"status"})).await?.result.unwrap();
    assert!(!status.to_string().contains("neverLeak"));
    assert_eq!(
        status["profiles"][0]["proxySummary"],
        "socks5://localhost:8888"
    );
    assert_eq!(status["profiles"][0]["activeUrl"], "https://site.test");
    assert_eq!(
        pc(json!({"action":"exec"})).await?.error.unwrap().code,
        "invalid_action"
    );
    assert_eq!(
        pc(json!({"action":"open_profile","syncUuid":"missing","profileId":pid}))
            .await?
            .error
            .unwrap()
            .code,
        "profile_not_found"
    );
    a.sessions.lock().unwrap().insert(
        pid,
        Arc::new(LiveBrowser {
            profile_id: pid,
            engine_family: "chromium".into(),
            engine_label: "QA".into(),
            pid: u32::MAX,
            cdp_port: None,
            webdriver_port: None,
            webdriver_session: Mutex::new(None),
            bridge: Some(Arc::new(ProxyBridge::start("")?)),
            alive: Arc::new(AtomicBool::new(true)),
            control: Mutex::new(None),
            tabs: Mutex::new(vec![]),
            started_at: now(),
            launch_ms: AtomicU64::new(1),
            launch_mode: Mutex::new(Default::default()),
        }),
    );
    for layout in ["grid", "tile", "cascade", "vertical"] {
        assert_eq!(
            pc(json!({"action":"arrange_windows","layout":layout}))
                .await?
                .result
                .unwrap()["layout"],
            layout
        )
    }
    assert_eq!(
        pc(json!({"action":"hot_swap_proxy","profileId":pid,"proxy":"--bad"}))
            .await?
            .error
            .unwrap()
            .code,
        "invalid_proxy"
    );
    for (raw, masked) in [
        ("http://a:neverLeak@localhost:8080", "http://localhost:8080"),
        ("", "direct"),
    ] {
        let v = pc(json!({"action":"hot_swap_proxy","syncUuid":key,"profileId":999,"proxy":raw}))
            .await?
            .result
            .unwrap();
        assert_eq!(v["proxySummary"], masked);
        assert!(!v.to_string().contains("neverLeak"));
    }
    assert_eq!(
        pc(json!({"action":"close_all"})).await?.result.unwrap()["closedCount"],
        1
    );
    host.remove_trusted_peer(&phone.node_id())?;
    let conn = phone
        .endpoint()
        .connect(host.local_endpoint_addr(), ALPN_RPC)
        .await?;
    let reason = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await?;
    assert!(
        matches!(reason,iroh::endpoint::ConnectionError::ApplicationClosed(ref e) if e.error_code.into_inner()==403)
    );
    a.sync.stop().await;
    b.sync.stop().await;
    drop((a, b));
    let _ = fs::remove_dir_all(dir);
    Ok(())
}

#[tokio::test]
async fn resetting_subscriptions_does_not_repeat_workbench_updates() -> SyncResult<()> {
    let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit: lumabrowse_lib::sync::SyncEventEmitter = Arc::new(move |name, value| {
        if name == "sync-peer-event" {
            let _ = tx.send(value);
        }
    });
    let (a, host, b, phone) = start_mutually_paired_nodes(&base, Some(emit), None).await?;
    b.sync
        .events
        .publish(None, "workbench", "workbench_updated", json!({}));
    let first = tokio::time::timeout(Duration::from_secs(6), rx.recv())
        .await?
        .unwrap();
    assert_eq!(first["kind"], "workbench_updated");
    let d = lumabrowse_lib::sync::diagnostics::run(&a, None, true).await?;
    assert_eq!(d["channels"][1]["ok"], true, "{d}");
    b.sync
        .events
        .publish(None, "ai_quota", "quota_updated", json!({}));
    let second = tokio::time::timeout(Duration::from_secs(6), rx.recv())
        .await?
        .unwrap();
    assert_eq!(second["kind"], "quota_updated", "{second}");
    assert_ne!(second["eventId"], first["eventId"]);
    a.sync.stop().await;
    b.sync.stop().await;
    drop((host, phone, a, b));
    let _ = fs::remove_dir_all(base);
    Ok(())
}

#[tokio::test]
async fn events_two_way_and_scoped_replay() -> SyncResult<()> {
    use lumabrowse_lib::sync::events::subscribe;
    let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let (a, host, b, phone) = start_mutually_paired_nodes(&base, None, None).await?;
    // Keep a real stream open while diagnostics run in the same direction.
    let (_ba, mut reverse) = subscribe(&host, phone.node_id(), 0).await?;
    for reset in [false, true] {
        let d = lumabrowse_lib::sync::diagnostics::run(&a, None, reset).await?;
        assert_eq!(d["relayStatus"], "disabled");
        assert_eq!(d["path"], "lan");
        assert_eq!(d["reset"], reset);
        assert_eq!(d["channels"].as_array().unwrap().len(), 4);
        assert!(
            d["channels"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v["ok"] == true && v["attempts"] == 1),
            "{d}"
        );
        assert!(!d.to_string().contains(&host.node_id().to_string()));
        b.sync.events.publish(
            None,
            "workbench",
            "workbench_updated",
            json!({"reset":reset}),
        );
        let event: serde_json::Value =
            tokio::time::timeout(Duration::from_secs(4), read_json_frame(&mut reverse)).await??;
        assert_eq!(event["kind"], "workbench_updated");
        assert_eq!(event["payload"]["reset"], reset);
    }
    a.sync.events.publish(
        Some(host.node_id()),
        "transfer",
        "download_completed",
        json!({"blobTicketId":"different-node"}),
    );
    a.sync.events.publish(
        Some(phone.node_id()),
        "ai_quota",
        "quota_updated",
        json!({"updatedAtMs":1}),
    );
    let (_ab, mut rx) = subscribe(&phone, host.node_id(), 0).await?;
    let event: serde_json::Value =
        tokio::time::timeout(Duration::from_secs(4), read_json_frame(&mut rx)).await??;
    assert_eq!(event["topic"], "ai_quota");
    host.remove_trusted_peer(&phone.node_id())?;
    a.sync
        .events
        .publish(None, "ai_quota", "quota_updated", json!({}));
    assert!(
        tokio::time::timeout(
            Duration::from_secs(5),
            read_json_frame::<_, serde_json::Value>(&mut rx)
        )
        .await?
        .is_err()
    );
    a.sync.stop().await;
    b.sync.stop().await;
    drop((host, phone, a, b));
    let _ = fs::remove_dir_all(base);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gateway_rejected_posts_drain_short_bodies_before_closing() -> SyncResult<()> {
    use lumabrowse_lib::sync::ai_quota::command;
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.join("state"), root.clone())?;
    let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
    let token = uuid::Uuid::new_v4().to_string();
    let input =
        json!({"action":"gateway","enabled":true,"port":port,"token":token,"independent":true});
    assert!(command(state.clone(), input.clone(), false).await.is_err());
    command(state.clone(), input, true).await?;
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    for _ in 0..10 {
        for (path, auth, host, code) in [
            ("/v1/chat/completions", None, None, 401),
            ("/v1/chat/completions", Some("wrong"), None, 401),
            (
                "/v1/responses",
                Some(token.as_str()),
                Some("external.invalid"),
                403,
            ),
            ("/v1/messages?unsafe=1", Some(token.as_str()), None, 404),
            ("/v1/not-allowed", Some(token.as_str()), None, 404),
        ] {
            let mut req = http
                .post(format!("http://127.0.0.1:{port}{path}"))
                .json(&json!({"model":"fixture","prompt":"x".repeat(4096)}));
            if let Some(key) = auth {
                req = req.bearer_auth(key)
            }
            if let Some(h) = host {
                req = req.header("host", h)
            }
            let response = req.send().await?;
            assert_eq!(response.status().as_u16(), code);
            let json = response.json::<serde_json::Value>().await?;
            assert_eq!(json["error"]["status"], code);
            assert!(!json.to_string().contains(&token));
        }
    }
    command(
        state.clone(),
        json!({"action":"gateway","enabled":false}),
        true,
    )
    .await?;
    drop(state);
    let _ = fs::remove_dir_all(root);
    Ok(())
}
