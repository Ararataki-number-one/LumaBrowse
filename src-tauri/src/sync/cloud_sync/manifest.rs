//! Validate current, previous and legacy snapshot metadata.

use super::contract::{INVALID, Result};
use crate::sync::payload::MAX_LPENV_BYTES;
use serde_json::Value;

pub(super) const MANIFEST: &str = "manifest.json";
pub(super) const SNAP: &str = "vault-snapshot.lpenv";
pub(super) const SCHEMA: &str = "lumapocket.cloud.v2";

pub(super) struct Snapshot {
    pub(super) generation: Option<String>,
    pub(super) path: String,
    pub(super) digest: String,
    pub(super) size: usize,
}
pub(super) fn valid_generation(g: &str) -> bool {
    g.split_once('-').is_some_and(|(time, suffix)| {
        (10..=16).contains(&time.len())
            && time.bytes().all(|b| b.is_ascii_digit())
            && suffix.len() == 8
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    })
}
impl Snapshot {
    pub(super) fn parse(m: &Value, previous: bool) -> Result<Self> {
        let legacy = m.get("schema").is_none() || m["schema"] == "lumapocket.cloud.v1";
        if (!legacy && m["schema"] != SCHEMA) || m.get("format").is_some_and(|v| v != "age-v1") {
            return Err(INVALID);
        }
        let (generation, path, digest, size) = if previous {
            (
                &m["previousGeneration"],
                &m["previousSnapshotPath"],
                &m["previousSha256"],
                &m["previousSizeBytes"],
            )
        } else {
            if m.get("sha256").is_some()
                && m.get("snapshotSha256").is_some()
                && m["sha256"] != m["snapshotSha256"]
            {
                return Err(INVALID);
            }
            (
                &m["generation"],
                &m["snapshotPath"],
                m.get("sha256").unwrap_or(&m["snapshotSha256"]),
                &m["sizeBytes"],
            )
        };
        let size = size
            .as_u64()
            .filter(|n| (1..=MAX_LPENV_BYTES as u64).contains(n))
            .ok_or(INVALID)? as usize;
        let digest = digest
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(INVALID)?
            .to_ascii_lowercase();
        if legacy || (previous && generation.is_null() && path == SNAP) {
            return Ok(Self {
                generation: None,
                path: SNAP.into(),
                size,
                digest,
            });
        }
        let g = generation
            .as_str()
            .filter(|g| valid_generation(g))
            .ok_or(INVALID)?;
        let expected = format!("snapshots/{g}.lpenv");
        if path != &expected || (!previous && m["manifestPath"] != format!("manifests/{g}.json")) {
            return Err(INVALID);
        }
        Ok(Self {
            generation: Some(g.into()),
            path: expected,
            digest,
            size,
        })
    }
}
