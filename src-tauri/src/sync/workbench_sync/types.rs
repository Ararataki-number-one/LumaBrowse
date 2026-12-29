use serde::{Deserialize, Serialize};

use std::collections::{HashMap, HashSet};

pub(super) const WORKBENCH_SYNC_STATE_FILE: &str = "workbench_sync_state.json";
pub(super) const CONFLICT_SUFFIX: &str = "（冲突副本）";
pub(super) const MAX_SYNCED_MEMOS: usize = 500;
pub(super) const MAX_SYNCED_BOOKMARKS: usize = 500;
pub(super) const MAX_SYNCED_WEB_TOOLS: usize = 128;

/// Checklist item inside a synced memo (preserved lossless across desktop <-> phone roundtrips).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedMemoCheckItem {
    pub id: String,
    pub text: String,
    pub done: bool,
}

/// Synchronized memo / sticky note payload.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedMemo {
    pub id: String,
    pub title: String,
    pub content: String,
    pub items: Vec<SyncedMemoCheckItem>,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

/// Synchronized cloud drive bookmark payload.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedCloudBookmark {
    pub id: String,
    pub title: String,
    pub provider_id: String,
    pub provider_name: String,
    pub clean_url: String,
    pub extract_code: String,
    pub note: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

/// Synchronized custom web tool card payload.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedWebTool {
    pub id: String,
    pub title: String,
    pub url: String,
    pub description: String,
    pub accent_hex: String,
    pub icon: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

/// Request payload for `/lumapocket/rpc/1` `workbench.sync`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchSyncPayload {
    pub memos: Vec<SyncedMemo>,
    pub cloud_bookmarks: Vec<SyncedCloudBookmark>,
    pub web_tools: Vec<SyncedWebTool>,
}

/// Merge counters returned in `workbench.sync` response.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchSyncStats {
    pub memos_merged: usize,
    pub bookmarks_merged: usize,
    pub tools_merged: usize,
}

/// Response payload for `/lumapocket/rpc/1` `workbench.sync`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchSyncResponse {
    pub server_now_ms: i64,
    pub memos: Vec<SyncedMemo>,
    pub cloud_bookmarks: Vec<SyncedCloudBookmark>,
    pub web_tools: Vec<SyncedWebTool>,
    pub stats: WorkbenchSyncStats,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct WorkbenchSyncState {
    pub(super) version: u32,
    pub(super) memos: HashMap<String, SyncedMemo>,
    pub(super) cloud_bookmarks: HashMap<String, SyncedCloudBookmark>,
    pub(super) web_tools: HashMap<String, SyncedWebTool>,
    pub(super) mirrored_memo_ids: HashSet<String>,
    pub(super) mirrored_bookmark_ids: HashSet<String>,
    pub(super) mirrored_tool_ids: HashSet<String>,
}
