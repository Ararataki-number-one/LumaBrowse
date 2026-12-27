#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! Loopback Iroh test peer for LumaBrowse v3.2.0 & v3.3.0 E2E QA (NOT bundled into production binaries).
//!
//! Usage:
//!   v3.2.0 mode:
//!     mock_phone_peer --uri <lumapocket://pair/v2?...> --name <DeviceName> [--handoff-uuid <uuid>]
//!
//!   v3.3.0 Phase 2 full loopback scenario:
//!     mock_phone_peer --uri <lumapocket://pair/v2?...> --name <DeviceName> --phase2-scenario \
//!       --download-url <http://127.0.0.1:PORT/sample.bin> --download-sha256 <hex> \
//!       --sync-uuid <uuid> --env-name <profileName> --offer-file <path> [--report-file <path>]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh::{Endpoint, EndpointAddr, EndpointId, TransportAddr};
use lumabrowse_lib::sync::blob::{
    BlobService, BlobTicketStore, compute_file_sha256, pull_blob_from_peer,
};
use lumabrowse_lib::sync::node::{
    PairRequest, RpcMethodHandler, RpcRequest, RpcResponse, SyncNode, SyncNodeConfig, SyncResult,
    TrustedPeer, client_pair, client_rpc_call, parse_pairing_uri,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct DesktopReceivedFile {
    ticket_id: String,
    file_name: String,
    size_bytes: u64,
    expected_sha256: String,
    actual_sha256: String,
    sha256_match: bool,
    target_scope: String,
    saved_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Phase2Report {
    peer_node_id: String,
    desktop_node_id: String,
    remote_download_task_id: String,
    remote_download_ticket_id: String,
    remote_download_bytes: u64,
    remote_download_sha256: String,
    remote_download_sha256_match: bool,
    phone_offer_file_name: String,
    phone_offer_bytes: u64,
    phone_offer_sha256: String,
    phone_offer_accepted: bool,
    workbench_sync_memos_merged: usize,
    workbench_sync_bookmarks_merged: usize,
    workbench_sync_tools_merged: usize,
    scoped_inbox_delivered: bool,
    clipboard_inbox_delivered: bool,
    desktop_files_received: Vec<DesktopReceivedFile>,
    desktop_inboxes_received: Vec<Value>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn write_report_if_configured(path: Option<&Path>, report: &Arc<Mutex<Phase2Report>>) {
    if let Some(p) = path
        && let Ok(guard) = report.lock()
        && let Ok(bytes) = serde_json::to_vec_pretty(&*guard)
    {
        let _ = std::fs::write(p, bytes);
    }
}

fn build_phone_workbench_items(ts_ms: i64) -> (Value, Value, Value) {
    let memo = json!({
        "id": "memo-phone-phase2-01",
        "title": "手机同步待办 · Phase 2",
        "content": "核对东京站活动价格与库存节奏",
        "items": [
            { "id": "chk-p2-1", "text": "确认 Iroh 隔空快传 SHA-256", "done": true },
            { "id": "chk-p2-2", "text": "复核 Bento 便签双向同步", "done": false }
        ],
        "updatedAtMs": ts_ms,
        "deleted": false
    });
    let bookmark = json!({
        "id": "bm-phone-phase2-01",
        "title": "夸克素材包 · Phase 2",
        "providerId": "quark",
        "providerName": "夸克网盘",
        "cleanUrl": "https://pan.quark.cn/s/phase2demo88",
        "extractCode": "8866",
        "note": "手机工作台同步收藏",
        "updatedAtMs": ts_ms,
        "deleted": false
    });
    let web_tool = json!({
        "id": "tool-phone-phase2-01",
        "title": "汇率换算助手",
        "url": "https://fx.example.com/",
        "description": "手机端同步至桌面的效率工具卡片",
        "accentHex": "#059669",
        "icon": "sparkles",
        "updatedAtMs": ts_ms,
        "deleted": false
    });
    (memo, bookmark, web_tool)
}

#[tokio::main]
async fn main() -> SyncResult<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut uri = String::new();
    let mut name = String::from("PocketChat · Android");
    let mut handoff_uuid = String::new();
    let mut phase2_scenario = false;
    let mut download_url = String::new();
    let mut download_sha256 = String::new();
    let mut sync_uuid = String::new();
    let mut env_name = String::from("日本主力店铺 · 01");
    let mut offer_file = String::new();
    let mut report_file: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--uri" if i + 1 < args.len() => {
                uri = args[i + 1].clone();
                i += 2;
            }
            "--name" if i + 1 < args.len() => {
                name = args[i + 1].clone();
                i += 2;
            }
            "--handoff-uuid" if i + 1 < args.len() => {
                handoff_uuid = args[i + 1].clone();
                i += 2;
            }
            "--phase2-scenario" => {
                phase2_scenario = true;
                i += 1;
            }
            "--download-url" if i + 1 < args.len() => {
                download_url = args[i + 1].clone();
                i += 2;
            }
            "--download-sha256" if i + 1 < args.len() => {
                download_sha256 = args[i + 1].trim().to_ascii_lowercase();
                i += 2;
            }
            "--sync-uuid" if i + 1 < args.len() => {
                sync_uuid = args[i + 1].clone();
                i += 2;
            }
            "--env-name" if i + 1 < args.len() => {
                env_name = args[i + 1].clone();
                i += 2;
            }
            "--offer-file" if i + 1 < args.len() => {
                offer_file = args[i + 1].clone();
                i += 2;
            }
            "--report-file" if i + 1 < args.len() => {
                report_file = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }

    if uri.is_empty() {
        return Err("missing --uri argument".into());
    }

    let parsed = parse_pairing_uri(&uri)?;
    let mut host_addr = EndpointAddr::new(parsed.node_id);
    for sock in &parsed.addrs {
        host_addr.addrs.insert(TransportAddr::Ip(*sock));
    }

    let peer_dir = std::env::temp_dir().join(format!("luma-mock-peer-{}", uuid::Uuid::new_v4()));

    if !phase2_scenario {
        return run_phase1_peer(peer_dir, parsed, host_addr, name, handoff_uuid, sync_uuid).await;
    }

    run_phase2_peer(
        peer_dir,
        parsed,
        host_addr,
        name,
        download_url,
        download_sha256,
        sync_uuid,
        env_name,
        offer_file,
        report_file,
    )
    .await
}

async fn run_phase1_peer(
    peer_dir: PathBuf,
    parsed: lumabrowse_lib::sync::node::ParsedPairingUri,
    host_addr: EndpointAddr,
    name: String,
    handoff_uuid: String,
    control_uuid: String,
) -> SyncResult<()> {
    let peer_node =
        SyncNode::start(SyncNodeConfig::loopback(peer_dir.clone(), name.clone())).await?;

    let peer_addr = peer_node.local_endpoint_addr();
    let peer_relay = peer_addr.relay_urls().next().map(ToString::to_string);
    let peer_direct_addrs: Vec<String> = peer_addr.ip_addrs().map(ToString::to_string).collect();

    let pair_resp = tokio::time::timeout(
        Duration::from_secs(20),
        client_pair(
            peer_node.endpoint(),
            host_addr.clone(),
            &PairRequest {
                code: parsed.code,
                name,
                platform: "android".into(),
                relay_url: peer_relay,
                addrs: peer_direct_addrs,
            },
        ),
    )
    .await??;

    if !pair_resp.ok {
        let _ = std::fs::remove_dir_all(&peer_dir);
        return Err(format!("pairing rejected: {:?}", pair_resp.error).into());
    }

    if !control_uuid.is_empty() {
        let call = |method: &str, params| {
            let req = RpcRequest {
                id: "p3".into(),
                method: method.into(),
                params,
            };
            let ep = peer_node.endpoint().clone();
            let addr = host_addr.clone();
            async move {
                let r = client_rpc_call(&ep, addr, &req).await?;
                r.result.ok_or_else(|| "Phase 3 RPC failed".into()) as SyncResult<Value>
            }
        };
        let action = |action: &str, proxy: &str| {
            call(
                "pc.control",
                json!({"action":action,"syncUuid":control_uuid,"proxy":proxy}),
            )
        };
        let apollo = call("companion.apollo_info", json!({})).await?;
        assert_eq!(apollo["httpsPort"], 47984);
        assert_eq!(action("open_profile", "").await?["running"], true);
        let v = action("hot_swap_proxy", "http://qa:privateQA@127.0.0.1:65432").await?;
        assert_eq!(v["proxySummary"], "http://127.0.0.1:65432");
        let status = action("status", "").await?;
        if status.to_string().contains("privateQA")
            || !status["profiles"]
                .as_array()
                .ok_or("missing profiles")?
                .iter()
                .any(|p| {
                    p["syncUuid"] == control_uuid && p["proxySummary"] == "http://127.0.0.1:65432"
                })
        {
            return Err("status mask failed".into());
        }
        assert_eq!(
            action("hot_swap_proxy", "").await?["proxySummary"],
            "direct"
        );
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert_eq!(action("arrange_windows", "").await?["layout"], "grid");
        println!("PHASE3_READY");
    }
    if !handoff_uuid.is_empty() {
        let rpc_resp = tokio::time::timeout(
            Duration::from_secs(15),
            client_rpc_call(
                peer_node.endpoint(),
                host_addr,
                &RpcRequest {
                    id: "qa-handoff-1".into(),
                    method: "env.handoff_acquire".into(),
                    params: json!({
                        "syncUuid": handoff_uuid,
                        "closeDesktop": false
                    }),
                },
            ),
        )
        .await??;
        if !rpc_resp.ok {
            let _ = std::fs::remove_dir_all(&peer_dir);
            return Err(format!("handoff_acquire failed: {:?}", rpc_resp.error).into());
        }
    }

    peer_node.close().await;
    let _ = std::fs::remove_dir_all(&peer_dir);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_phase2_peer(
    peer_dir: PathBuf,
    parsed: lumabrowse_lib::sync::node::ParsedPairingUri,
    host_addr: EndpointAddr,
    name: String,
    download_url: String,
    download_sha256: String,
    sync_uuid: String,
    env_name: String,
    offer_file: String,
    report_file: Option<PathBuf>,
) -> SyncResult<()> {
    let ticket_store = Arc::new(BlobTicketStore::new());
    let blob_svc = BlobService::new(ticket_store.clone());
    let endpoint_slot: Arc<OnceLock<Endpoint>> = Arc::new(OnceLock::new());
    let report = Arc::new(Mutex::new(Phase2Report {
        desktop_node_id: parsed.node_id.to_string(),
        ..Default::default()
    }));

    let wb_ts = now_ms();
    let (phone_memo, phone_bookmark, phone_tool) = build_phone_workbench_items(wb_ts);

    let rpc_handler = build_phase2_peer_rpc_handler(
        endpoint_slot.clone(),
        host_addr.clone(),
        peer_dir.join("received_from_desktop"),
        sync_uuid.clone(),
        env_name.clone(),
        phone_memo.clone(),
        phone_bookmark.clone(),
        phone_tool.clone(),
        report.clone(),
        report_file.clone(),
    );

    let mut cfg = SyncNodeConfig::loopback(peer_dir.clone(), name.clone());
    cfg.rpc_handler = Some(rpc_handler);
    cfg.blob_handler = Some(Arc::new(move |remote_id: EndpointId, conn| {
        let svc = blob_svc.clone();
        Box::pin(async move { svc.handle_connection(remote_id, conn).await })
    }));

    let peer_node = SyncNode::start(cfg).await?;
    let _ = endpoint_slot.set(peer_node.endpoint().clone());
    if let Ok(mut guard) = report.lock() {
        guard.peer_node_id = peer_node.node_id().to_string();
    }

    let peer_addr = peer_node.local_endpoint_addr();
    let peer_relay = peer_addr.relay_urls().next().map(ToString::to_string);
    let peer_direct_addrs: Vec<String> = peer_addr.ip_addrs().map(ToString::to_string).collect();

    // 1. Pair over real loopback Iroh /lumapocket/pair/1 (Desktop approves PairConfirmModal)
    let pair_resp = tokio::time::timeout(
        Duration::from_secs(25),
        client_pair(
            peer_node.endpoint(),
            host_addr.clone(),
            &PairRequest {
                code: parsed.code,
                name: name.clone(),
                platform: "android".into(),
                relay_url: peer_relay,
                addrs: peer_direct_addrs,
            },
        ),
    )
    .await??;

    if !pair_resp.ok {
        peer_node.close().await;
        let _ = std::fs::remove_dir_all(&peer_dir);
        return Err(format!("pairing rejected: {:?}", pair_resp.error).into());
    }

    // Trust Desktop on peer_node so Desktop can dial back into peer_node /lumapocket/blob/1 & /rpc/1
    let ts_now = now_ms();
    peer_node.upsert_trusted_peer(TrustedPeer {
        node_id: parsed.node_id.to_string(),
        name: pair_resp
            .device_name
            .clone()
            .unwrap_or_else(|| "LumaBrowse Desktop".into()),
        platform: "windows".into(),
        paired_at_ms: ts_now,
        last_seen_ms: ts_now,
        relay_url: parsed.relay_url.as_ref().map(ToString::to_string),
        direct_addrs: parsed.addrs.iter().map(ToString::to_string).collect(),
    })?;

    // 2. Remote Download (`download.submit` -> poll `download.status` -> pull `/lumapocket/blob/1` -> SHA-256 match)
    if !download_url.is_empty() {
        let submit_resp = tokio::time::timeout(
            Duration::from_secs(15),
            client_rpc_call(
                peer_node.endpoint(),
                host_addr.clone(),
                &RpcRequest {
                    id: "p2-dl-submit".into(),
                    method: "download.submit".into(),
                    params: json!({
                        "kind": "cloud",
                        "rawText": download_url,
                        "syncUuid": sync_uuid,
                        "autoPullBack": true
                    }),
                },
            ),
        )
        .await??;
        if !submit_resp.ok {
            peer_node.close().await;
            let _ = std::fs::remove_dir_all(&peer_dir);
            return Err(format!("download.submit failed: {:?}", submit_resp.error).into());
        }
        let task_id = submit_resp
            .result
            .as_ref()
            .and_then(|v| v.get("taskId"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if task_id.is_empty() {
            return Err("download.submit response missing taskId".into());
        }

        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        let (ticket_id, server_sha256, file_name) = loop {
            let status_resp = tokio::time::timeout(
                Duration::from_secs(10),
                client_rpc_call(
                    peer_node.endpoint(),
                    host_addr.clone(),
                    &RpcRequest {
                        id: format!("p2-dl-status-{}", uuid::Uuid::new_v4()),
                        method: "download.status".into(),
                        params: json!({ "taskId": task_id }),
                    },
                ),
            )
            .await??;
            if status_resp.ok
                && let Some(task) = status_resp
                    .result
                    .as_ref()
                    .and_then(|v| v.get("tasks"))
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
            {
                let st = task.get("status").and_then(Value::as_str).unwrap_or("");
                if st == "failed" || st == "cancelled" {
                    let msg = task.get("error").and_then(Value::as_str).unwrap_or("");
                    return Err(
                        format!("remote download task {task_id} ended in {st}: {msg}").into(),
                    );
                }
                if st == "completed" {
                    let t_id = task
                        .get("blobTicketId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let s_sha = task
                        .get("sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let f_name = task
                        .get("fileName")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("remote-downloaded.bin")
                        .to_owned();
                    if !t_id.is_empty() {
                        break (t_id, s_sha, f_name);
                    }
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(format!(
                    "timed out waiting for download.status completed + blobTicketId for {task_id}"
                )
                .into());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };

        let pull_dir = peer_dir.join("pulled_remote_downloads");
        let pull_res = pull_blob_from_peer(
            peer_node.endpoint(),
            host_addr.clone(),
            &ticket_id,
            &pull_dir,
            &file_name,
            if download_sha256.is_empty() {
                Some(server_sha256.as_str())
            } else {
                Some(download_sha256.as_str())
            },
            None,
            |_| {},
        )
        .await?;

        let (pulled_size, pulled_sha) = compute_file_sha256(&pull_res.saved_path)?;
        let sha_match = (download_sha256.is_empty() || pulled_sha == download_sha256)
            && (server_sha256.is_empty() || pulled_sha == server_sha256);
        if !sha_match {
            return Err(format!(
                "remote download blob SHA-256 mismatch: pulled={pulled_sha} expected={download_sha256} server={server_sha256}"
            )
            .into());
        }

        if let Ok(mut guard) = report.lock() {
            guard.remote_download_task_id = task_id;
            guard.remote_download_ticket_id = ticket_id;
            guard.remote_download_bytes = pulled_size;
            guard.remote_download_sha256 = pulled_sha;
            guard.remote_download_sha256_match = true;
        }
    }

    // 3. Phone -> Desktop AirDrop `file.offer` (Desktop auto-pulls via `/lumapocket/blob/1`)
    if !offer_file.is_empty() {
        let offer_path = PathBuf::from(&offer_file);
        let desktop_id_str = parsed.node_id.to_string();
        let ticket = ticket_store.mint_ticket(&desktop_id_str, &offer_path)?;

        let offer_resp = tokio::time::timeout(
            Duration::from_secs(15),
            client_rpc_call(
                peer_node.endpoint(),
                host_addr.clone(),
                &RpcRequest {
                    id: "p2-file-offer".into(),
                    method: "file.offer".into(),
                    params: json!({
                        "ticketId": ticket.ticket_id,
                        "fileName": ticket.file_name,
                        "sizeBytes": ticket.size_bytes,
                        "sha256": ticket.sha256,
                        "mime": ticket.mime,
                        "targetScope": "workbench"
                    }),
                },
            ),
        )
        .await??;
        if !offer_resp.ok {
            return Err(format!("file.offer failed: {:?}", offer_resp.error).into());
        }
        let accepted = offer_resp
            .result
            .as_ref()
            .and_then(|v| v.get("accepted"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !accepted {
            return Err("desktop did not accept phone file.offer".into());
        }
        if let Ok(mut guard) = report.lock() {
            guard.phone_offer_file_name = ticket.file_name;
            guard.phone_offer_bytes = ticket.size_bytes;
            guard.phone_offer_sha256 = ticket.sha256;
            guard.phone_offer_accepted = true;
        }
    }

    // 4. Phone -> Desktop `workbench.sync` (memo + cloud bookmark + custom web tool)
    let wb_resp = tokio::time::timeout(
        Duration::from_secs(15),
        client_rpc_call(
            peer_node.endpoint(),
            host_addr.clone(),
            &RpcRequest {
                id: "p2-workbench-sync".into(),
                method: "workbench.sync".into(),
                params: json!({
                    "memos": [phone_memo],
                    "cloudBookmarks": [phone_bookmark],
                    "webTools": [phone_tool],
                }),
            },
        ),
    )
    .await??;
    if !wb_resp.ok {
        return Err(format!("workbench.sync failed: {:?}", wb_resp.error).into());
    }
    if let Some(stats) = wb_resp.result.as_ref().and_then(|v| v.get("stats"))
        && let Ok(mut guard) = report.lock()
    {
        guard.workbench_sync_memos_merged = stats
            .get("memosMerged")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        guard.workbench_sync_bookmarks_merged = stats
            .get("bookmarksMerged")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        guard.workbench_sync_tools_merged = stats
            .get("toolsMerged")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
    }

    // 5. Phone -> Desktop `inbox.send` (scoped anti-collision URL + clipboard radar text)
    if !sync_uuid.is_empty() {
        let scoped_resp = tokio::time::timeout(
            Duration::from_secs(10),
            client_rpc_call(
                peer_node.endpoint(),
                host_addr.clone(),
                &RpcRequest {
                    id: "p2-inbox-scoped".into(),
                    method: "inbox.send".into(),
                    params: json!({
                        "id": "inbox-scoped-phase2-01",
                        "scope": sync_uuid,
                        "kind": "url",
                        "content": "https://seller.example.jp/campaigns/scoped-promo",
                        "title": "东京站限时活动入口（定向）",
                        "createdAtMs": now_ms()
                    }),
                },
            ),
        )
        .await??;
        if !scoped_resp.ok {
            return Err(format!("scoped inbox.send failed: {:?}", scoped_resp.error).into());
        }
        if let Ok(mut guard) = report.lock() {
            guard.scoped_inbox_delivered = scoped_resp
                .result
                .as_ref()
                .and_then(|v| v.get("delivered"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
        }
    }

    let clip_resp = tokio::time::timeout(
        Duration::from_secs(10),
        client_rpc_call(
            peer_node.endpoint(),
            host_addr,
            &RpcRequest {
                id: "p2-inbox-clip".into(),
                method: "inbox.send".into(),
                params: json!({
                    "id": "inbox-clip-phase2-02",
                    "scope": "clipboard",
                    "kind": "text",
                    "content": "LumaPocket-Radar-Sync-2026",
                    "title": "手机剪贴板雷达片段",
                    "createdAtMs": now_ms()
                }),
            },
        ),
    )
    .await??;
    if !clip_resp.ok {
        return Err(format!("clipboard inbox.send failed: {:?}", clip_resp.error).into());
    }
    if let Ok(mut guard) = report.lock() {
        guard.clipboard_inbox_delivered = clip_resp
            .result
            .as_ref()
            .and_then(|v| v.get("delivered"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }

    write_report_if_configured(report_file.as_deref(), &report);
    if let Ok(guard) = report.lock()
        && let Ok(line) = serde_json::to_string(&*guard)
    {
        println!("PHASE2_READY:{line}");
        let _ = std::io::stdout().flush();
    }

    // Stay alive serving `tabs.list`, `file.offer`, `workbench.sync`, and `inbox.send` until stdin EOF
    let wait_stdin = tokio::task::spawn_blocking(|| {
        let mut sink = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut sink);
    });
    let _ = tokio::time::timeout(Duration::from_secs(180), wait_stdin).await;

    write_report_if_configured(report_file.as_deref(), &report);
    peer_node.close().await;
    let _ = std::fs::remove_dir_all(&peer_dir);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_phase2_peer_rpc_handler(
    endpoint_slot: Arc<OnceLock<Endpoint>>,
    host_addr: EndpointAddr,
    receive_dir: PathBuf,
    sync_uuid: String,
    env_name: String,
    phone_memo: Value,
    phone_bookmark: Value,
    phone_tool: Value,
    report: Arc<Mutex<Phase2Report>>,
    report_file: Option<PathBuf>,
) -> RpcMethodHandler {
    Arc::new(move |_remote_id: EndpointId, req: RpcRequest| {
        let endpoint_slot = endpoint_slot.clone();
        let host_addr = host_addr.clone();
        let receive_dir = receive_dir.clone();
        let sync_uuid = sync_uuid.clone();
        let env_name = env_name.clone();
        let phone_memo = phone_memo.clone();
        let phone_bookmark = phone_bookmark.clone();
        let phone_tool = phone_tool.clone();
        let report = report.clone();
        let report_file = report_file.clone();

        Box::pin(async move {
            match req.method.as_str() {
                "tabs.list" => {
                    let tabs = vec![
                        json!({
                            "syncUuid": sync_uuid,
                            "envName": env_name,
                            "title": "Amazon Seller Central · 东京实时订单",
                            "url": "https://seller.example.jp/orders/live",
                            "active": true
                        }),
                        json!({
                            "syncUuid": sync_uuid,
                            "envName": env_name,
                            "title": "跨境库存补货看板 · Q4 追踪",
                            "url": "https://seller.example.jp/inventory/q4",
                            "active": false
                        }),
                    ];
                    Some(RpcResponse::ok(req.id, json!({ "tabs": tabs })))
                }
                "workbench.sync" => Some(RpcResponse::ok(
                    req.id,
                    json!({
                        "serverNowMs": now_ms(),
                        "memos": [phone_memo],
                        "cloudBookmarks": [phone_bookmark],
                        "webTools": [phone_tool],
                        "stats": {
                            "memosMerged": 1,
                            "bookmarksMerged": 1,
                            "toolsMerged": 1
                        }
                    }),
                )),
                "inbox.send" => {
                    let scope = req
                        .params
                        .get("scope")
                        .and_then(Value::as_str)
                        .unwrap_or("clipboard")
                        .to_owned();
                    if let Ok(mut guard) = report.lock() {
                        guard.desktop_inboxes_received.push(req.params.clone());
                    }
                    write_report_if_configured(report_file.as_deref(), &report);
                    if let Ok(line) = serde_json::to_string(&req.params) {
                        println!("EVENT:DESKTOP_INBOX_RECEIVED:{line}");
                        let _ = std::io::stdout().flush();
                    }
                    Some(RpcResponse::ok(
                        req.id,
                        json!({ "delivered": true, "scope": scope }),
                    ))
                }
                "file.offer" => {
                    let ticket_id = req
                        .params
                        .get("ticketId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let file_name = req
                        .params
                        .get("fileName")
                        .and_then(Value::as_str)
                        .unwrap_or("desktop-file.bin")
                        .to_owned();
                    let expected_sha = req
                        .params
                        .get("sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let target_scope = req
                        .params
                        .get("targetScope")
                        .and_then(Value::as_str)
                        .unwrap_or("workbench")
                        .to_owned();

                    if ticket_id.is_empty() {
                        return Some(RpcResponse::err(
                            req.id,
                            "invalid_params",
                            "missing ticketId",
                        ));
                    }

                    if let Some(ep) = endpoint_slot.get().cloned() {
                        let ticket_bg = ticket_id.clone();
                        let name_bg = file_name.clone();
                        let sha_bg = expected_sha.clone();
                        let scope_bg = target_scope.clone();
                        let report_bg = report.clone();
                        let report_file_bg = report_file.clone();

                        tokio::spawn(async move {
                            let res = pull_blob_from_peer(
                                &ep,
                                host_addr,
                                &ticket_bg,
                                &receive_dir,
                                &name_bg,
                                if sha_bg.is_empty() {
                                    None
                                } else {
                                    Some(sha_bg.as_str())
                                },
                                None,
                                |_| {},
                            )
                            .await;

                            if let Ok(pull) = res {
                                let actual_sha = compute_file_sha256(&pull.saved_path)
                                    .map(|(_, h)| h)
                                    .unwrap_or_default();
                                let rec = DesktopReceivedFile {
                                    ticket_id: ticket_bg,
                                    file_name: pull.file_name,
                                    size_bytes: pull.size_bytes,
                                    expected_sha256: sha_bg.clone(),
                                    actual_sha256: actual_sha.clone(),
                                    sha256_match: sha_bg.is_empty() || actual_sha == sha_bg,
                                    target_scope: scope_bg,
                                    saved_path: pull.saved_path.display().to_string(),
                                };
                                if let Ok(mut guard) = report_bg.lock() {
                                    guard.desktop_files_received.push(rec.clone());
                                }
                                write_report_if_configured(report_file_bg.as_deref(), &report_bg);
                                if let Ok(line) = serde_json::to_string(&rec) {
                                    println!("EVENT:DESKTOP_FILE_RECEIVED:{line}");
                                    let _ = std::io::stdout().flush();
                                }
                            }
                        });
                    }

                    Some(RpcResponse::ok(
                        req.id,
                        json!({
                            "accepted": true,
                            "autoPullStarted": true,
                            "savedName": file_name
                        }),
                    ))
                }
                _ => None,
            }
        })
    })
}
