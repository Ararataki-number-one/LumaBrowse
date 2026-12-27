use crate::sync::payload::GeoHint;
use crate::sync::payload::SyncedVaultEntry;
use serde::Deserialize;
use serde::Serialize;
use std::time::Duration;

pub(super) const MAX_INBOX_CONTENT_BYTES: usize = 64 * 1024;
pub(super) const REMOTE_TABS_TIMEOUT: Duration = Duration::from_millis(2500);

/// Summary item returned by `env.list`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvListItem {
    pub sync_uuid: String,
    pub profile_id: u32,
    pub revision: u64,
    pub running: bool,
    pub name: String,
    pub group: String,
    pub color: u8,
    pub favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_hint: Option<GeoHint>,
    pub active_urls: Vec<String>,
    pub updated_at_ms: i64,
    pub bookmarks_count: usize,
    pub has_proxy: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EnvPullParams {
    pub(super) sync_uuid: String,
    #[serde(default)]
    pub(super) modules: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EnvHandoffParams {
    pub(super) sync_uuid: String,
    #[serde(default)]
    pub(super) close_desktop: Option<bool>,
    #[serde(default)]
    pub(super) modules: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VaultSyncParams {
    #[serde(default, alias = "entries")]
    pub(super) items: Vec<SyncedVaultEntry>,
    #[serde(default)]
    pub(super) since_ms: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DownloadSubmitParams {
    pub(super) kind: String,
    pub(super) raw_text: String,
    #[serde(default)]
    pub(super) sync_uuid: String,
    #[serde(default)]
    pub(super) quality: String,
    #[serde(default)]
    pub(super) auto_pull_back: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DownloadStatusParams {
    #[serde(default)]
    pub(super) task_id: String,
    #[serde(default)]
    pub(super) limit: Option<usize>,
}

/// Queue task summary returned by `download.status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatusTask {
    pub task_id: String,
    pub source: String,
    pub title: String,
    pub status: String,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_text: String,
    pub eta_text: String,
    pub file_name: String,
    pub error: String,
    pub blob_ticket_id: String,
    pub sha256: String,
    pub sync_uuid: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FileOfferParams {
    pub(super) ticket_id: String,
    pub(super) file_name: String,
    pub(super) size_bytes: u64,
    pub(super) sha256: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) mime: String,
    #[serde(default)]
    pub(super) target_scope: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InboxSendParams {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) scope: String,
    pub(super) kind: String,
    pub(super) content: String,
    #[serde(default)]
    pub(super) title: String,
    #[serde(default)]
    pub(super) created_at_ms: i64,
}

/// Live tab entry returned by `/lumapocket/rpc/1` `tabs.list`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedTabInfo {
    pub sync_uuid: String,
    pub env_name: String,
    pub title: String,
    pub url: String,
    pub active: bool,
}

/// Aggregated remote tab returned to Desktop `Ctrl+K` Command Palette.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemotePeerTab {
    pub peer_node_id: String,
    pub peer_name: String,
    pub sync_uuid: String,
    pub env_name: String,
    pub title: String,
    pub url: String,
    pub active: bool,
}
