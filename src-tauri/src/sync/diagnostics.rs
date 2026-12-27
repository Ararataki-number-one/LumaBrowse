//! Diagnostics use read-only handshakes. Never register a subscription or send a file ticket.
use super::node::*;
use crate::core::context::AppState;
use iroh::{EndpointId, TransportAddr, Watcher};
use serde_json::{Value, json};
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
const RESET_RETRY_DELAY: Duration = Duration::from_millis(400);

struct Measurement {
    path: &'static str,
    rtt_ms: Option<u128>,
    diagnostics_advertised: bool,
}

fn advertises_probes(info: &Value) -> bool {
    info["capabilityMap"]["link_diagnostics"] == true
        || info["capabilities"]
            .as_array()
            .is_some_and(|a| a.iter().any(|c| c == "link_diagnostics"))
}

async fn probe(node: &SyncNode, peer: EndpointId, alpn: &'static [u8]) -> SyncResult<Measurement> {
    if alpn == ALPN_RPC {
        let (resp, c) = node
            .rpc_with_connection(
                peer,
                &RpcRequest {
                    id: "diag".into(),
                    method: "device.info".into(),
                    params: json!({}),
                },
                PROBE_TIMEOUT,
            )
            .await?;
        let info = resp
            .result
            .filter(Value::is_object)
            .ok_or("handshake failed")?;
        if !resp.ok || resp.id != "diag" {
            return Err("handshake failed".into());
        }
        return Ok(measure_path(&c, advertises_probes(&info)));
    }
    if !matches!(alpn, ALPN_EVENTS | ALPN_PROXY | ALPN_BLOB) {
        return Err("unknown diagnostic channel".into());
    }
    let c = node
        .endpoint()
        .connect(node.resolve_peer_addr(peer).await, alpn)
        .await?;
    let (mut send, mut recv) = c.open_bi().await?;
    if !node.is_trusted(&peer) {
        return Err("not paired".into());
    }
    write_json_frame(&mut send, &json!({"type":"probe"})).await?;
    send.finish()?;
    let v: Value = read_json_frame(&mut recv).await?;
    if v["ok"] != true || v["type"] != "probe" || v["alpn"] != std::str::from_utf8(alpn)? {
        return Err("handshake failed".into());
    }
    Ok(measure_path(&c, false))
}

fn measure_path(c: &iroh::endpoint::Connection, diagnostics_advertised: bool) -> Measurement {
    let paths = c.paths();
    let path = paths.iter().find(|p| p.is_selected());
    let route = match path.as_ref().map(|p| p.remote_addr()) {
        Some(TransportAddr::Relay(_)) => "relay",
        Some(TransportAddr::Ip(s)) => {
            if super::proxy_tunnel::is_forbidden_ip(s.ip()) {
                "lan"
            } else {
                "wan"
            }
        }
        _ => "unknown",
    };
    Measurement {
        path: route,
        rtt_ms: path.map(|p| p.rtt().as_millis().max(1)),
        diagnostics_advertised,
    }
}

// network_change() schedules an address refresh. A first connection can still
// target the previous route. Retry only a failed, read-only probe, never a reset.
async fn measure<T, F: Future<Output = SyncResult<T>>>(
    reset: bool,
    trusted: impl Fn() -> bool,
    mut handshake: impl FnMut() -> F,
) -> (Option<T>, u8) {
    let max_attempts = if reset { 2 } else { 1 };
    let mut attempts = 0;
    while attempts < max_attempts && trusted() {
        if attempts > 0 {
            sleep(RESET_RETRY_DELAY).await;
            if !trusted() {
                break;
            }
        }
        attempts += 1;
        if let Ok(Ok(result)) = timeout(PROBE_TIMEOUT, handshake()).await {
            return (trusted().then_some(result), attempts);
        }
    }
    (None, attempts)
}

struct Channel {
    alpn: &'static [u8],
    measurement: Option<Measurement>,
    attempts: u8,
    elapsed: Duration,
}

impl Channel {
    fn report(&self, paired: bool, legacy: bool) -> Value {
        let result = self.measurement.as_ref().filter(|_| paired);
        let error = if !paired {
            "尚未配对"
        } else if result.is_some() {
            ""
        } else if legacy && self.alpn != ALPN_RPC {
            "对端未声明探针支持，请升级"
        } else {
            "握手未通过，请检查连接"
        };
        json!({
            "alpn":String::from_utf8_lossy(self.alpn),
            "ok":result.is_some(),
            "attempts":self.attempts,
            "path":result.map(|m| m.path).unwrap_or_default(),
            "rttMs":result.and_then(|m| m.rtt_ms),
            "durationMs":self.elapsed.as_millis(),
            "error":error,
        })
    }
}

