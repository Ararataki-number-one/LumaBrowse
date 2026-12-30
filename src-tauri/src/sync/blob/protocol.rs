//! Request and response envelopes, framing limits and bounded stream reads.

use crate::sync::node::SyncResult;
use iroh::endpoint::RecvStream;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Streaming chunk size for SHA-256 hashing and QUIC blob I/O (64 KiB).
pub const BLOB_CHUNK_BYTES: usize = 64 * 1024;

const MAX_BLOB_HEADER_BYTES: usize = 64 * 1024;
pub(super) const BLOB_IO_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const BLOB_VERIFY_TIMEOUT: Duration = Duration::from_secs(120);

/// Client request header frame on `/lumapocket/blob/1`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobPullRequest {
    pub ticket_id: String,
    #[serde(default)]
    pub offset: u64,
}

/// Server reply header frame on `/lumapocket/blob/1`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobPullResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl BlobPullResponse {
    pub fn ok(
        file_name: String,
        size_bytes: u64,
        sha256: String,
        offset: u64,
        mime: String,
    ) -> Self {
        Self {
            ok: true,
            file_name: Some(file_name),
            size_bytes: Some(size_bytes),
            sha256: Some(sha256),
            offset: Some(offset),
            mime: Some(mime),
            code: None,
            message: None,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            file_name: None,
            size_bytes: None,
            sha256: None,
            offset: None,
            mime: None,
            code: Some(code.into()),
            message: Some(message.into()),
        }
    }

    pub fn invalid_offset(size_bytes: u64, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            file_name: None,
            size_bytes: Some(size_bytes),
            sha256: None,
            offset: None,
            mime: None,
            code: Some("invalid_offset".to_owned()),
            message: Some(message.into()),
        }
    }
}

pub(super) async fn read_bounded_json<T: for<'de> Deserialize<'de>>(
    recv: &mut RecvStream,
) -> SyncResult<T> {
    read_header(recv, BLOB_IO_TIMEOUT).await
}

pub(super) async fn read_response(recv: &mut RecvStream) -> SyncResult<BlobPullResponse> {
    // A serving peer can verify the locked file before sending its first
    // byte. Request headers and response bodies retain the short I/O limit.
    read_header(recv, BLOB_IO_TIMEOUT + BLOB_VERIFY_TIMEOUT).await
}

async fn read_header<T: for<'de> Deserialize<'de>>(
    recv: &mut RecvStream,
    first_byte_deadline: Duration,
) -> SyncResult<T> {
    let mut len_buf = [0u8; 4];
    tokio::time::timeout(first_byte_deadline, recv.read_exact(&mut len_buf))
        .await
        .map_err(|_| "blob header read timed out")??;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_BLOB_HEADER_BYTES {
        return Err(format!("invalid blob header frame length: {len}").into());
    }
    let mut buf = vec![0u8; len];
    tokio::time::timeout(BLOB_IO_TIMEOUT, recv.read_exact(&mut buf))
        .await
        .map_err(|_| "blob header body read timed out")??;
    let text = std::str::from_utf8(&buf)?;
    Ok(serde_json::from_str(text)?)
}
