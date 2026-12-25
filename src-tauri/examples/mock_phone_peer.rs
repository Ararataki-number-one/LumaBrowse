//! Loopback Iroh test peer for LumaBrowse v3.2.0 E2E QA (NOT bundled into production binaries).
//!
//! Usage:
//!   mock_phone_peer --uri <lumapocket://pair/v2?...> --name <DeviceName> [--handoff-uuid <uuid>]

use std::time::Duration;

use iroh::{EndpointAddr, TransportAddr};
use lumabrowse_lib::sync::node::{
    PairRequest, RpcRequest, SyncNode, SyncNodeConfig, SyncResult, client_pair, client_rpc_call,
    parse_pairing_uri,
};
use serde_json::json;

#[tokio::main]
async fn main() -> SyncResult<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut uri = String::new();
    let mut name = String::from("PocketChat · Android");
    let mut handoff_uuid = String::new();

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
            _ => i += 1,
        }
    }

    if uri.is_empty() {
        return Err("missing --uri argument".into());
    }

    let parsed = parse_pairing_uri(&uri)?;
    let mut host_addr = EndpointAddr::new(parsed.node_id);
    for sock in parsed.addrs {
        host_addr.addrs.insert(TransportAddr::Ip(sock));
    }

    let peer_dir = std::env::temp_dir().join(format!("luma-mock-peer-{}", uuid::Uuid::new_v4()));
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