async fn run_one(
    node: &SyncNode,
    peer: Option<EndpointId>,
    alpn: &'static [u8],
    reset: bool,
) -> Channel {
    let time = Instant::now();
    let (measurement, attempts) = if let Some(id) = peer {
        measure(reset, || node.is_trusted(&id), || probe(node, id, alpn)).await
    } else {
        (None, 0)
    };
    Channel {
        alpn,
        measurement,
        attempts,
        elapsed: time.elapsed(),
    }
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
        run_one(&node, id, ALPN_RPC, reset),
        run_one(&node, id, ALPN_EVENTS, reset),
        run_one(&node, id, ALPN_PROXY, reset),
        run_one(&node, id, ALPN_BLOB, reset)
    );
    let paired = id.is_some_and(|id| node.is_trusted(&id));
    let legacy = rpc
        .measurement
        .as_ref()
        .is_some_and(|m| !m.diagnostics_advertised);
    let channels = [rpc, stream, proxy, blob].map(|c| c.report(paired, legacy));
    let route = channels
        .iter()
        .find(|c| c["ok"] == true && c["path"] != "unknown")
        .unwrap_or(&channels[0]);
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
    let tun = ipconfig::get_adapters()
        .unwrap_or_default()
        .iter()
        .any(|a| {
            if a.oper_status() != ipconfig::OperStatus::IfOperStatusUp {
                return false;
            }
            let name = format!("{} {}", a.friendly_name(), a.description()).to_ascii_lowercase();
            ["clash", "mihomo", "meta"].iter().any(|t| name.contains(t))
            || a.ip_addresses().iter().any(|ip| {
                matches!(ip, std::net::IpAddr::V4(v) if matches!(v.octets(), [198, 18..=19, _, _]))
            })
        });
    let hint = node.node_id().to_string();
    Ok(json!({
        "nodeRunning": true,
        "nodeSummary": format!("{}…{}", &hint[..6], &hint[hint.len()-4..]),
        "localOnly": node.local_only,
        "relayStatus": if node.local_only { "disabled" } else if online { "connected" } else { "unavailable" },
        "relayRttMs": relay_ms,
        "paired": paired,
        "path": route["path"],
        "rttMs": route["rttMs"],
        "channels": channels,
        "systemProxy": proxy_on,
        "tunDetected": tun,
        "reset": reset,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::ready};

    #[tokio::test]
    async fn reset_retries_only_failed_measurements_once() {
        let mut n = 0;
        let recovered = measure(
            true,
            || true,
            || {
                n += 1;
                ready(if n == 1 {
                    Err("old path".into())
                } else {
                    Ok("fresh")
                })
            },
        )
        .await;
        assert_eq!(recovered, (Some("fresh"), 2));
        assert_eq!(measure(true, || true, || ready(Ok(1))).await, (Some(1), 1));
        for (reset, count) in [(false, 1), (true, 2)] {
            assert_eq!(
                measure(reset, || true, || ready(Err::<(), _>("offline".into()))).await,
                (None, count)
            );
        }
    }

    #[tokio::test]
    async fn reset_recovers_from_a_stalled_handshake() {
        let mut first = true;
        let result = measure(
            true,
            || true,
            || {
                let stall = std::mem::take(&mut first);
                async move {
                    if stall {
                        std::future::pending::<()>().await;
                    }
                    Ok(())
                }
            },
        )
        .await;
        assert_eq!(result, (Some(()), 2));
    }

    #[tokio::test]
    async fn revoked_trust_stops_retries_and_rejects_late_ack() {
        for reply in [Ok(()), Err("gone".into())] {
            let trusted = Cell::new(true);
            let mut reply = Some(reply);
            let result = measure(
                true,
                || trusted.get(),
                || {
                    trusted.set(false);
                    ready(reply.take().unwrap())
                },
            )
            .await;
            assert_eq!(result, (None, 1));
            assert_eq!(
                measure(true, || trusted.get(), || ready(Ok(()))).await,
                (None, 0)
            );
        }
    }

    #[test]
    fn old_device_does_not_need_to_replace_its_subscription_for_diagnostics() {
        assert!(advertises_probes(
            &json!({"capabilities":["link_diagnostics"]})
        ));
        assert!(advertises_probes(
            &json!({"capabilityMap":{"link_diagnostics":true}})
        ));
        assert!(!advertises_probes(
            &json!({"capabilities":["events_stream"]})
        ));
        let c = Channel {
            alpn: ALPN_EVENTS,
            measurement: None,
            attempts: 1,
            elapsed: Duration::ZERO,
        };
        assert_eq!(c.report(true, true)["error"], "对端未声明探针支持，请升级");
        assert_eq!(c.report(false, true)["error"], "尚未配对");
        assert_eq!(c.report(true, false)["error"], "握手未通过，请检查连接");
    }
}
