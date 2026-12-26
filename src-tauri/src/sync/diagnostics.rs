//! Diagnostics use real handshakes. No proxy destination or file ticket is sent.
use super::{events, node::*};
use crate::core::state::AppState;
use iroh::{EndpointId, TransportAddr, Watcher};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::timeout;

async fn probe(
    node: &SyncNode,
    peer: EndpointId,
    alpn: &'static [u8],
) -> SyncResult<(String, u128)> {
    if !node.is_trusted(&peer) {
        return Err("not paired".into());
    }
    let c = if alpn == ALPN_EVENTS {
        let (c, _rx) = events::subscribe(node, peer, now()).await?;
        c
    } else {
        let c = node
            .endpoint()
            .connect(node.resolve_peer_addr(peer).await, alpn)
            .await?;
        let (mut send, mut recv) = c.open_bi().await?;
        let frame = if alpn == ALPN_RPC {
            json!({"method":"device.info","id":"diag","params":{}})
        } else {
            json!({"type":"probe"})
        };
        write_json_frame(&mut send, &frame).await?;
        send.finish()?;
        let v: Value = read_json_frame(&mut recv).await?;
        if v["ok"] != true
            || if alpn == ALPN_RPC {
                !v["result"].is_object() || v["id"] != "diag"
            } else {
                v["type"] != "probe" || v["alpn"] != std::str::from_utf8(alpn)?
            }
        {
            return Err("handshake failed".into());
        }
        c
    };
    let paths = c.paths();
    let Some(path) = paths.iter().find(|p| p.is_selected()) else {
        return Ok(("unknown".into(), 0));
    };
    let route = match path.remote_addr() {
        TransportAddr::Relay(_) => "relay",
        TransportAddr::Ip(s) => {
            if super::proxy_tunnel::is_forbidden_ip(s.ip()) {
                "lan"
            } else {
                "wan"
            }
        }
        _ => "unknown",
    };
    Ok((route.into(), path.rtt().as_millis().max(1)))
}
fn now() -> i64 {
    crate::core::model::now_ms()
}
async fn run_one(node: &SyncNode, peer: Option<EndpointId>, alpn: &'static [u8]) -> Value {
    let time = Instant::now();
    let result = if let Some(id) = peer {
        timeout(Duration::from_secs(6), probe(node, id, alpn))
            .await
            .ok()
            .and_then(Result::ok)
    } else {
        None
    };
    let (path, rtt) = result.clone().unwrap_or_default();
    json!({"alpn":String::from_utf8_lossy(alpn),"ok":result.is_some(),"path":path,"rttMs":if rtt==0{None}else{Some(rtt)},"durationMs":time.elapsed().as_millis(),"error":if peer.is_none(){"尚未配对"}else if result.is_none(){"通道不可达或对端版本过低"}else{""}})
}
pub async fn run(state: &Arc<AppState>, node_id: Option<&str>, reset: bool) -> SyncResult<Value> {
    let node = state.sync.current_node().ok_or("节点尚未启动")?;
    let id = if let Some(key) = node_id.filter(|s| !s.is_empty()) {
        let id = key.parse::<EndpointId>().map_err(|_| "无效设备")?;
        if !node.is_trusted(&id) {
            return Err("设备未受信任".into());
        }
        Some(id)
    } else {
        node.list_trusted_peers()
            .first()
            .and_then(|p| p.node_id.parse().ok())
    };
    if reset {
        state.sync.reset_connections(&node).await;
    }
    let (rpc, stream, proxy, blob) = tokio::join!(
        run_one(&node, id, ALPN_RPC),
        run_one(&node, id, ALPN_EVENTS),
        run_one(&node, id, ALPN_PROXY),
        run_one(&node, id, ALPN_BLOB)
    );
    let ep = node.endpoint();
    let statuses = ep.home_relay_status().get();
    let online = statuses.iter().any(|r| r.is_connected());
    let relay_ms = ep.net_report().get().and_then(|report| {
        report
            .relay_latency
            .iter()
            .filter(|(_, url, _)| statuses.iter().any(|r| r.is_connected() && r.url() == *url))
            .map(|(_, _, d)| d.as_millis().max(1))
            .min()
    });
    let proxy_on =
        crate::network::proxy_bridge::system_proxy_url_for_host("ipwho.is", 443, true).is_some();
    let tun=ipconfig::get_adapters().unwrap_or_default().iter().any(|a|{
 if a.oper_status()!=ipconfig::OperStatus::IfOperStatusUp{return false}
 let n=format!("{} {}",a.friendly_name(),a.description()).to_ascii_lowercase();
 ["clash","mihomo","meta"].iter().any(|t|n.contains(t))||a.ip_addresses().iter().any(|ip|matches!(ip,std::net::IpAddr::V4(v)if matches!(v.octets(),[198,18..=19,_,_])))
 });
    let hint = node.node_id().to_string();
    Ok(
        json!({"nodeRunning":true,"nodeSummary":format!("{}…{}",&hint[..6],&hint[hint.len()-4..]),"localOnly":node.local_only,"relayStatus":if node.local_only{"disabled"}else if online{"connected"}else{"unavailable"},"relayRttMs":relay_ms,"paired":id.is_some(),"path":rpc["path"],"rttMs":rpc["rttMs"],"channels":[rpc,stream,proxy,blob],"systemProxy":proxy_on,"tunDetected":tun,"reset":reset}),
    )
}
