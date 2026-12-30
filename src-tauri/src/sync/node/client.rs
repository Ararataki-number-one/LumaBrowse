use super::types::{
    ALPN_PAIR, ALPN_RPC, PairRequest, PairResponse, RpcRequest, RpcResponse, SyncNode,
};
use crate::core::RecoverLock;
use crate::sync::framing::{
    SyncResult, frame_bytes, read_json_frame, write_frame, write_json_frame,
};
use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr, EndpointId};
use std::sync::Arc;
use std::time::Duration;

fn safe_to_retry(method: &str, started_write: bool) -> bool {
    !started_write
        || matches!(
            method,
            "device.info"
                | "env.list"
                | "env.pull"
                | "tabs.list"
                | "download.status"
                | "companion.apollo_info"
                | "ai.quota_status"
        )
}

impl SyncNode {
    pub(in crate::sync) fn reset_rpc(&self) {
        self.rpc.lock().or_recover().invalidate(None);
    }

    pub async fn rpc_call(
        &self,
        peer_id: EndpointId,
        req: &RpcRequest,
        timeout: Duration,
    ) -> SyncResult<RpcResponse> {
        self.rpc_with_connection(peer_id, req, timeout)
            .await
            .map(|(resp, _)| resp)
    }

    pub(in crate::sync) async fn rpc_with_connection(
        &self,
        peer: EndpointId,
        req: &RpcRequest,
        timeout: Duration,
    ) -> SyncResult<(RpcResponse, Arc<Connection>)> {
        let deadline = tokio::time::Instant::now()
            .checked_add(timeout)
            .ok_or("invalid RPC timeout")?;
        let gate = {
            let mut pool = self.rpc.lock().or_recover();
            if pool.closed || !self.is_trusted(&peer) {
                return Err("RPC unavailable or peer untrusted".into());
            }
            pool.slots.entry(peer).or_default().dial.clone()
        };
        let payload = frame_bytes(req)?;
        let mut retried = false;
        loop {
            let guard = tokio::time::timeout_at(deadline, gate.lock()).await?;
            let cached = self
                .rpc
                .lock()
                .or_recover()
                .current(peer, &gate)?
                .live
                .clone();
            let reused = cached.is_some();
            let conn = if let Some(c) = cached {
                c
            } else {
                let c = Arc::new(
                    tokio::time::timeout_at(deadline, async {
                        self.endpoint
                            .connect(self.resolve_peer_addr(peer).await, ALPN_RPC)
                            .await
                    })
                    .await??,
                );
                let mut pool = self.rpc.lock().or_recover();
                let Ok(slot) = pool.current(peer, &gate) else {
                    c.close(0u32.into(), b"rpc invalidated");
                    return Err("RPC transport reset".into());
                };
                slot.live = Some(c.clone());
                c
            };
            drop(guard);
            let mut started_write = false;
            let result = tokio::time::timeout_at(deadline, async {
                let (mut send, mut recv) = conn.open_bi().await?;
                started_write = true;
                write_frame(&mut send, &payload).await?;
                send.finish()?;
                read_json_frame::<_, RpcResponse>(&mut recv).await
            })
            .await;
            let err = match result {
                Ok(Ok(resp)) => return Ok((resp, conn)),
                Ok(Err(e)) => e,
                Err(e) => e.into(),
            };
            // A lagging failed stream must never evict a newer connection.
            let mut pool = self.rpc.lock().or_recover();
            let slot = pool.current(peer, &gate)?;
            if slot.live.as_ref().is_some_and(|c| Arc::ptr_eq(c, &conn)) {
                slot.live.take();
                // Other in-flight streams may still be healthy. Drop the last
                // reference naturally when they finish.
            }
            if retried
                || !reused
                || !safe_to_retry(&req.method, started_write)
                || tokio::time::Instant::now() >= deadline
            {
                return Err(err);
            }
            retried = true;
        }
    }
}

#[cfg(test)]
#[test]
fn writes_are_not_replayed_after_an_ambiguous_rpc_disconnect() {
    for method in [
        "download.submit",
        "file.offer",
        "pc.control",
        "inbox.send",
        "vault.sync",
        "other",
    ] {
        assert!(safe_to_retry(method, false));
        assert!(!safe_to_retry(method, true));
    }
    assert!(safe_to_retry("device.info", true));
}

/// Client helper: performs `/lumapocket/pair/1` handshake with a host node.
pub async fn client_pair(
    client_ep: &Endpoint,
    host_addr: EndpointAddr,
    req: &PairRequest,
) -> SyncResult<PairResponse> {
    let conn = client_ep.connect(host_addr, ALPN_PAIR).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_json_frame(&mut send, req).await?;
    send.finish()?;
    let resp: PairResponse = read_json_frame(&mut recv).await?;
    conn.close(0u32.into(), b"pair done");
    Ok(resp)
}

/// Client helper: calls a single JSON-RPC 2.0 method over `/lumapocket/rpc/1`.
pub async fn client_rpc_call(
    client_ep: &Endpoint,
    host_addr: EndpointAddr,
    req: &RpcRequest,
) -> SyncResult<RpcResponse> {
    let conn = client_ep.connect(host_addr, ALPN_RPC).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_json_frame(&mut send, req).await?;
    send.finish()?;
    let resp: RpcResponse = read_json_frame(&mut recv).await?;
    conn.close(0u32.into(), b"rpc done");
    Ok(resp)
}
