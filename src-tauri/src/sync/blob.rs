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

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::extensions::hub::{reject_link, safe_component};
use crate::sync::node::{SyncResult, constant_time_eq, write_json_frame};

pub use crate::sync::node::ALPN_BLOB;

/// Default blob download ticket lifetime (30 minutes).
pub const BLOB_TICKET_TTL_SECS: u64 = 30 * 60;
/// Streaming chunk size for SHA-256 hashing and QUIC blob I/O (64 KiB).
pub const BLOB_CHUNK_BYTES: usize = 64 * 1024;

const MAX_BLOB_HEADER_BYTES: usize = 64 * 1024;
const TICKET_REUSE_MIN_REMAINING_SECS: u64 = 5 * 60;
const MAX_HASH_CACHE_ENTRIES: usize = 512;
const BLOB_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const BLOB_IO_TIMEOUT: Duration = Duration::from_secs(30);

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Authorized one-peer file download ticket stored in [`BlobTicketStore`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobTicket {
    pub ticket_id: String,
    pub allowed_peer_node_id: String,
    pub file_path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub mime: String,
    pub created_at_sec: u64,
    pub expires_at_sec: u64,
}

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

/// Real-time streaming progress sample emitted by [`pull_blob_from_peer`].
#[derive(Debug, Clone, Copy)]
pub struct BlobPullProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub percent: f32,
}

/// Final verified result returned by [`pull_blob_from_peer`].
#[derive(Debug, Clone)]
pub struct BlobPullResult {
    pub saved_path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub mime: String,
    pub resumed_from_offset: u64,
}

/// Strictly sanitizes a peer-supplied filename:
/// - Strips directory components (`/` and `\`) and skips `.` / `..`
/// - Removes control chars and illegal Windows filename characters
/// - Blocks Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM0..9`, `LPT0..9`, etc.)
/// - Falls back to `"shared-file.bin"` whenever the result is empty or unsafe.
pub fn sanitize_received_filename(raw: &str) -> String {
    let base = raw
        .trim()
        .rsplit(['/', '\\'])
        .find(|seg| {
            let s = seg.trim();
            !s.is_empty() && s != "." && s != ".."
        })
        .unwrap_or("");
    if base.is_empty() {
        return "shared-file.bin".to_owned();
    }
    let replaced: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut cleaned = replaced.trim_matches(['.', ' ']).to_owned();
    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "_");
    }
    let truncated: String = cleaned.chars().take(140).collect();
    let candidate = truncated.trim_matches(['.', ' ']).to_owned();
    if candidate.is_empty() || !safe_component(&candidate) {
        return "shared-file.bin".to_owned();
    }
    candidate
}

/// Returns a non-colliding destination path inside `dest_dir` (`name (1).ext`, `name (2).ext`, ...).
pub fn unique_dest_path(dest_dir: &Path, clean_name: &str) -> PathBuf {
    let candidate = dest_dir.join(clean_name);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(clean_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("shared-file");
    let ext = Path::new(clean_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for idx in 1..=999 {
        let numbered = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let p = dest_dir.join(numbered);
        if !p.exists() {
            return p;
        }
    }
    let fallback = if ext.is_empty() {
        format!("{stem}-{}", now_unix_secs())
    } else {
        format!("{stem}-{}.{ext}", now_unix_secs())
    };
    dest_dir.join(fallback)
}

/// Best-effort MIME type inference from file extension.
pub fn guess_mime(file_name: &str) -> String {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "tar" => "application/x-tar",
        "7z" => "application/x-7z-compressed",
        "json" => "application/json",
        "txt" | "log" | "md" => "text/plain; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
    .to_owned()
}

/// Validates that `path` is an existing regular non-symlink file and returns
/// `(canonical_path, size_bytes, mtime_secs)`.
fn validate_regular_file(path: &Path) -> SyncResult<(PathBuf, u64, u64)> {
    let sym_meta = fs::symlink_metadata(path)?;
    if sym_meta.file_type().is_symlink() {
        return Err("symlinks are not permitted for blob transfers".into());
    }
    reject_link(path)?;
    if !sym_meta.is_file() {
        return Err("blob target must be a regular file".into());
    }
    let canon = fs::canonicalize(path)?;
    let canon_meta = fs::symlink_metadata(&canon)?;
    if canon_meta.file_type().is_symlink() || !canon_meta.is_file() {
        return Err("canonical blob target must be a regular non-symlink file".into());
    }
    reject_link(&canon)?;
    let mtime_secs = canon_meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok((canon, canon_meta.len(), mtime_secs))
}

/// Computes `(size_bytes, lowercase_64_hex_sha256)` streaming in 64 KiB chunks.
pub fn compute_file_sha256(path: &Path) -> SyncResult<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; BLOB_CHUNK_BYTES];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok((total, hex))
}

