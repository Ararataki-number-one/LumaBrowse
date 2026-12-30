//! `/lumapocket/blob/1` pure-Rust resumable file transfer protocol over Iroh QUIC.
//!
//! Wire handshake per QUIC bidirectional stream:
//! 1. Client writes 1 length-prefixed `[u32 BE][UTF-8 JSON]` request frame:
//!    `{ "ticketId": "<uuid>", "offset": 0 }`
//! 2. Server validates peer trust (already enforced at `TrustGateHook` with close code `403`),
//!    validates ticket existence/expiry, verifies `remote_node_id == ticket.allowed_peer_node_id`
//!    in constant time, re-validates the canonical non-symlink regular file on disk, validates
//!    `offset <= sizeBytes`, and writes 1 length-prefixed `[u32 BE][UTF-8 JSON]` reply frame:
//!    - Success: `{ "ok": true, "fileName": "...", "sizeBytes": 12345, "sha256": "<64-hex>", "offset": 0, "mime": "..." }`
//!    - Failure: `{ "ok": false, "code": "...", "message": "..." }`
//! 3. Immediately after `{ "ok": true }`, server seeks to `offset`, streams raw file bytes in
//!    64 KiB chunks to EOF, and calls `send.finish()`.

mod files;
mod protocol;
mod pull;
mod service;
#[cfg(test)]
mod tests;
mod tickets;

pub use crate::sync::node::ALPN_BLOB;
pub(crate) use files::publish_part;
pub use files::{compute_file_sha256, guess_mime, sanitize_received_filename, unique_dest_path};
pub use protocol::{BLOB_CHUNK_BYTES, BlobPullRequest, BlobPullResponse};
pub(super) use pull::pull_blob_task;
pub use pull::{BlobPullProgress, BlobPullResult, pull_blob_from_peer};
pub use service::BlobService;
pub use tickets::{BLOB_TICKET_TTL_SECS, BlobTicket, BlobTicketStore};
