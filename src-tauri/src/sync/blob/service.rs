//! Serve authenticated QUIC connections, checking tickets before streaming.

use super::files::{validate_regular_file, verify_on_worker};
use super::protocol::{
    BLOB_CHUNK_BYTES, BLOB_IO_TIMEOUT, BlobPullRequest, BlobPullResponse, read_bounded_json,
};
use super::tickets::BlobTicketStore;
use crate::sync::node::write_json_frame;
use iroh::{
    EndpointId,
    endpoint::{Connection, RecvStream, SendStream},
};
use std::{io::SeekFrom, sync::Arc, time::Duration};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Server-side handler for authenticated `/lumapocket/blob/1` connections.
#[derive(Clone)]
pub struct BlobService {
    store: Arc<BlobTicketStore>,
}

impl BlobService {
    pub fn new(store: Arc<BlobTicketStore>) -> Self {
        Self { store }
    }

    /// Accepts concurrent QUIC bidi streams on an authenticated `/lumapocket/blob/1` connection.
    pub async fn handle_connection(self, remote_id: EndpointId, conn: Connection) {
        static CONNECTIONS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(24);
        static STREAMS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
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
            let transport = conn.clone();
            tokio::spawn(async move {
                let _permit = permit;
                tokio::select! {
                    biased;
                    _ = transport.closed() => (),
                    _ = svc.handle_stream(remote_id, send, recv) => (),
                }
            });
        }
    }

    async fn handle_stream(
        &self,
        remote_id: EndpointId,
        mut send: SendStream,
        mut recv: RecvStream,
    ) {
        let req: BlobPullRequest = match read_bounded_json::<serde_json::Value>(&mut recv).await {
            Ok(v) if v == serde_json::json!({"type":"probe"}) => {
                let _ = write_json_frame(
                    &mut send,
                    &serde_json::json!({"ok":true,"type":"probe","alpn":"/lumapocket/blob/1"}),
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
                    &BlobPullResponse::err("invalid_request", e.to_string()),
                )
                .await;
                let _ = send.finish();
                return;
            }
        };

        let remote_str = remote_id.to_string();
        let ticket = match self.store.validate_ticket(&req.ticket_id, &remote_str) {
            Ok(t) => t,
            Err((code, msg)) => {
                let _ = write_json_frame(&mut send, &BlobPullResponse::err(code, msg)).await;
                let _ = send.finish();
                return;
            }
        };

        // Re-validate canonical regular non-symlink file on disk before streaming!
        let (_, current_size, _) = match validate_regular_file(&ticket.file_path) {
            Ok(v) if v.0 == ticket.file_path => v,
            Ok(_) => {
                let _ = write_json_frame(
                    &mut send,
                    &BlobPullResponse::err("file_unavailable", "Blob file canonical path mismatch"),
                )
                .await;
                let _ = send.finish();
                return;
            }
            Err(_) => {
                let _ = write_json_frame(
                    &mut send,
                    &BlobPullResponse::err("file_unavailable", "Blob file unavailable"),
                )
                .await;
                let _ = send.finish();
                return;
            }
        };

        if current_size != ticket.size_bytes {
            let _ = write_json_frame(
                &mut send,
                &BlobPullResponse::err(
                    "file_changed",
                    "Blob file size changed after ticket was minted",
                ),
            )
            .await;
            let _ = send.finish();
            return;
        }

        if req.offset > current_size {
            let _ = write_json_frame(
                &mut send,
                &BlobPullResponse::invalid_offset(
                    current_size,
                    format!(
                        "Requested offset {} exceeds file size {}",
                        req.offset, current_size
                    ),
                ),
            )
            .await;
            let _ = send.finish();
            return;
        }

        let store = self.store.clone();
        let copy = ticket.clone();
        let mut file =
            match verify_on_worker(move |stopped| store.open_ticket_file(&copy, stopped)).await {
                Ok(f) => tokio::fs::File::from_std(f),
                _ => {
                    let _ = write_json_frame(
                        &mut send,
                        &BlobPullResponse::err("file_changed", "Blob file changed or unavailable"),
                    )
                    .await;
                    let _ = send.finish();
                    return;
                }
            };

        if req.offset > 0
            && let Err(e) = file.seek(SeekFrom::Start(req.offset)).await
        {
            let _ = write_json_frame(
                &mut send,
                &BlobPullResponse::err("seek_failed", e.to_string()),
            )
            .await;
            let _ = send.finish();
            return;
        }

        let reply = BlobPullResponse::ok(
            ticket.file_name.clone(),
            current_size,
            ticket.sha256.clone(),
            req.offset,
            ticket.mime.clone(),
        );
        if write_json_frame(&mut send, &reply).await.is_err() {
            let _ = send.finish();
            return;
        }

        // Stream raw file bytes in 64 KiB chunks to EOF
        let mut buf = vec![0u8; BLOB_CHUNK_BYTES];
        loop {
            match file.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if !matches!(
                        tokio::time::timeout(BLOB_IO_TIMEOUT, send.write_all(&buf[..n])).await,
                        Ok(Ok(()))
                    ) {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
        let _ = send.finish();
    }
}
