use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub percent: u8,
    pub stage: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: u64,
    pub eta_seconds: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledKernel {
    pub id: String,
    pub family: String,
    pub name: String,
    pub version: String,
    pub executable: String,
    pub sha256: String,
    pub is_fingerprint_patched: bool,
    pub installed_at: u64,
    #[serde(default)]
    pub disk_size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogKernel {
    pub id: String,
    pub family: String,
    pub name: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size_hint: String,
    pub notes: String,
    pub recommended: bool,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelHealthItem {
    pub id: String,
    pub family: String,
    pub name: String,
    pub version: String,
    pub executable: String,
    pub disk_size_bytes: u64,
    pub active: bool,
    pub healthy: bool,
    pub issues: Vec<String>,
    pub repairable: bool,
    pub update_available: bool,
    pub latest_version: Option<String>,
    pub latest_catalog_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelMaintenanceReport {
    pub checked_at: u64,
    pub total_installed: usize,
    pub healthy_count: usize,
    pub broken_count: usize,
    pub updates_available: usize,
    pub orphan_temp_count: usize,
    pub orphan_temp_bytes: u64,
    pub broken_active_families: Vec<String>,
    pub items: Vec<KernelHealthItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelStorageRepairReport {
    pub removed_orphan_entries: usize,
    pub reclaimed_bytes: u64,
    pub pruned_manifest_entries: usize,
    pub cleared_active_families: Vec<String>,
    pub remaining_installed: usize,
}
