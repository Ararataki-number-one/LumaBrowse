//! Peer-bound ticket lifetime, validation and file hash cache.

use super::files::{
    compute_file_sha256, digest_handle, guess_mime, now_unix_secs, open_source,
    sanitize_received_filename, validate_regular_file, verify_on_worker,
};
use crate::sync::node::{SyncResult, constant_time_eq};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::Seek,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Default blob download ticket lifetime (30 minutes).
pub const BLOB_TICKET_TTL_SECS: u64 = 30 * 60;
const TICKET_REUSE_MIN_REMAINING_SECS: u64 = 5 * 60;
const MAX_HASH_CACHE_ENTRIES: usize = 512;
const MAX_TICKETS: usize = 4096;
const MAX_RECEIPTS: usize = 128;

/// A path in the history alone cannot authorize sending whatever occupies
/// that path later. Bind the completion digest and a revocable weak callback.
struct DownloadReceipt {
    owner: String,
    path: PathBuf,
    size: u64,
    modified: SystemTime,
    digest: String,
    allowed: Arc<dyn Fn() -> bool + Send + Sync>,
    issued: std::time::Instant,
}

#[derive(Clone)]
struct Issued {
    ticket: BlobTicket,
    download: Option<Arc<DownloadReceipt>>,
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

/// Thread-safe peer-bound blob ticket registry with automatic expiry pruning and SHA-256 caching.
#[derive(Default)]
pub struct BlobTicketStore {
    tickets: Mutex<HashMap<String, Issued>>,
    downloads: Mutex<HashMap<String, Arc<DownloadReceipt>>>,
    hash_cache: Mutex<HashMap<(PathBuf, u64, SystemTime), String>>,
}

impl BlobTicketStore {
    pub(crate) fn revoke_peer(&self, id: &str) {
        if let Ok(mut map) = self.tickets.lock() {
            map.retain(|_, item| item.ticket.allowed_peer_node_id != id);
        }
        if let Ok(mut map) = self.downloads.lock() {
            map.retain(|_, item| item.owner != id);
        }
    }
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
        map.retain(|_, t| t.ticket.expires_at_sec >= now);
        before.saturating_sub(map.len())
    }

    /// Computes or returns a cached lowercase 64-hex SHA-256 for a regular non-symlink file.
    pub fn cached_file_sha256(&self, file_path: &Path) -> SyncResult<(PathBuf, u64, String)> {
        let (canon, size_bytes, modified) = validate_regular_file(file_path)?;
        let key = (canon.clone(), size_bytes, modified);
        let precise = modified
            .duration_since(UNIX_EPOCH)
            .is_ok_and(|d| d.subsec_nanos() != 0);
        if precise
            && let Ok(cache) = self.hash_cache.lock()
            && let Some(hit) = cache.get(&key)
        {
            return Ok((canon, size_bytes, hit.clone()));
        }
        let (actual_size, sha256) = compute_file_sha256(&canon)?;
        if actual_size != size_bytes || validate_regular_file(&canon)? != key {
            return Err("blob changed during verification".into());
        }
        if precise && let Ok(mut cache) = self.hash_cache.lock() {
            if cache.len() >= MAX_HASH_CACHE_ENTRIES {
                cache.clear();
            }
            cache.insert(key, sha256.clone());
        }
        Ok((canon, actual_size, sha256))
    }

    pub(super) fn open_ticket_file(
        &self,
        ticket: &BlobTicket,
        stopped: &AtomicBool,
    ) -> SyncResult<std::fs::File> {
        // A metadata cache is only a minting optimization. A file can be
        // rewritten with exactly its previous timestamp and length. Verify
        // on the same read-only handle that will supply the response bytes.
        let mut file = open_source(&ticket.file_path)?;
        if file.metadata()?.len() != ticket.size_bytes {
            return Err("blob file changed after ticket was minted".into());
        }
        let (size, hash) = digest_handle(&mut file, || stopped.load(Ordering::Acquire))?;
        if size != ticket.size_bytes || hash != ticket.sha256 {
            if let Ok(mut cache) = self.hash_cache.lock() {
                cache.retain(|(path, _, _), _| path != &ticket.file_path);
            }
            return Err("blob file changed after ticket was minted".into());
        }
        self.validate_ticket(&ticket.ticket_id, &ticket.allowed_peer_node_id)
            .map_err(|_| "ticket expired or revoked during verification")?;
        file.rewind()?;
        Ok(file)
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
        self.issue(peer_id, canon, size_bytes, sha256, ttl_secs, None)
    }

