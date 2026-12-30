use super::pairing::constant_time_eq;
use super::peers::collect_observed_peer_addrs;
use super::types::{
    ALPN_BLOB, ALPN_EVENTS, ALPN_PAIR, ALPN_PROXY, ALPN_RPC, CLOSE_CODE_UNSUPPORTED_ALPN,
    MAX_PAIRING_ATTEMPTS, PairRequest, PairResponse, PendingPairRequest, RpcError, RpcRequest,
    RpcResponse, SyncShared, TrustedPeer, now_unix_ms, now_unix_secs,
};
#[cfg(test)]
use crate::core::RecoverLock;

use crate::sync::framing::{
    CLOSE_CODE_UNTRUSTED, MAX_RPC_FRAME_BYTES, read_request, write_json_frame,
};
use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointId};
use std::{sync::Arc, time::Duration};
use tokio::{sync::Semaphore, time::timeout};
const INPUT_WAIT: Duration = Duration::from_secs(20);
const PAIR_FRAME_BYTES: usize = 64 * 1024;

pub(super) async fn run_accept_loop(endpoint: Endpoint, shared: Arc<SyncShared>) {
    static CONNECTIONS: Semaphore = Semaphore::const_new(192);
    static PAIRS: Semaphore = Semaphore::const_new(8);
    let host_id = endpoint.id();
    while let Some(incoming) = endpoint.accept().await {
        let Ok(slot) = CONNECTIONS.try_acquire() else {
            continue;
        };
        let shared = shared.clone();
        let ep = endpoint.clone();
        tokio::spawn(async move {
            let _slot = slot;
            let Ok(Ok(conn)) = timeout(INPUT_WAIT, incoming).await else {
                return;
            };
            let remote_id = conn.remote_id();
            let alpn = conn.alpn().to_vec();

            if alpn.as_slice() == ALPN_PAIR {
                let Ok(_pair) = PAIRS.try_acquire() else {
                    conn.close(1u32.into(), b"busy");
                    return;
                };
                handle_pair_connection(ep, conn, host_id, shared).await;
                return;
            }

            // Subscribe before checking the durable trust table, so removal
            // cannot fall in the gap between authorization and connection use.
            let mut revoked = shared.revocations.subscribe();
            // Defense in depth: verify trust again even though TrustGateHook already enforced it.
            if !shared.is_trusted(&remote_id) {
                conn.close(CLOSE_CODE_UNTRUSTED.into(), b"untrusted peer");
                return;
            }

            let (observed_relay, observed_addrs) =
                collect_observed_peer_addrs(&ep, &conn, remote_id, None, &[]).await;
            shared.touch_peer_seen_with_addrs(&remote_id, observed_relay, observed_addrs);

            let retained = conn.clone();
            let serve = async move {
                match alpn.as_slice() {
                    ALPN_EVENTS => {
                        let _ = shared
                            .events
                            .serve(conn, || shared.is_trusted(&remote_id))
                            .await;
                    }
                    ALPN_RPC => {
                        #[cfg(test)]
                        shared.accepted_rpc.lock().or_recover().push(conn.clone());
                        handle_rpc_connection(conn, host_id, remote_id, shared).await
                    }
                    ALPN_PROXY => {
                        if let Some(handler) = &shared.proxy_handler {
                            (handler)(remote_id, conn).await;
                        } else {
                            handle_proxy_connection(conn, remote_id).await;
                        }
                    }
                    ALPN_BLOB => {
                        if let Some(handler) = &shared.blob_handler {
                            (handler)(remote_id, conn).await;
                        } else {
                            handle_blob_unconfigured(conn, remote_id).await;
                        }
                    }
                    _ => {
                        conn.close(CLOSE_CODE_UNSUPPORTED_ALPN.into(), b"unsupported alpn");
                    }
                }
            };
            let lost_trust = async {
                while let Ok(id) = revoked.recv().await {
                    if id == remote_id {
                        break;
                    }
                }
            };
            // Fail closed when the bounded revocation queue reports lag.
            tokio::select! {
                biased;
                _=lost_trust=>retained.close(CLOSE_CODE_UNTRUSTED.into(), b"device removed"),
                _=serve=>{}
            }
        });
    }
}

