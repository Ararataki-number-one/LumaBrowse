//! Serialized storage, cleanup and database health results.

pub use crate::core::integrity::{IntegrityHealthReport, IntegrityIssue};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStorageItem {
    pub profile_id: u32,
    pub profile_name: String,
    pub running: bool,
    pub trashed: bool,
    pub total_bytes: u64,
    pub cache_bytes: u64,
    pub state_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsageReport {
    pub data_dir: String,
    pub total_bytes: u64,
    pub database_bytes: u64,
    pub kernels_bytes: u64,
    pub extensions_bytes: u64,
    pub profiles_state_bytes: u64,
    pub prunable_cache_bytes: u64,
    pub running_cache_bytes: u64,
    pub profile_count: usize,
    pub top_profiles: Vec<ProfileStorageItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneCachesReport {
    pub cleaned_profiles: usize,
    pub skipped_running: usize,
    pub freed_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityRepairReport {
    pub removed_missing_extensions: usize,
    pub cleaned_dangling_refs: usize,
    pub removed_orphan_dirs: usize,
    pub freed_bytes: u64,
    pub report_after: IntegrityHealthReport,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactDatabaseReport {
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub freed_bytes: u64,
    pub compacted: bool,
    pub redb_ok: bool,
    pub dpapi_checked: usize,
    pub dpapi_healthy: usize,
    pub dpapi_corrupted: usize,
}