    pub(crate) async fn bind_download(
        &self,
        task: &str,
        peer: &str,
        path: &Path,
        expected_size: u64,
        allowed: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> SyncResult<()> {
        if task.is_empty() || peer.is_empty() || !allowed() {
            return Err("download is not authorized".into());
        }
        let (path, size, modified) = validate_regular_file(path)?;
        if size != expected_size {
            return Err("download size changed".into());
        }
        let mut file = open_source(&path)?;
        let digest = verify_on_worker(move |stopped| {
            let (actual, hash) = digest_handle(&mut file, || stopped.load(Ordering::Acquire))?;
            if actual != size || file.metadata()?.modified()? != modified {
                return Err("download changed during verification".into());
            }
            Ok(hash)
        })
        .await?;
        if !allowed() {
            return Err("download is no longer authorized".into());
        }
        let mut map = self
            .downloads
            .lock()
            .map_err(|_| "download receipts unavailable")?;
        if map.len() >= MAX_RECEIPTS
            && let Some(first) = map
                .iter()
                .min_by_key(|(_, r)| r.issued)
                .map(|(id, _)| id.clone())
        {
            map.remove(&first);
        }
        map.insert(
            task.to_owned(),
            Arc::new(DownloadReceipt {
                owner: peer.to_owned(),
                path,
                size,
                modified,
                digest,
                allowed,
                issued: std::time::Instant::now(),
            }),
        );
        Ok(())
    }

    pub(crate) fn download_ticket(
        &self,
        task: &str,
        peer: &str,
        path: &Path,
    ) -> SyncResult<BlobTicket> {
        let receipt = self
            .downloads
            .lock()
            .map_err(|_| "download receipts unavailable")?
            .get(task)
            .cloned()
            .ok_or("no verified completion record")?;
        if receipt.owner != peer || !(receipt.allowed)() {
            return Err("download is not authorized".into());
        }
        let (canon, size, mtime) = validate_regular_file(path)?;
        if canon != receipt.path || size != receipt.size || mtime != receipt.modified {
            return Err("download changed after completion".into());
        }
        self.issue(
            peer,
            canon,
            size,
            receipt.digest.clone(),
            BLOB_TICKET_TTL_SECS,
            Some(receipt),
        )
    }

    fn issue(
        &self,
        peer_id: &str,
        canon: PathBuf,
        size_bytes: u64,
        sha256: String,
        ttl_secs: u64,
        download: Option<Arc<DownloadReceipt>>,
    ) -> SyncResult<BlobTicket> {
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
        map.retain(|_, t| t.ticket.expires_at_sec >= now);

        // Reuse an unexpired ticket for the same (peer, canonical_path, size, sha256) when using default TTL
        if ttl_secs >= TICKET_REUSE_MIN_REMAINING_SECS {
            let min_exp = now.saturating_add(TICKET_REUSE_MIN_REMAINING_SECS);
            if let Some(existing) = map.values().find(|entry| {
                let same_scope = match (&entry.download, &download) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                };
                let t = &entry.ticket;
                same_scope
                    && t.allowed_peer_node_id == peer_id
                    && t.file_path == canon
                    && t.size_bytes == size_bytes
                    && t.sha256 == sha256
                    && t.expires_at_sec >= min_exp
            }) {
                return Ok(existing.ticket.clone());
            }
        }

        if map.len() >= MAX_TICKETS {
            return Err("too many active blob tickets".into());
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
        map.insert(
            ticket.ticket_id.clone(),
            Issued {
                ticket: ticket.clone(),
                download,
            },
        );
        Ok(ticket)
    }

    /// Inserts an explicit ticket directly (primarily useful for deterministic expiry tests).
    #[cfg(test)]
    pub fn insert_raw_ticket_for_test(&self, ticket: BlobTicket) {
        if let Ok(mut map) = self.tickets.lock() {
            map.insert(
                ticket.ticket_id.clone(),
                Issued {
                    ticket,
                    download: None,
                },
            );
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

        let Issued { ticket, download } = match map.get(clean_id).cloned() {
            Some(t) => t,
            None => {
                map.retain(|_, t| t.ticket.expires_at_sec >= now);
                return Err(("ticket_not_found", "Unknown blob ticketId".to_owned()));
            }
        };

        if now > ticket.expires_at_sec {
            map.remove(clean_id);
            map.retain(|_, t| t.ticket.expires_at_sec >= now);
            return Err(("ticket_expired", "Blob ticket has expired".to_owned()));
        }

        drop(map);
        if !constant_time_eq(
            remote_node_id.as_bytes(),
            ticket.allowed_peer_node_id.as_bytes(),
        ) {
            return Err((
                "peer_mismatch",
                "Blob ticket is not authorized for this peer".to_owned(),
            ));
        }

        if let Some(receipt) = download
            && !(receipt.allowed)()
        {
            return Err((
                "ticket_expired",
                "Download is no longer available".to_owned(),
            ));
        }
        Ok(ticket)
    }
}