async fn handle_pair_connection(
    endpoint: Endpoint,
    conn: Connection,
    host_id: EndpointId,
    shared: Arc<SyncShared>,
) {
    let remote_id = conn.remote_id();
    let Ok(Ok((mut send, mut recv))) = timeout(INPUT_WAIT, conn.accept_bi()).await else {
        return;
    };

    let req: PairRequest = match read_request(&mut recv, PAIR_FRAME_BYTES, INPUT_WAIT).await {
        Ok(r) => r,
        Err(err) => {
            let _ = write_json_frame(
                &mut send,
                &PairResponse {
                    ok: false,
                    node_id: None,
                    device_name: None,
                    error: Some(RpcError {
                        code: "invalid_request".to_owned(),
                        message: err.to_string(),
                    }),
                },
            )
            .await;
            let _ = send.finish();
            return;
        }
    };

    // Validate active pairing session + TTL + constant-time code match.
    let validation: Result<(), (&'static str, &'static str)> = {
        let mut guard = match shared.active_pairing.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let now = now_unix_secs();
        match guard.as_mut() {
            None => Err(("no_active_pairing", "No active pairing session on host")),
            Some(state) if now > state.session.expires_at_sec => {
                *guard = None;
                Err(("pairing_expired", "Pairing session has expired"))
            }
            Some(state) => {
                if constant_time_eq(req.code.as_bytes(), state.session.code.as_bytes()) {
                    Ok(())
                } else {
                    state.failed_attempts = state.failed_attempts.saturating_add(1);
                    if state.failed_attempts >= MAX_PAIRING_ATTEMPTS {
                        *guard = None;
                    }
                    Err(("invalid_code", "Invalid pairing code"))
                }
            }
        }
    };

    if let Err((code, msg)) = validation {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: code.to_owned(),
                    message: msg.to_owned(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        let _ = timeout(Duration::from_secs(6), conn.closed()).await;
        return;
    }

    let pending = PendingPairRequest {
        remote_node_id: remote_id,
        name: req.name.clone(),
        platform: req.platform.clone(),
    };
    let approved = match &shared.pair_confirm {
        Some(hook) => timeout(Duration::from_secs(65), (hook)(pending))
            .await
            .unwrap_or(false),
        None => false, // Fail-closed if no confirmation hook is installed.
    };

    if !approved {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: "pairing_rejected".to_owned(),
                    message: "Host rejected pairing request".to_owned(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        let _ = timeout(Duration::from_secs(6), conn.closed()).await;
        return;
    }

    // Consume one-time pairing session atomically so it can never be replayed.
    let consumed_ok = {
        let mut guard = match shared.active_pairing.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let now = now_unix_secs();
        match guard.as_ref() {
            Some(state)
                if now <= state.session.expires_at_sec
                    && constant_time_eq(req.code.as_bytes(), state.session.code.as_bytes()) =>
            {
                *guard = None;
                true
            }
            _ => false,
        }
    };

    if !consumed_ok {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: "pairing_expired".to_owned(),
                    message: "Pairing session was already consumed or expired".to_owned(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        let _ = timeout(Duration::from_secs(6), conn.closed()).await;
        return;
    }

    let (relay_url, direct_addrs) = collect_observed_peer_addrs(
        &endpoint,
        &conn,
        remote_id,
        req.relay_url.as_deref(),
        &req.addrs,
    )
    .await;

    let now_ms = now_unix_ms();
    let peer = TrustedPeer {
        node_id: remote_id.to_string(),
        name: req.name,
        platform: req.platform,
        paired_at_ms: now_ms,
        last_seen_ms: now_ms,
        relay_url,
        direct_addrs,
    };
    if let Err(err) = shared.add_trusted_peer(remote_id, peer) {
        let _ = write_json_frame(
            &mut send,
            &PairResponse {
                ok: false,
                node_id: None,
                device_name: None,
                error: Some(RpcError {
                    code: "persist_error".to_owned(),
                    message: err.to_string(),
                }),
            },
        )
        .await;
        let _ = send.finish();
        let _ = timeout(Duration::from_secs(6), conn.closed()).await;
        return;
    }

    let _ = write_json_frame(
        &mut send,
        &PairResponse {
            ok: true,
            node_id: Some(host_id.to_string()),
            device_name: Some(shared.device_name.clone()),
            error: None,
        },
    )
    .await;
    let _ = send.finish();
    let _ = timeout(Duration::from_secs(6), conn.closed()).await;
}

async fn handle_rpc_connection(
    conn: Connection,
    host_id: EndpointId,
    remote_id: EndpointId,
    shared: Arc<SyncShared>,
) {
    static RPC_STREAMS: Semaphore = Semaphore::const_new(64);
    while let Ok(Ok((mut send, mut recv))) =
        timeout(Duration::from_secs(180), conn.accept_bi()).await
    {
        let Ok(permit) = RPC_STREAMS.try_acquire() else {
            continue;
        };
        let shared = shared.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let req: RpcRequest =
                match read_request(&mut recv, MAX_RPC_FRAME_BYTES, INPUT_WAIT).await {
                    Ok(r) => r,
                    Err(err) => {
                        let resp = RpcResponse::err("", "invalid_frame", err.to_string());
                        let _ = write_json_frame(&mut send, &resp).await;
                        let _ = send.finish();
                        return;
                    }
                };

            if !shared.is_trusted(&remote_id) {
                return;
            }
            let resp = if req.method == "device.info" {
                RpcResponse::ok(req.id, shared.device_info_payload(host_id))
            } else if let Some(handler) = &shared.rpc_handler {
                let req_id = req.id.clone();
                let req_method = req.method.clone();
                match (handler)(remote_id, req).await {
                    Some(custom_resp) => custom_resp,
                    None => RpcResponse::err(
                        req_id,
                        "method_not_found",
                        format!("Unsupported RPC method: {req_method}"),
                    ),
                }
            } else {
                RpcResponse::err(
                    req.id,
                    "method_not_found",
                    format!("Unsupported RPC method: {}", req.method),
                )
            };

            let _ = write_json_frame(&mut send, &resp).await;
            let _ = send.finish();
        });
    }
}

async fn handle_proxy_connection(conn: Connection, _remote_id: EndpointId) {
    // Fallback when no ProxyTunnelService is attached.
    if let Ok(Ok((mut send, mut recv))) = timeout(INPUT_WAIT, conn.accept_bi()).await {
        let _ = read_request::<_, serde_json::Value>(&mut recv, PAIR_FRAME_BYTES, INPUT_WAIT).await;
        let _ = write_json_frame(
            &mut send,
            &serde_json::json!({
                "ok": false,
                "code": "proxy_not_configured",
                "message": "Proxy tunnel handler is not configured"
            }),
        )
        .await;
        let _ = send.finish();
    }
    let _ = timeout(Duration::from_secs(6), conn.closed()).await;
}

async fn handle_blob_unconfigured(conn: Connection, _remote_id: EndpointId) {
    if let Ok(Ok((mut send, mut recv))) = timeout(INPUT_WAIT, conn.accept_bi()).await {
        let _ = read_request::<_, serde_json::Value>(&mut recv, PAIR_FRAME_BYTES, INPUT_WAIT).await;
        let _ = write_json_frame(
            &mut send,
            &serde_json::json!({
                "ok": false,
                "code": "blob_not_configured",
                "message": "Blob transfer handler is not configured"
            }),
        )
        .await;
        let _ = send.finish();
    }
    let _ = timeout(Duration::from_secs(6), conn.closed()).await;
}
