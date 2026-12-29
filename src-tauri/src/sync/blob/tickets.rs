//! Peer-bound ticket lifetime, validation and file hash cache.

use super::files::{
    compute_file_sha256, guess_mime, now_unix_secs, sanitize_received_filename,
    validate_regular_file,
};
use crate::sync::node::{SyncResult, constant_time_eq};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Default blob download ticket lifetime (30 minutes).
pub const BLOB_TICKET_TTL_SECS: u64 = 30 * 60;
const TICKET_REUSE_MIN_REMAINING_SECS: u64 = 5 * 60;
const MAX_HASH_CACHE_ENTRIES: usize = 512;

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