/// Thread-safe peer-bound blob ticket registry with automatic expiry pruning and SHA-256 caching.
#[derive(Default)]
pub struct BlobTicketStore {
    tickets: Mutex<HashMap<String, BlobTicket>>,
    hash_cache: Mutex<HashMap<(PathBuf, u64, u64), String>>,
}

impl BlobTicketStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes all expired tickets from the store.
    pub fn prune_expired(&self) -> usize {
        let now = now_unix_secs();
        let Ok(mut map) = self.tickets.lock() else {
            return 0;
        };
        let before = map.len();
        map.retain(|_, t| t.expires_at_sec >= now);
        before.saturating_sub(map.len())
    }

    /// Computes or returns a cached lowercase 64-hex SHA-256 for a regular non-symlink file.
    pub fn cached_file_sha256(&self, file_path: &Path) -> SyncResult<(PathBuf, u64, String)> {
        let (canon, size_bytes, mtime_secs) = validate_regular_file(file_path)?;
        let key = (canon.clone(), size_bytes, mtime_secs);
        if let Ok(cache) = self.hash_cache.lock()
            && let Some(hit) = cache.get(&key)
        {
            return Ok((canon, size_bytes, hit.clone()));
        }
        let (actual_size, sha256) = compute_file_sha256(&canon)?;
        if let Ok(mut cache) = self.hash_cache.lock() {
            if cache.len() >= MAX_HASH_CACHE_ENTRIES {
                cache.clear();
            }
            cache.insert((canon.clone(), actual_size, mtime_secs), sha256.clone());
        }
        Ok((canon, actual_size, sha256))
    }

    /// Mints (or reuses a fresh unexpired) 30-minute ticket strictly bound to `allowed_peer_node_id`.
    pub fn mint_ticket(
        &self,
        allowed_peer_node_id: &str,
        file_path: &Path,
    ) -> SyncResult<BlobTicket> {
        self.mint_ticket_with_ttl(allowed_peer_node_id, file_path, BLOB_TICKET_TTL_SECS)
    }

    /// Mints a ticket with an explicit TTL in seconds (strictly bound to `allowed_peer_node_id`).
    pub fn mint_ticket_with_ttl(
        &self,
        allowed_peer_node_id: &str,
        file_path: &Path,
        ttl_secs: u64,
    ) -> SyncResult<BlobTicket> {
        let peer_id = allowed_peer_node_id.trim();
        if peer_id.is_empty() {
            return Err("allowed_peer_node_id must not be empty".into());
        }
        let (canon, size_bytes, sha256) = self.cached_file_sha256(file_path)?;
        let raw_name = canon
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("shared-file.bin");
        let file_name = sanitize_received_filename(raw_name);
        let mime = guess_mime(&file_name);
        let now = now_unix_secs();

        let mut map = self
            .tickets
            .lock()
            .map_err(|_| "blob tickets lock poisoned")?;
        map.retain(|_, t| t.expires_at_sec >= now);

        // Reuse an unexpired ticket for the same (peer, canonical_path, size, sha256) when using default TTL
        if ttl_secs >= TICKET_REUSE_MIN_REMAINING_SECS {
            let min_exp = now.saturating_add(TICKET_REUSE_MIN_REMAINING_SECS);
            if let Some(existing) = map.values().find(|t| {
                t.allowed_peer_node_id == peer_id
                    && t.file_path == canon
                    && t.size_bytes == size_bytes
                    && t.sha256 == sha256
                    && t.expires_at_sec >= min_exp
            }) {
                return Ok(existing.clone());
            }
        }

        let ticket = BlobTicket {
            ticket_id: uuid::Uuid::new_v4().to_string(),
            allowed_peer_node_id: peer_id.to_owned(),
            file_path: canon,
            file_name,
            size_bytes,
            sha256,
            mime,
            created_at_sec: now,
            expires_at_sec: now.saturating_add(ttl_secs),
        };
        map.insert(ticket.ticket_id.clone(), ticket.clone());
        Ok(ticket)
    }

    /// Inserts an explicit ticket directly (primarily useful for deterministic expiry tests).
    #[cfg(test)]
    pub fn insert_raw_ticket_for_test(&self, ticket: BlobTicket) {
        if let Ok(mut map) = self.tickets.lock() {
            map.insert(ticket.ticket_id.clone(), ticket);
        }
    }

    /// Validates a ticket lookup for `remote_node_id`, pruning expired entries.
    pub fn validate_ticket(
        &self,
        ticket_id: &str,
        remote_node_id: &str,
    ) -> Result<BlobTicket, (&'static str, String)> {
        let clean_id = ticket_id.trim();
        if clean_id.is_empty() {
            return Err(("ticket_not_found", "Missing ticketId".to_owned()));
        }
        let now = now_unix_secs();
        let mut map = self
            .tickets
            .lock()
            .map_err(|_| ("internal_error", "blob tickets lock poisoned".to_owned()))?;

        let ticket = match map.get(clean_id).cloned() {
            Some(t) => t,
            None => {
                map.retain(|_, t| t.expires_at_sec >= now);
                return Err(("ticket_not_found", "Unknown blob ticketId".to_owned()));
            }
        };

        if now > ticket.expires_at_sec {
            map.remove(clean_id);
            map.retain(|_, t| t.expires_at_sec >= now);
            return Err(("ticket_expired", "Blob ticket has expired".to_owned()));
        }

        if !constant_time_eq(
            remote_node_id.as_bytes(),
            ticket.allowed_peer_node_id.as_bytes(),
        ) {
            return Err((
                "peer_mismatch",
                "Blob ticket is not authorized for this peer".to_owned(),
            ));
        }

        Ok(ticket)
    }
}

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
            tokio::spawn(async move {
                let _permit = permit;
                svc.handle_stream(remote_id, send, recv).await;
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
        let (canon, current_size, _) = match validate_regular_file(&ticket.file_path) {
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
            Err(e) => {
                let _ = write_json_frame(
                    &mut send,
                    &BlobPullResponse::err("file_unavailable", e.to_string()),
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

        let mut file = match tokio::fs::File::open(&canon).await {
            Ok(f) => f,
            Err(e) => {
                let _ = write_json_frame(
                    &mut send,
                    &BlobPullResponse::err("file_unavailable", e.to_string()),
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

async fn read_bounded_json<T: for<'de> Deserialize<'de>>(recv: &mut RecvStream) -> SyncResult<T> {
    let mut len_buf = [0u8; 4];
    tokio::time::timeout(BLOB_IO_TIMEOUT, recv.read_exact(&mut len_buf))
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

struct TransferKey(String);
impl TransferKey {
    fn new(peer: EndpointId, name: &str, digest: Option<&str>, task: &str) -> Self {
        let mut h = Sha256::new();
        for part in [
            peer.to_string().as_bytes(),
            name.as_bytes(),
            digest.unwrap_or_default().as_bytes(),
            task.as_bytes(),
        ] {
            h.update(part.len().to_le_bytes());
            h.update(part);
        }
        Self(format!("{:x}", h.finalize()))
    }
    fn part(&self, dir: &Path) -> PathBuf {
        dir.join(format!(".{}.luma.part", self.0))
    }
}
fn publish_part(part: &Path, dir: &Path, name: &str) -> SyncResult<PathBuf> {
    // std::fs accepts extended Windows paths, but a raw MoveFileW is otherwise
    // limited to MAX_PATH. Canonicalize the existing parent, not the future
    // destination. Keep the caller's path format for UI and persisted records.
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(src: *const u16, dst: *const u16) -> i32;
    }
    if part.parent() != Some(dir) || !safe_component(name) {
        return Err("无效的接收文件路径".into());
    }
    reject_link(dir)?;
    reject_link(part)?;
    let parent = fs::canonicalize(dir)?;
    let wide = |leaf: &std::ffi::OsStr| {
        parent
            .join(leaf)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let src = wide(part.file_name().ok_or("缺少临时文件名")?);
    for _ in 0..1024 {
        let dest = unique_dest_path(dir, name);
        let dst = wide(dest.file_name().ok_or("缺少接收文件名")?);
        // MoveFileW never replaces an existing file, including a name won
        // by a different task between the existence check and this call.
        // SAFETY: both buffers are NUL-terminated and live for the call.
        if unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) } != 0 {
            return Ok(dest);
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.into());
        }
    }
    Err("无法分配唯一文件名".into())
}

/// Resumable client helper that pulls a ticketed file from a trusted peer over `/lumapocket/blob/1`.
///
/// - Resumes automatically from `a private, task-bound part file` if it already exists.
/// - Resets offset to `0` automatically if existing `.luma.part` exceeds server `sizeBytes`.
/// - Verifies full-file SHA-256 against `expected_sha256` (if provided) and the server header;
///   deletes `.luma.part` on hash mismatch or cancellation.
/// - Atomically renames `.luma.part` to a deduplicated destination file on success.
#[allow(clippy::too_many_arguments)]
pub async fn pull_blob_from_peer<F>(
    endpoint: &Endpoint,
    peer_addr: EndpointAddr,
    ticket_id: &str,
    dest_dir: &Path,
    file_name_hint: &str,
    expected_sha256: Option<&str>,
    cancel: Option<Arc<AtomicBool>>,
    on_progress: F,
) -> SyncResult<BlobPullResult>
where
    F: FnMut(BlobPullProgress),
{
    pull_blob_task(
        endpoint,
        peer_addr,
        ticket_id,
        dest_dir,
        file_name_hint,
        expected_sha256,
        cancel,
        ticket_id,
        on_progress,
    )
    .await
}
#[allow(clippy::too_many_arguments)]
pub(super) async fn pull_blob_task<F>(
    endpoint: &Endpoint,
    peer_addr: EndpointAddr,
    ticket_id: &str,
    dest_dir: &Path,
    file_name_hint: &str,
    expected_sha256: Option<&str>,
    cancel: Option<Arc<AtomicBool>>,
    task_id: &str,
    mut on_progress: F,
) -> SyncResult<BlobPullResult>
where
    F: FnMut(BlobPullProgress),
{
    fs::create_dir_all(dest_dir)?;
    reject_link(dest_dir)?;

    let clean_name = sanitize_received_filename(file_name_hint);
    let part_path =
        TransferKey::new(peer_addr.id, &clean_name, expected_sha256, task_id).part(dest_dir);
    if part_path.exists() {
        reject_link(&part_path)?;
    }
    let mut offset = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);

    let conn = tokio::time::timeout(BLOB_CONNECT_TIMEOUT, endpoint.connect(peer_addr, ALPN_BLOB))
        .await
        .map_err(|_| "connecting to peer /lumapocket/blob/1 timed out")??;

    let expected_norm = expected_sha256
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    for attempt in 0..2 {
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::Acquire)) {
            let _ = fs::remove_file(&part_path);
            conn.close(0u32.into(), b"cancelled");
            return Err("CANCELLED".into());
        }

        let (mut send, mut recv) = tokio::time::timeout(BLOB_IO_TIMEOUT, conn.open_bi()).await??;
        write_json_frame(
            &mut send,
            &BlobPullRequest {
                ticket_id: ticket_id.to_owned(),
                offset,
            },
        )
        .await?;
        send.finish()?;

        let resp: BlobPullResponse = read_bounded_json(&mut recv).await?;
        if !resp.ok {
            let code = resp.code.as_deref().unwrap_or("blob_error");
            if attempt == 0
                && offset > 0
                && (code == "invalid_offset" || resp.size_bytes.is_some_and(|sz| offset > sz))
            {
                let _ = fs::remove_file(&part_path);
                offset = 0;
                continue;
            }
            let msg = resp
                .message
                .unwrap_or_else(|| "peer rejected blob request".to_owned());
            conn.close(0u32.into(), b"blob rejected");
            return Err(format!("blob pull rejected ({code}): {msg}").into());
        }

        let server_size = resp.size_bytes.ok_or("blob reply missing sizeBytes")?;
        if offset > server_size {
            if attempt == 0 {
                let _ = fs::remove_file(&part_path);
                offset = 0;
                continue;
            }
            conn.close(0u32.into(), b"invalid size");
            return Err("blob offset exceeds server sizeBytes".into());
        }

        let server_offset = resp.offset.unwrap_or(0);
        if server_offset != offset {
            conn.close(0u32.into(), b"offset mismatch");
            return Err(format!(
                "blob server offset mismatch: requested {offset}, got {server_offset}"
            )
            .into());
        }

        let server_sha256 = resp
            .sha256
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if let Some(ref exp) = expected_norm
            && !server_sha256.is_empty()
            && &server_sha256 != exp
        {
            let _ = fs::remove_file(&part_path);
            conn.close(0u32.into(), b"hash mismatch");
            return Err(format!(
                "blob SHA-256 header mismatch: expected {exp}, server reported {server_sha256}"
            )
            .into());
        }

        let final_name = if !file_name_hint.trim().is_empty() {
            clean_name.clone()
        } else {
            sanitize_received_filename(resp.file_name.as_deref().unwrap_or("shared-file.bin"))
        };
        let mime = resp
            .mime
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| guess_mime(&final_name));

        let mut file = if offset > 0 {
            let mut f = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(&part_path)?;
            f.set_len(offset)?;
            f.seek(SeekFrom::Start(offset))?;
            f
        } else {
            OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part_path)?
        };

        let mut downloaded = offset;
        let mut session_bytes = 0u64;
        let started = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut buf = vec![0u8; BLOB_CHUNK_BYTES];

        loop {
            if cancel.as_ref().is_some_and(|c| c.load(Ordering::Acquire)) {
                drop(file);
                let _ = fs::remove_file(&part_path);
                conn.close(0u32.into(), b"cancelled");
                return Err("CANCELLED".into());
            }

            let read_res = tokio::time::timeout(BLOB_IO_TIMEOUT, recv.read(&mut buf))
                .await
                .map_err(|_| "blob stream read timed out")?;
            let chunk_opt = match read_res {
                Ok(v) => v,
                Err(e) => {
                    drop(file);
                    conn.close(0u32.into(), b"read error");
                    return Err(format!("blob stream interrupted: {e}").into());
                }
            };
            let Some(n) = chunk_opt else {
                break;
            };
            if n == 0 {
                continue;
            }
            downloaded = downloaded.saturating_add(n as u64);
            if downloaded > server_size {
                drop(file);
                let _ = fs::remove_file(&part_path);
                conn.close(0u32.into(), b"oversized stream");
                return Err("blob stream exceeded declared sizeBytes".into());
            }
            file.write_all(&buf[..n])?;
            session_bytes = session_bytes.saturating_add(n as u64);

            if last_emit.elapsed() >= Duration::from_millis(120) {
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let bps = (session_bytes as f64 / elapsed) as u64;
                let pct = if server_size > 0 {
                    ((downloaded as f64 / server_size as f64) * 100.0).min(99.9) as f32
                } else {
                    100.0
                };
                on_progress(BlobPullProgress {
                    downloaded_bytes: downloaded,
                    total_bytes: server_size,
                    speed_bytes_per_sec: bps,
                    percent: pct,
                });
                last_emit = Instant::now();
            }
        }

        file.sync_all()?;
        drop(file);
        conn.close(0u32.into(), b"blob done");

        if downloaded < server_size {
            // Keep .luma.part so a retry can seamlessly resume from `downloaded`.
            return Err(format!(
                "blob stream truncated at {downloaded}/{server_size} bytes (resumable)"
            )
            .into());
        }

        // Full-file SHA-256 verification (covers both freshly streamed and resumed prefix bytes!)
        let (actual_size, actual_sha256) = compute_file_sha256(&part_path)?;
        if actual_size != server_size {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "blob size mismatch after download: expected {server_size}, got {actual_size}"
            )
            .into());
        }
        if !server_sha256.is_empty() && actual_sha256 != server_sha256 {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "blob SHA-256 mismatch against server header: expected {server_sha256}, got {actual_sha256}"
            )
            .into());
        }
        if let Some(ref exp) = expected_norm
            && &actual_sha256 != exp
        {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "blob SHA-256 verification failed: expected {exp}, got {actual_sha256}"
            )
            .into());
        }

        on_progress(BlobPullProgress {
            downloaded_bytes: actual_size,
            total_bytes: actual_size,
            speed_bytes_per_sec: 0,
            percent: 100.0,
        });

        let saved_path = publish_part(&part_path, dest_dir, &final_name)?;
        let saved_file_name = saved_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&final_name)
            .to_owned();

        return Ok(BlobPullResult {
            saved_path,
            file_name: saved_file_name,
            size_bytes: actual_size,
            sha256: actual_sha256,
            mime,
            resumed_from_offset: offset,
        });
    }

    conn.close(0u32.into(), b"blob failed");
    Err("blob pull failed after offset reset retry".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::node::{
        CLOSE_CODE_UNTRUSTED, PairRequest, SyncNode, SyncNodeConfig, client_pair,
    };
    use iroh::endpoint::ConnectionError;

    #[test]
    fn long_transfer_paths_preserve_existing_files() -> SyncResult<()> {
        use std::os::windows::ffi::OsStrExt;
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let dir = root.join("a".repeat(110)).join("b".repeat(110));
        fs::create_dir_all(&dir)?;
        let part = dir.join(format!(".{}.luma.part", "1".repeat(64)));
        let existing = dir.join("report.bin");
        assert!(part.as_os_str().encode_wide().count() > 260);
        fs::write(&existing, b"keep")?;
        fs::write(&part, b"new")?;
        let published = publish_part(&part, &dir, "report.bin")?;
        assert_eq!(published, dir.join("report (1).bin"));
        assert_eq!(fs::read(published)?, b"new");
        assert_eq!(fs::read(existing)?, b"keep");
        assert!(!part.exists());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn sanitize_filename_blocks_traversal_and_windows_reserved_names() {
        assert_eq!(sanitize_received_filename("../../evil.exe"), "evil.exe");
        assert_eq!(
            sanitize_received_filename(r"..\..\Windows\System32\calc.exe"),
            "calc.exe"
        );
        assert_eq!(sanitize_received_filename(".."), "shared-file.bin");
        assert_eq!(sanitize_received_filename("../.."), "shared-file.bin");
        assert_eq!(sanitize_received_filename("."), "shared-file.bin");
        assert_eq!(sanitize_received_filename("   "), "shared-file.bin");
        for reserved in [
            "CON", "con.txt", "NUL", "nul.bin", "PRN", "prn.pdf", "AUX", "COM1", "com1.exe",
            "LPT9.log", "CONIN$",
        ] {
            assert_eq!(
                sanitize_received_filename(reserved),
                "shared-file.bin",
                "reserved Windows device name `{reserved}` must fall back cleanly"
            );
        }
        assert_eq!(
            sanitize_received_filename("季度报告:2026*final?.pdf"),
            "季度报告_2026_final_.pdf"
        );
    }

    #[tokio::test]
    async fn two_node_blob_alpn_trust_gate_ticket_validation_full_and_resumed_transfer()
    -> SyncResult<()> {
        let base_dir = std::env::temp_dir().join(format!(
            "lumabrowse-blob-alpn-test-{}",
            uuid::Uuid::new_v4()
        ));
        let sync_a = base_dir.join("sync-a");
        let sync_b = base_dir.join("sync-b");
        let sync_c = base_dir.join("sync-c");
        let src_dir = base_dir.join("src");
        let dst_dir = base_dir.join("dst");
        fs::create_dir_all(&src_dir)?;
        fs::create_dir_all(&dst_dir)?;

        // Create a 300 KiB deterministic payload (> 4 chunks)
        let payload: Vec<u8> = (0..(300 * 1024usize))
            .map(|i| ((i.wrapping_mul(31) ^ (i >> 3)) & 0xff) as u8)
            .collect();
        let src_file = src_dir.join("demo-video.mp4");
        fs::write(&src_file, &payload)?;
        let (_, expected_sha) = compute_file_sha256(&src_file)?;

        let store = Arc::new(BlobTicketStore::new());
        let blob_svc = BlobService::new(store.clone());

        let mut cfg_a = SyncNodeConfig::loopback(sync_a.clone(), "Host-Blob");
        cfg_a.pair_confirm = Some(Arc::new(|_| Box::pin(async { true })));
        cfg_a.blob_handler = Some(Arc::new(move |remote_id, conn| {
            let svc = blob_svc.clone();
            Box::pin(async move { svc.handle_connection(remote_id, conn).await })
        }));
        let node_a = SyncNode::start(cfg_a).await?;
        let node_b = SyncNode::start(SyncNodeConfig::loopback(sync_b.clone(), "Peer-B")).await?;
        let node_c = SyncNode::start(SyncNodeConfig::loopback(sync_c.clone(), "Peer-C")).await?;
        let host_addr = node_a.local_endpoint_addr();

        // 1. Untrusted peer B on /lumapocket/blob/1 MUST be rejected with QUIC close 403!
        let untrusted_res = tokio::time::timeout(
            Duration::from_secs(10),
            node_b.endpoint().connect(host_addr.clone(), ALPN_BLOB),
        )
        .await
        .expect("connect should not hang");
        match untrusted_res {
            Err(_) => {}
            Ok(conn) => {
                if let Ok((mut send, mut recv)) = conn.open_bi().await {
                    let _ = write_json_frame(
                        &mut send,
                        &BlobPullRequest {
                            ticket_id: "fake".into(),
                            offset: 0,
                        },
                    )
                    .await;
                    let _ = send.finish();
                    assert!(
                        read_bounded_json::<BlobPullResponse>(&mut recv)
                            .await
                            .is_err()
                    );
                }
                let reason = tokio::time::timeout(Duration::from_secs(5), conn.closed())
                    .await
                    .expect("rejected blob connection must close promptly");
                match reason {
                    ConnectionError::ApplicationClosed(close) => {
                        assert_eq!(
                            close.error_code.into_inner(),
                            u64::from(CLOSE_CODE_UNTRUSTED)
                        );
                    }
                    other => panic!("expected ApplicationClosed(403), got {other:?}"),
                }
            }
        }

        // Pair B -> A and C -> A
        for (peer, name) in [(&node_b, "Phone-B"), (&node_c, "Phone-C")] {
            let sess = node_a.start_pairing_session()?;
            let pr = client_pair(
                peer.endpoint(),
                host_addr.clone(),
                &PairRequest {
                    code: sess.code,
                    name: name.into(),
                    platform: "android".into(),
                    relay_url: None,
                    addrs: Vec::new(),
                },
            )
            .await?;
            assert!(pr.ok);
        }

        // 2. Wrong ticketId rejected
        let wrong_res = pull_blob_from_peer(
            node_b.endpoint(),
            host_addr.clone(),
            "non-existent-ticket-id",
            &dst_dir,
            "bad.mp4",
            None,
            None,
            |_| {},
        )
        .await;
        assert!(wrong_res.is_err());
        assert!(
            wrong_res
                .unwrap_err()
                .to_string()
                .contains("ticket_not_found")
        );

        // 3. Expired ticketId rejected
        let expired_ticket_id = uuid::Uuid::new_v4().to_string();
        store.insert_raw_ticket_for_test(BlobTicket {
            ticket_id: expired_ticket_id.clone(),
            allowed_peer_node_id: node_b.node_id().to_string(),
            file_path: fs::canonicalize(&src_file)?,
            file_name: "demo-video.mp4".into(),
            size_bytes: payload.len() as u64,
            sha256: expected_sha.clone(),
            mime: "video/mp4".into(),
            created_at_sec: 1,
            expires_at_sec: 2, // definitely expired
        });
        let exp_res = pull_blob_from_peer(
            node_b.endpoint(),
            host_addr.clone(),
            &expired_ticket_id,
            &dst_dir,
            "expired.mp4",
            None,
            None,
            |_| {},
        )
        .await;
        assert!(exp_res.is_err());
        assert!(exp_res.unwrap_err().to_string().contains("ticket_expired"));

        // 4. Ticket bound to Peer B MUST be rejected when requested by Peer C!
        let ticket_for_b = store.mint_ticket(&node_b.node_id().to_string(), &src_file)?;
        let wrong_peer_res = pull_blob_from_peer(
            node_c.endpoint(),
            host_addr.clone(),
            &ticket_for_b.ticket_id,
            &dst_dir,
            "stolen.mp4",
            None,
            None,
            |_| {},
        )
        .await;
        assert!(wrong_peer_res.is_err());
        assert!(
            wrong_peer_res
                .unwrap_err()
                .to_string()
                .contains("peer_mismatch")
        );

        // 5. Full stream from offset 0 -> byte-for-byte & SHA-256 verified!
        let full_res = pull_blob_from_peer(
            node_b.endpoint(),
            host_addr.clone(),
            &ticket_for_b.ticket_id,
            &dst_dir,
            "demo-video.mp4",
            Some(&expected_sha),
            None,
            |_| {},
        )
        .await?;
        assert_eq!(full_res.resumed_from_offset, 0);
        assert_eq!(full_res.size_bytes as usize, payload.len());
        assert_eq!(full_res.sha256, expected_sha);
        assert_eq!(fs::read(&full_res.saved_path)?, payload);

        // 6. Resumed transfer from offset > 0 (pre-populate first 100 KiB in .luma.part)!
        let resume_offset = 100 * 1024usize;
        let part_resume = TransferKey::new(
            host_addr.id,
            "resumed-video.mp4",
            Some(&expected_sha),
            &ticket_for_b.ticket_id,
        )
        .part(&dst_dir);
        fs::write(&part_resume, &payload[..resume_offset])?;
        let resume_res = pull_blob_from_peer(
            node_b.endpoint(),
            host_addr.clone(),
            &ticket_for_b.ticket_id,
            &dst_dir,
            "resumed-video.mp4",
            Some(&expected_sha),
            None,
            |_| {},
        )
        .await?;
        assert_eq!(resume_res.resumed_from_offset as usize, resume_offset);
        assert_eq!(resume_res.size_bytes as usize, payload.len());
        assert_eq!(resume_res.sha256, expected_sha);
        assert_eq!(fs::read(&resume_res.saved_path)?, payload);
        assert!(!part_resume.exists());

        // 7. Oversized stale .luma.part automatically resets offset to 0 and succeeds!
        let oversized_part = TransferKey::new(
            host_addr.id,
            "reset-video.mp4",
            Some(&expected_sha),
            &ticket_for_b.ticket_id,
        )
        .part(&dst_dir);
        fs::write(&oversized_part, vec![0xEEu8; payload.len() + 4096])?;
        let reset_res = pull_blob_from_peer(
            node_b.endpoint(),
            host_addr.clone(),
            &ticket_for_b.ticket_id,
            &dst_dir,
            "reset-video.mp4",
            Some(&expected_sha),
            None,
            |_| {},
        )
        .await?;
        assert_eq!(reset_res.resumed_from_offset, 0);
        assert_eq!(reset_res.sha256, expected_sha);
        assert_eq!(fs::read(&reset_res.saved_path)?, payload);

        // 8. Auto-dedup filename `(1)` when destination already exists!
        let dedup_res = pull_blob_from_peer(
            node_b.endpoint(),
            host_addr.clone(),
            &ticket_for_b.ticket_id,
            &dst_dir,
            "demo-video.mp4",
            Some(&expected_sha),
            None,
            |_| {},
        )
        .await?;
        assert_eq!(dedup_res.file_name, "demo-video (1).mp4");
        assert_eq!(fs::read(&dedup_res.saved_path)?, payload);

        let second = base_dir.join("second.bin");
        fs::write(&second, b"distinct")?;
        let other = store.mint_ticket(&node_b.node_id().to_string(), &second)?;
        let (a, b) = tokio::try_join!(
            pull_blob_task(
                node_b.endpoint(),
                host_addr.clone(),
                &ticket_for_b.ticket_id,
                &dst_dir,
                "same.bin",
                Some(&expected_sha),
                None,
                "a",
                |_| {}
            ),
            pull_blob_task(
                node_b.endpoint(),
                host_addr.clone(),
                &other.ticket_id,
                &dst_dir,
                "same.bin",
                Some(&other.sha256),
                None,
                "b",
                |_| {}
            )
        )?;
        assert_ne!(a.saved_path, b.saved_path);
        assert_eq!(fs::read(a.saved_path)?, payload);
        assert_eq!(fs::read(b.saved_path)?, b"distinct");
        node_c.shutdown().await;
        node_b.shutdown().await;
        node_a.shutdown().await;
        let _ = fs::remove_dir_all(&base_dir);
        Ok(())
    }
}
