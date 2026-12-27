//! Bidirectional Bento Workbench Sync (`workbench.sync`) for LumaPocket Sync v2.0 Phase 2.
//!
//! Synchronizes three Bento workbench collections between Windows LumaBrowse and Android PocketChat:
//! 1. `memos` <-> `WorkbenchCanvas` `sticky-note` widgets (conflict-copy protected + lossless checklist `items` + tombstones)
//! 2. `cloudBookmarks` <-> `WorkbenchState.cloud_bookmarks` (LWW + tombstone anti-resurrection)
//! 3. `webTools` <-> `WorkbenchState.custom_plugins` (`kind == "web_tool"`) + `WorkbenchCanvas` `web-tool` widgets (LWW + tombstones)
//!
//! Metadata & tombstones persist atomically in `<data_dir>/workbench_sync_state.json` (zero secrets).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::context::AppState;
use crate::core::model::{label, multiline_note, now, now_ms};
use crate::core::storage::atomic_write;
use crate::network::address::valid;
use crate::plugins::registry::WorkbenchState;
use crate::plugins::registry::{CloudBookmark, WorkbenchPlugin};
use crate::sync::node::SyncResult;

const WORKBENCH_SYNC_STATE_FILE: &str = "workbench_sync_state.json";
const CONFLICT_SUFFIX: &str = "（冲突副本）";
const MAX_SYNCED_MEMOS: usize = 500;
const MAX_SYNCED_BOOKMARKS: usize = 500;
const MAX_SYNCED_WEB_TOOLS: usize = 128;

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
struct WorkbenchSyncState {
    version: u32,
    memos: HashMap<String, SyncedMemo>,
    cloud_bookmarks: HashMap<String, SyncedCloudBookmark>,
    web_tools: HashMap<String, SyncedWebTool>,
    mirrored_memo_ids: HashSet<String>,
    mirrored_bookmark_ids: HashSet<String>,
    mirrored_tool_ids: HashSet<String>,
}

fn load_sync_state(data_dir: &Path) -> SyncResult<WorkbenchSyncState> {
    let path = data_dir.join(WORKBENCH_SYNC_STATE_FILE);
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(WorkbenchSyncState {
                version: 1,
                ..Default::default()
            });
        }
        Err(e) => return Err(e.into()),
    };
    let mut state: WorkbenchSyncState = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    if state.version == 0 {
        state.version = 1;
    }
    Ok(state)
}

fn save_sync_state(data_dir: &Path, sync_state: &WorkbenchSyncState) -> SyncResult<()> {
    let path = data_dir.join(WORKBENCH_SYNC_STATE_FILE);
    let bytes = serde_json::to_vec_pretty(sync_state)?;
    atomic_write(&path, &bytes)?;
    Ok(())
}

/// Renders a `SyncedMemo` into the desktop `sticky-note` widget's `noteContent` string
/// while preserving checklist items visually.
pub fn render_memo_to_note_content(memo: &SyncedMemo) -> String {
    let body = memo.content.trim_end();
    if memo.items.is_empty() {
        return body.to_owned();
    }
    let mut lines = Vec::with_capacity(memo.items.len() + 1);
    if !body.is_empty() {
        lines.push(body.to_owned());
    }
    for item in &memo.items {
        let mark = if item.done { "☑" } else { "☐" };
        lines.push(format!("{mark} {}", item.text.trim()));
    }
    lines.join("\n")
}

fn tone_to_accent_hex(tone: &str) -> String {
    match tone.trim().to_ascii_lowercase().as_str() {
        "cobalt" => "#2563EB",
        "emerald" => "#059669",
        "amber" => "#D97706",
        "violet" => "#7C3AED",
        "rose" => "#E11D48",
        _ => "#6366F1",
    }
    .to_owned()
}

fn accent_hex_to_tone(hex: &str) -> &'static str {
    let clean = hex.trim().trim_start_matches('#').to_ascii_lowercase();
    if clean.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        if g > r && g >= b {
            return "emerald";
        }
        if r > 200 && g > 120 && b < 90 {
            return "amber";
        }
        if r > 180 && b > 60 && g < 100 {
            return "rose";
        }
        if b > 180 && r > 90 && g < 120 {
            return "violet";
        }
        if b > r && b > g {
            return "cobalt";
        }
    }
    "violet"
}

fn normalize_tool_icon(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "video" | "download" | "cloud" | "sparkles" | "globe" | "wrench" | "terminal"
        | "blocks" => raw.trim().to_ascii_lowercase(),
        _ => "sparkles".into(),
    }
}

fn make_conflict_memo_title(base: &str) -> String {
    let clean = base.trim();
    let fallback = if clean.is_empty() { "便签" } else { clean };
    if fallback.ends_with(CONFLICT_SUFFIX) {
        return fallback.chars().take(60).collect();
    }
    let suffix_chars = CONFLICT_SUFFIX.chars().count();
    let max_prefix = 60usize.saturating_sub(suffix_chars);
    let prefix: String = fallback.chars().take(max_prefix).collect();
    format!("{prefix}{CONFLICT_SUFFIX}")
}

fn sanitize_id(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return None;
    }
    Some(s.to_owned())
}

fn sanitize_memo_items(items: Vec<SyncedMemoCheckItem>) -> Vec<SyncedMemoCheckItem> {
    items
        .into_iter()
        .take(200)
        .filter_map(|mut it| {
            let text = label(&it.text, 240, false).ok()?;
            if text.is_empty() {
                return None;
            }
            if it.id.trim().is_empty() {
                it.id = uuid::Uuid::new_v4().to_string();
            } else {
                it.id = it.id.trim().chars().take(64).collect();
            }
            it.text = text;
            Some(it)
        })
        .collect()
}

fn memo_has_body(m: &SyncedMemo) -> bool {
    !m.content.trim().is_empty() || !m.items.is_empty()
}

fn memo_body_differs(a: &SyncedMemo, b: &SyncedMemo) -> bool {
    a.content.trim() != b.content.trim() || a.items != b.items
}

fn is_valid_bookmark_url(url: &str) -> bool {
    let u = url.trim();
    !u.is_empty() && (valid(u) || u.starts_with("magnet:?") || u.starts_with("ed2k://"))
}

fn ensure_canvas_layout_object(layout: &mut Value) {
    let valid_boards = layout
        .as_object()
        .and_then(|o| o.get("boards"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    if !valid_boards {
        *layout = json!({
            "version": 1,
            "activeBoardId": "board-main",
            "boards": [
                {
                    "id": "board-main",
                    "name": "主桌面",
                    "wallpaper": "dots",
                    "widgets": []
                }
            ]
        });
    }
}

/// Captures local desktop edits, additions, and deletions from `WorkbenchState` into `sync_state`.
fn snapshot_desktop_into_sync_state(wb: &WorkbenchState, sync_state: &mut WorkbenchSyncState) {
    let ts_now = now_ms();

    // 1. Snapshot sticky-note widgets & web-tool widgets from `canvas_layout`
    let mut seen_canvas_memos = HashSet::new();
    let mut seen_local_tools = HashSet::new();
    let has_canvas_boards = wb
        .canvas_layout
        .get("boards")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());

    if let Some(boards) = wb.canvas_layout.get("boards").and_then(Value::as_array) {
        for board in boards {
            let Some(widgets) = board.get("widgets").and_then(Value::as_array) else {
                continue;
            };
            for w in widgets {
                let w_type = w.get("type").and_then(Value::as_str).unwrap_or("");
                let Some(w_id) = w.get("id").and_then(Value::as_str).and_then(sanitize_id) else {
                    continue;
                };
                if w_type == "sticky-note" {
                    seen_canvas_memos.insert(w_id.clone());
                    let title = w
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("桌面便签")
                        .trim()
                        .to_owned();
                    let note_content = w
                        .get("noteContent")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();

                    match sync_state.memos.get_mut(&w_id) {
                        Some(existing) if !existing.deleted => {
                            let rendered = render_memo_to_note_content(existing);
                            if existing.title.trim() != title.trim()
                                || rendered.trim_end() != note_content.trim_end()
                            {
                                existing.title = if title.is_empty() {
                                    "桌面便签".to_owned()
                                } else {
                                    title
                                };
                                // Preserve checklist items if only title changed, otherwise reflect edited text
                                if rendered.trim_end() != note_content.trim_end() {
                                    existing.content = note_content;
                                    existing.items.clear();
                                }
                                existing.updated_at_ms = ts_now.max(existing.updated_at_ms + 1);
                            }
                        }
                        Some(_) => {
                            // Previously tombstoned; leave tombstoned so mirror phase removes stale widget.
                        }
                        None => {
                            sync_state.memos.insert(
                                w_id.clone(),
                                SyncedMemo {
                                    id: w_id.clone(),
                                    title: if title.is_empty() {
                                        "桌面便签".to_owned()
                                    } else {
                                        title
                                    },
                                    content: note_content,
                                    items: Vec::new(),
                                    updated_at_ms: ts_now,
                                    deleted: false,
                                },
                            );
                        }
                    }
                    sync_state.mirrored_memo_ids.insert(w_id);
                } else if w_type == "web-tool" {
                    let tool_id = w
                        .get("pluginId")
                        .and_then(Value::as_str)
                        .and_then(sanitize_id)
                        .unwrap_or(w_id);
                    if tool_id.to_ascii_lowercase().starts_with("builtin.") {
                        continue;
                    }
                    let url = w
                        .get("toolUrl")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    if !valid(&url) {
                        continue;
                    }
                    seen_local_tools.insert(tool_id.clone());
                    let title = w
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("快捷工具")
                        .trim()
                        .to_owned();
                    let desc = w
                        .get("toolDesc")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    let icon = normalize_tool_icon(
                        w.get("toolIcon")
                            .and_then(Value::as_str)
                            .unwrap_or("sparkles"),
                    );
                    let tone = w.get("tone").and_then(Value::as_str).unwrap_or("violet");
                    let accent_hex = tone_to_accent_hex(tone);

                    match sync_state.web_tools.get_mut(&tool_id) {
                        Some(existing) if !existing.deleted => {
                            if existing.title != title
                                || existing.url != url
                                || existing.description != desc
                                || existing.icon != icon
                            {
                                existing.title = title;
                                existing.url = url;
                                existing.description = desc;
                                existing.icon = icon;
                                if existing.accent_hex.is_empty() {
                                    existing.accent_hex = accent_hex;
                                }
                                existing.updated_at_ms = ts_now.max(existing.updated_at_ms + 1);
                            }
                        }
                        Some(_) => {}
                        None => {
                            sync_state.web_tools.insert(
                                tool_id.clone(),
                                SyncedWebTool {
                                    id: tool_id.clone(),
                                    title,
                                    url,
                                    description: desc,
                                    accent_hex,
                                    icon,
                                    updated_at_ms: ts_now,
                                    deleted: false,
                                },
                            );
                        }
                    }
                    sync_state.mirrored_tool_ids.insert(tool_id);
                }
            }
        }
    }

    // Detect desktop-deleted memos (only when canvas_layout is populated and memo was previously mirrored)
    if has_canvas_boards {
        let mirrored_copy: Vec<String> = sync_state.mirrored_memo_ids.iter().cloned().collect();
        for id in mirrored_copy {
            if !seen_canvas_memos.contains(&id)
                && let Some(m) = sync_state.memos.get_mut(&id)
                && !m.deleted
            {
                m.deleted = true;
                m.updated_at_ms = ts_now.max(m.updated_at_ms + 1);
            }
        }
    }

    // 2. Snapshot `WorkbenchState.cloud_bookmarks`
    let mut seen_bookmarks = HashSet::new();
    for bm in &wb.cloud_bookmarks {
        let Some(bm_id) = sanitize_id(&bm.id) else {
            continue;
        };
        if !is_valid_bookmark_url(&bm.clean_url) {
            continue;
        }
        seen_bookmarks.insert(bm_id.clone());
        let bm_ts = if bm.created_at > 0 {
            (bm.created_at as i64).saturating_mul(1000)
        } else {
            ts_now
        };
        match sync_state.cloud_bookmarks.get_mut(&bm_id) {
            Some(existing) if !existing.deleted => {
                if existing.title != bm.title
                    || existing.provider_id != bm.provider_id
                    || existing.provider_name != bm.provider_name
                    || existing.clean_url != bm.clean_url
                    || existing.extract_code != bm.extract_code
                    || existing.note != bm.note
                {
                    existing.title = bm.title.clone();
                    existing.provider_id = bm.provider_id.clone();
                    existing.provider_name = bm.provider_name.clone();
                    existing.clean_url = bm.clean_url.clone();
                    existing.extract_code = bm.extract_code.clone();
                    existing.note = bm.note.clone();
                    existing.updated_at_ms = ts_now.max(existing.updated_at_ms + 1);
                }
            }
            Some(_) => {}
            None => {
                sync_state.cloud_bookmarks.insert(
                    bm_id.clone(),
                    SyncedCloudBookmark {
                        id: bm_id.clone(),
                        title: bm.title.clone(),
                        provider_id: bm.provider_id.clone(),
                        provider_name: bm.provider_name.clone(),
                        clean_url: bm.clean_url.clone(),
                        extract_code: bm.extract_code.clone(),
                        note: bm.note.clone(),
                        updated_at_ms: bm_ts,
                        deleted: false,
                    },
                );
            }
        }
        sync_state.mirrored_bookmark_ids.insert(bm_id);
    }

    // Detect desktop-deleted cloud bookmarks
    let mirrored_bms: Vec<String> = sync_state.mirrored_bookmark_ids.iter().cloned().collect();
    for id in mirrored_bms {
        if !seen_bookmarks.contains(&id)
            && let Some(bm) = sync_state.cloud_bookmarks.get_mut(&id)
            && !bm.deleted
        {
            bm.deleted = true;
            bm.updated_at_ms = ts_now.max(bm.updated_at_ms + 1);
        }
    }

    // 3. Snapshot `WorkbenchState.custom_plugins` (`kind == "web_tool"`)
    for plugin in wb.custom_plugins.iter().filter(|p| p.kind == "web_tool") {
        let Some(tool_id) = sanitize_id(&plugin.id) else {
            continue;
        };
        if tool_id.to_ascii_lowercase().starts_with("builtin.") || !valid(&plugin.entry_url) {
            continue;
        }
        seen_local_tools.insert(tool_id.clone());
        let tool_ts = if plugin.installed_at > 0 {
            (plugin.installed_at as i64).saturating_mul(1000)
        } else {
            ts_now
        };
        match sync_state.web_tools.get_mut(&tool_id) {
            Some(existing) if !existing.deleted => {
                if existing.title != plugin.name
                    || existing.url != plugin.entry_url
                    || existing.description != plugin.description
                    || existing.icon != plugin.icon
                {
                    existing.title = plugin.name.clone();
                    existing.url = plugin.entry_url.clone();
                    existing.description = plugin.description.clone();
                    existing.icon = normalize_tool_icon(&plugin.icon);
                    existing.updated_at_ms = ts_now.max(existing.updated_at_ms + 1);
                }
            }
            Some(_) => {}
            None => {
                sync_state.web_tools.insert(
                    tool_id.clone(),
                    SyncedWebTool {
                        id: tool_id.clone(),
                        title: plugin.name.clone(),
                        url: plugin.entry_url.clone(),
                        description: plugin.description.clone(),
                        accent_hex: "#6366F1".to_owned(),
                        icon: normalize_tool_icon(&plugin.icon),
                        updated_at_ms: tool_ts,
                        deleted: false,
                    },
                );
            }
        }
        sync_state.mirrored_tool_ids.insert(tool_id);
    }

    // Detect desktop-deleted web tools
    let mirrored_tools: Vec<String> = sync_state.mirrored_tool_ids.iter().cloned().collect();
    for id in mirrored_tools {
        if !seen_local_tools.contains(&id)
            && let Some(t) = sync_state.web_tools.get_mut(&id)
            && !t.deleted
        {
            t.deleted = true;
            t.updated_at_ms = ts_now.max(t.updated_at_ms + 1);
        }
    }
}

/// Builds the full local desktop `WorkbenchSyncPayload` (including tombstones) for
/// desktop-initiated `workbench.sync` RPC calls.
pub fn build_local_workbench_sync_payload(state: &AppState) -> SyncResult<WorkbenchSyncPayload> {
    let wb = state.workbench.write().map_err(|_| "workbench lock")?;
    let mut sync_state = load_sync_state(&state.data_dir)?;
    snapshot_desktop_into_sync_state(&wb, &mut sync_state);
    save_sync_state(&state.data_dir, &sync_state)?;
    Ok(collect_sorted_payload(&sync_state))
}

fn collect_sorted_payload(sync_state: &WorkbenchSyncState) -> WorkbenchSyncPayload {
    let mut memos: Vec<SyncedMemo> = sync_state.memos.values().cloned().collect();
    memos.sort_by(|a, b| {
        b.updated_at_ms
            .cmp(&a.updated_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut cloud_bookmarks: Vec<SyncedCloudBookmark> =
        sync_state.cloud_bookmarks.values().cloned().collect();
    cloud_bookmarks.sort_by(|a, b| {
        b.updated_at_ms
            .cmp(&a.updated_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut web_tools: Vec<SyncedWebTool> = sync_state.web_tools.values().cloned().collect();
    web_tools.sort_by(|a, b| {
        b.updated_at_ms
            .cmp(&a.updated_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    WorkbenchSyncPayload {
        memos,
        cloud_bookmarks,
        web_tools,
    }
}

/// Mirrors merged `WorkbenchSyncState` back into `AppState.workbench` (`canvas_layout`,
/// `cloud_bookmarks`, `custom_plugins`) and persists both state files atomically.
fn mirror_sync_state_to_desktop(
    wb: &mut WorkbenchState,
    sync_state: &mut WorkbenchSyncState,
) -> SyncResult<()> {
    let has_live_canvas_items = sync_state.memos.values().any(|m| !m.deleted)
        || sync_state.web_tools.values().any(|t| !t.deleted);

    {
        // 1. Mirror memos -> `canvas_layout` `sticky-note` widgets
        if has_live_canvas_items || !wb.canvas_layout.is_null() {
            ensure_canvas_layout_object(&mut wb.canvas_layout);
            let active_board_id = wb
                .canvas_layout
                .get("activeBoardId")
                .and_then(Value::as_str)
                .unwrap_or("board-main")
                .to_owned();

            // Remove tombstoned sticky-note & web-tool widgets from all boards
            if let Some(boards) = wb
                .canvas_layout
                .get_mut("boards")
                .and_then(Value::as_array_mut)
            {
                for board in boards.iter_mut() {
                    if let Some(widgets) = board.get_mut("widgets").and_then(Value::as_array_mut) {
                        widgets.retain(|w| {
                            let w_type = w.get("type").and_then(Value::as_str).unwrap_or("");
                            let w_id = w.get("id").and_then(Value::as_str).unwrap_or("");
                            if w_type == "sticky-note" {
                                return !sync_state.memos.get(w_id).is_some_and(|m| m.deleted);
                            }
                            if w_type == "web-tool" {
                                let pid = w
                                    .get("pluginId")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(w_id);
                                return !sync_state.web_tools.get(pid).is_some_and(|t| t.deleted);
                            }
                            true
                        });
                    }
                }

                // Upsert live memos
                let mut live_memos: Vec<&SyncedMemo> =
                    sync_state.memos.values().filter(|m| !m.deleted).collect();
                live_memos.sort_by(|a, b| a.id.cmp(&b.id));

                for memo in live_memos {
                    let rendered_note = render_memo_to_note_content(memo);
                    let mut updated_existing = false;
                    for board in boards.iter_mut() {
                        if let Some(widgets) =
                            board.get_mut("widgets").and_then(Value::as_array_mut)
                        {
                            for w in widgets.iter_mut() {
                                if w.get("type").and_then(Value::as_str) == Some("sticky-note")
                                    && w.get("id").and_then(Value::as_str) == Some(memo.id.as_str())
                                    && let Some(obj) = w.as_object_mut()
                                {
                                    obj.insert("title".into(), json!(memo.title));
                                    obj.insert("noteContent".into(), json!(rendered_note));
                                    updated_existing = true;
                                    break;
                                }
                            }
                        }
                        if updated_existing {
                            break;
                        }
                    }
                    if !updated_existing {
                        let target_idx = boards
                            .iter()
                            .position(|b| {
                                b.get("id").and_then(Value::as_str)
                                    == Some(active_board_id.as_str())
                            })
                            .unwrap_or(0);
                        if let Some(board) = boards.get_mut(target_idx)
                            && let Some(widgets) =
                                board.get_mut("widgets").and_then(Value::as_array_mut)
                        {
                            widgets.push(json!({
                                "id": memo.id,
                                "type": "sticky-note",
                                "title": memo.title,
                                "size": "S",
                                "tone": "amber",
                                "noteContent": rendered_note,
                            }));
                        }
                    }
                    sync_state.mirrored_memo_ids.insert(memo.id.clone());
                }

                // Upsert live web tools on canvas
                let mut live_tools: Vec<&SyncedWebTool> = sync_state
                    .web_tools
                    .values()
                    .filter(|t| !t.deleted)
                    .collect();
                live_tools.sort_by(|a, b| a.id.cmp(&b.id));

                for tool in live_tools {
                    let tone = accent_hex_to_tone(&tool.accent_hex);
                    let icon = normalize_tool_icon(&tool.icon);
                    let mut updated_existing = false;
                    for board in boards.iter_mut() {
                        if let Some(widgets) =
                            board.get_mut("widgets").and_then(Value::as_array_mut)
                        {
                            for w in widgets.iter_mut() {
                                if w.get("type").and_then(Value::as_str) == Some("web-tool") {
                                    let wid = w.get("id").and_then(Value::as_str).unwrap_or("");
                                    let pid =
                                        w.get("pluginId").and_then(Value::as_str).unwrap_or("");
                                    if (wid == tool.id || pid == tool.id)
                                        && let Some(obj) = w.as_object_mut()
                                    {
                                        obj.insert("title".into(), json!(tool.title));
                                        obj.insert("toolUrl".into(), json!(tool.url));
                                        obj.insert("toolDesc".into(), json!(tool.description));
                                        obj.insert("toolIcon".into(), json!(icon));
                                        obj.insert("pluginId".into(), json!(tool.id));
                                        updated_existing = true;
                                        break;
                                    }
                                }
                            }
                        }
                        if updated_existing {
                            break;
                        }
                    }
                    if !updated_existing {
                        let target_idx = boards
                            .iter()
                            .position(|b| {
                                b.get("id").and_then(Value::as_str)
                                    == Some(active_board_id.as_str())
                            })
                            .unwrap_or(0);
                        if let Some(board) = boards.get_mut(target_idx)
                            && let Some(widgets) =
                                board.get_mut("widgets").and_then(Value::as_array_mut)
                        {
                            widgets.push(json!({
                                "id": tool.id,
                                "type": "web-tool",
                                "title": tool.title,
                                "size": "S",
                                "tone": tone,
                                "toolUrl": tool.url,
                                "toolIcon": icon,
                                "toolDesc": tool.description,
                                "pluginId": tool.id,
                                "profileId": 0,
                            }));
                        }
                    }
                    sync_state.mirrored_tool_ids.insert(tool.id.clone());
                }
            }
        }

        // 2. Mirror cloudBookmarks -> `WorkbenchState.cloud_bookmarks`
        wb.cloud_bookmarks.retain(|b| {
            !sync_state
                .cloud_bookmarks
                .get(&b.id)
                .is_some_and(|s| s.deleted)
        });
        let mut live_bms: Vec<&SyncedCloudBookmark> = sync_state
            .cloud_bookmarks
            .values()
            .filter(|b| !b.deleted)
            .collect();
        live_bms.sort_by_key(|b| std::cmp::Reverse(b.updated_at_ms));
        for bm in live_bms {
            if let Some(existing) = wb.cloud_bookmarks.iter_mut().find(|x| x.id == bm.id) {
                existing.title = bm.title.clone();
                existing.provider_id = bm.provider_id.clone();
                existing.provider_name = bm.provider_name.clone();
                existing.clean_url = bm.clean_url.clone();
                existing.extract_code = bm.extract_code.clone();
                existing.note = bm.note.clone();
            } else if wb.cloud_bookmarks.len() < MAX_SYNCED_BOOKMARKS {
                wb.cloud_bookmarks.push(CloudBookmark {
                    id: bm.id.clone(),
                    title: bm.title.clone(),
                    provider_id: bm.provider_id.clone(),
                    provider_name: bm.provider_name.clone(),
                    clean_url: bm.clean_url.clone(),
                    extract_code: bm.extract_code.clone(),
                    note: bm.note.clone(),
                    tags: Vec::new(),
                    profile_id: 0,
                    created_at: ((bm.updated_at_ms / 1000).max(1)) as u64,
                });
            }
            sync_state.mirrored_bookmark_ids.insert(bm.id.clone());
        }

        // 3. Mirror webTools -> `WorkbenchState.custom_plugins` (`kind == "web_tool"`)
        wb.custom_plugins.retain(|p| {
            if p.kind != "web_tool" {
                return true;
            }
            !sync_state.web_tools.get(&p.id).is_some_and(|t| t.deleted)
        });
        let mut live_tools: Vec<&SyncedWebTool> = sync_state
            .web_tools
            .values()
            .filter(|t| !t.deleted)
            .collect();
        live_tools.sort_by_key(|t| std::cmp::Reverse(t.updated_at_ms));
        for tool in live_tools {
            if let Some(existing) = wb.custom_plugins.iter_mut().find(|p| p.id == tool.id) {
                existing.name = tool.title.clone();
                existing.entry_url = tool.url.clone();
                existing.description = tool.description.clone();
                existing.icon = normalize_tool_icon(&tool.icon);
            } else if wb.custom_plugins.len() < 64 {
                wb.custom_plugins.push(WorkbenchPlugin {
                    id: tool.id.clone(),
                    name: tool.title.clone(),
                    version: "1.0.0".into(),
                    description: tool.description.clone(),
                    category: "tool".into(),
                    kind: "web_tool".into(),
                    icon: normalize_tool_icon(&tool.icon),
                    author: "跨端同步工具".into(),
                    permissions: vec!["隔离窗直开".into()],
                    entry_url: tool.url.clone(),
                    default_profile_id: 0,
                    manifest_dir: String::new(),
                    installed_at: ((tool.updated_at_ms / 1000).max(1)) as u64,
                });
            }
            sync_state.mirrored_tool_ids.insert(tool.id.clone());
        }
    }

    Ok(())
}

/// Executes a full bidirectional `workbench.sync` merge against `AppState`.
pub fn merge_workbench_sync(
    state: &AppState,
    incoming: WorkbenchSyncPayload,
) -> SyncResult<WorkbenchSyncResponse> {
    let mut wb = state.workbench.write().map_err(|_| "workbench lock")?;
    let (response, bytes) = plan_merge(&state.data_dir, &mut wb, incoming)?;
    atomic_write(&state.data_dir.join(WORKBENCH_SYNC_STATE_FILE), &bytes)?;
    drop(wb);
    state.persist_workbench()?;
    Ok(response)
}
pub(super) fn simulate_merge(
    state: &AppState,
    incoming: WorkbenchSyncPayload,
) -> SyncResult<WorkbenchSyncStats> {
    let mut wb = state
        .workbench
        .read()
        .map_err(|_| "workbench lock")?
        .clone();
    Ok(plan_merge(&state.data_dir, &mut wb, incoming)?.0.stats)
}
pub(super) fn plan_merge(
    root: &Path,
    wb: &mut WorkbenchState,
    incoming: WorkbenchSyncPayload,
) -> SyncResult<(WorkbenchSyncResponse, Vec<u8>)> {
    let mut sync_state = load_sync_state(root)?;
    snapshot_desktop_into_sync_state(wb, &mut sync_state);

    let ts_now = now_ms();
    let mut stats = WorkbenchSyncStats::default();

    // 1. Merge Memos (LWW + Tombstones + Conflict Copy Protection + Lossless Checklist Items)
    for raw in incoming.memos {
        let Some(id) = sanitize_id(&raw.id) else {
            continue;
        };
        let inc_ts = if raw.updated_at_ms > 0 {
            raw.updated_at_ms
        } else {
            ts_now
        };

        if raw.deleted {
            match sync_state.memos.get_mut(&id) {
                Some(existing) => {
                    if inc_ts >= existing.updated_at_ms
                        && (!existing.deleted || inc_ts > existing.updated_at_ms)
                    {
                        existing.deleted = true;
                        existing.updated_at_ms = inc_ts;
                        stats.memos_merged += 1;
                    }
                }
                None => {
                    sync_state.memos.insert(
                        id.clone(),
                        SyncedMemo {
                            id,
                            title: String::new(),
                            content: String::new(),
                            items: Vec::new(),
                            updated_at_ms: inc_ts,
                            deleted: true,
                        },
                    );
                    stats.memos_merged += 1;
                }
            }
            continue;
        }

        let clean_title = label(
            if raw.title.trim().is_empty() {
                "桌面便签"
            } else {
                raw.title.trim()
            },
            60,
            true,
        )
        .unwrap_or_else(|_| "桌面便签".to_owned());
        let clean_content = multiline_note(&raw.content, 8000).unwrap_or_else(|_| {
            raw.content
                .chars()
                .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                .take(8000)
                .collect()
        });
        let clean_items = sanitize_memo_items(raw.items);

        let inc_memo = SyncedMemo {
            id: id.clone(),
            title: clean_title,
            content: clean_content,
            items: clean_items,
            updated_at_ms: inc_ts,
            deleted: false,
        };

        match sync_state.memos.get(&id).cloned() {
            Some(local) if local.deleted => {
                // Tombstone anti-resurrection!
                if inc_ts > local.updated_at_ms {
                    sync_state.memos.insert(id, inc_memo);
                    stats.memos_merged += 1;
                }
            }
            Some(local) => {
                let both_have_body = memo_has_body(&local) && memo_has_body(&inc_memo);
                if both_have_body && memo_body_differs(&local, &inc_memo) {
                    // Conflict protection: keep newer under `id`, preserve older as `<title>（冲突副本）`!
                    let (winner, mut loser) = if inc_ts >= local.updated_at_ms {
                        (inc_memo, local)
                    } else {
                        (local, inc_memo)
                    };
                    sync_state.memos.insert(id, winner);

                    let conflict_title = make_conflict_memo_title(&loser.title);
                    let already_saved = sync_state.memos.values().any(|m| {
                        !m.deleted
                            && m.title == conflict_title
                            && m.content.trim() == loser.content.trim()
                            && m.items == loser.items
                    });
                    if !already_saved && sync_state.memos.len() < MAX_SYNCED_MEMOS {
                        loser.id = format!("memo-conflict-{}", uuid::Uuid::new_v4());
                        loser.title = conflict_title;
                        loser.updated_at_ms = ts_now;
                        loser.deleted = false;
                        sync_state.memos.insert(loser.id.clone(), loser);
                    }
                    stats.memos_merged += 1;
                } else if inc_ts > local.updated_at_ms
                    && (local.title != inc_memo.title || memo_body_differs(&local, &inc_memo))
                {
                    sync_state.memos.insert(id, inc_memo);
                    stats.memos_merged += 1;
                }
            }
            None => {
                if sync_state.memos.len() < MAX_SYNCED_MEMOS {
                    sync_state.memos.insert(id, inc_memo);
                    stats.memos_merged += 1;
                }
            }
        }
    }

    // 2. Merge CloudBookmarks (LWW + Tombstone Anti-Resurrection)
    for raw in incoming.cloud_bookmarks {
        let Some(id) = sanitize_id(&raw.id) else {
            continue;
        };
        let inc_ts = if raw.updated_at_ms > 0 {
            raw.updated_at_ms
        } else {
            ts_now
        };

        if raw.deleted {
            match sync_state.cloud_bookmarks.get_mut(&id) {
                Some(existing) => {
                    if inc_ts >= existing.updated_at_ms
                        && (!existing.deleted || inc_ts > existing.updated_at_ms)
                    {
                        existing.deleted = true;
                        existing.updated_at_ms = inc_ts;
                        stats.bookmarks_merged += 1;
                    }
                }
                None => {
                    sync_state.cloud_bookmarks.insert(
                        id.clone(),
                        SyncedCloudBookmark {
                            id,
                            updated_at_ms: inc_ts,
                            deleted: true,
                            ..Default::default()
                        },
                    );
                    stats.bookmarks_merged += 1;
                }
            }
            continue;
        }

        let clean_url = raw.clean_url.trim().to_owned();
        if !is_valid_bookmark_url(&clean_url) {
            continue;
        }
        let inc_bm = SyncedCloudBookmark {
            id: id.clone(),
            title: label(
                if raw.title.trim().is_empty() {
                    "网盘收藏"
                } else {
                    raw.title.trim()
                },
                80,
                true,
            )
            .unwrap_or_else(|_| "网盘收藏".to_owned()),
            provider_id: label(
                if raw.provider_id.trim().is_empty() {
                    "direct_http"
                } else {
                    raw.provider_id.trim()
                },
                32,
                true,
            )
            .unwrap_or_else(|_| "direct_http".to_owned()),
            provider_name: label(
                if raw.provider_name.trim().is_empty() {
                    "HTTP 直链"
                } else {
                    raw.provider_name.trim()
                },
                40,
                true,
            )
            .unwrap_or_else(|_| "HTTP 直链".to_owned()),
            clean_url,
            extract_code: label(raw.extract_code.trim(), 32, false).unwrap_or_default(),
            note: label(raw.note.trim(), 200, false).unwrap_or_default(),
            updated_at_ms: inc_ts,
            deleted: false,
        };

        match sync_state.cloud_bookmarks.get(&id) {
            Some(existing) if existing.deleted => {
                if inc_ts > existing.updated_at_ms {
                    sync_state.cloud_bookmarks.insert(id, inc_bm);
                    stats.bookmarks_merged += 1;
                }
            }
            Some(existing) => {
                if inc_ts > existing.updated_at_ms && existing != &inc_bm {
                    sync_state.cloud_bookmarks.insert(id, inc_bm);
                    stats.bookmarks_merged += 1;
                }
            }
            None => {
                if sync_state.cloud_bookmarks.len() < MAX_SYNCED_BOOKMARKS {
                    sync_state.cloud_bookmarks.insert(id, inc_bm);
                    stats.bookmarks_merged += 1;
                }
            }
        }
    }

    // 3. Merge WebTools (LWW + Tombstone Anti-Resurrection)
    for raw in incoming.web_tools {
        let Some(id) = sanitize_id(&raw.id) else {
            continue;
        };
        if id.to_ascii_lowercase().starts_with("builtin.") {
            continue;
        }
        let inc_ts = if raw.updated_at_ms > 0 {
            raw.updated_at_ms
        } else {
            ts_now
        };

        if raw.deleted {
            match sync_state.web_tools.get_mut(&id) {
                Some(existing) => {
                    if inc_ts >= existing.updated_at_ms
                        && (!existing.deleted || inc_ts > existing.updated_at_ms)
                    {
                        existing.deleted = true;
                        existing.updated_at_ms = inc_ts;
                        stats.tools_merged += 1;
                    }
                }
                None => {
                    sync_state.web_tools.insert(
                        id.clone(),
                        SyncedWebTool {
                            id,
                            updated_at_ms: inc_ts,
                            deleted: true,
                            ..Default::default()
                        },
                    );
                    stats.tools_merged += 1;
                }
            }
            continue;
        }

        let clean_url = raw.url.trim().to_owned();
        if !valid(&clean_url) {
            continue;
        }
        let accent_hex =
            if raw.accent_hex.trim().starts_with('#') && raw.accent_hex.trim().len() <= 9 {
                raw.accent_hex.trim().to_owned()
            } else {
                "#6366F1".to_owned()
            };
        let inc_tool = SyncedWebTool {
            id: id.clone(),
            title: label(
                if raw.title.trim().is_empty() {
                    "快捷工具"
                } else {
                    raw.title.trim()
                },
                48,
                true,
            )
            .unwrap_or_else(|_| "快捷工具".to_owned()),
            url: clean_url,
            description: label(raw.description.trim(), 160, false).unwrap_or_default(),
            accent_hex,
            icon: normalize_tool_icon(&raw.icon),
            updated_at_ms: inc_ts,
            deleted: false,
        };

        match sync_state.web_tools.get(&id) {
            Some(existing) if existing.deleted => {
                if inc_ts > existing.updated_at_ms {
                    sync_state.web_tools.insert(id, inc_tool);
                    stats.tools_merged += 1;
                }
            }
            Some(existing) => {
                if inc_ts > existing.updated_at_ms && existing != &inc_tool {
                    sync_state.web_tools.insert(id, inc_tool);
                    stats.tools_merged += 1;
                }
            }
            None => {
                if sync_state.web_tools.len() < MAX_SYNCED_WEB_TOOLS {
                    sync_state.web_tools.insert(id, inc_tool);
                    stats.tools_merged += 1;
                }
            }
        }
    }

    mirror_sync_state_to_desktop(wb, &mut sync_state)?;

    let merged = collect_sorted_payload(&sync_state);
    Ok((
        WorkbenchSyncResponse {
            server_now_ms: now_ms(),
            memos: merged.memos,
            cloud_bookmarks: merged.cloud_bookmarks,
            web_tools: merged.web_tools,
            stats,
        },
        serde_json::to_vec_pretty(&sync_state)?,
    ))
}

/// Seeds a sample sticky-note memo (with checklist), cloud bookmark, and web tool card
/// for Phase 2 joint verification (`live_luma_rpc_bridge --seed-workbench`).
pub fn seed_demo_workbench(state: &AppState) -> SyncResult<WorkbenchSyncResponse> {
    let ts_ms = now_ms();
    let sample = WorkbenchSyncPayload {
        memos: vec![SyncedMemo {
            id: "demo-memo-p2".into(),
            title: "Phase 2 联调便签".into(),
            content: "LumaBrowse v3.3.0 × PocketChat 工作台互通验证".into(),
            items: vec![
                SyncedMemoCheckItem {
                    id: "chk-1".into(),
                    text: "验证远程代下 + /lumapocket/blob/1 拉回".into(),
                    done: true,
                },
                SyncedMemoCheckItem {
                    id: "chk-2".into(),
                    text: "验证 Bento 便签与网盘收藏双向同步".into(),
                    done: false,
                },
            ],
            updated_at_ms: ts_ms,
            deleted: false,
        }],
        cloud_bookmarks: vec![SyncedCloudBookmark {
            id: "demo-cbm-p2".into(),
            title: "联调夸克资料库".into(),
            provider_id: "quark".into(),
            provider_name: "夸克网盘".into(),
            clean_url: "https://pan.quark.cn/s/lumapocketdemo".into(),
            extract_code: "p2ok".into(),
            note: "Phase 2 跨端同步示例收藏".into(),
            updated_at_ms: ts_ms,
            deleted: false,
        }],
        web_tools: vec![SyncedWebTool {
            id: "tool.demo-deepseek".into(),
            title: "DeepSeek 效率台".into(),
            url: "https://chat.deepseek.com/".into(),
            description: "跨端同步自定义工具卡片示例".into(),
            accent_hex: "#7C3AED".into(),
            icon: "sparkles".into(),
            updated_at_ms: ts_ms,
            deleted: false,
        }],
    };
    let _ = now(); // keep model::now import clean if needed
    merge_workbench_sync(state, sample)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state(tag: &str) -> (std::sync::Arc<AppState>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("luma-wbsync-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let state = AppState::init(dir.clone(), dir.clone()).unwrap();
        (state, dir)
    }

    #[test]
    fn workbench_sync_merges_memos_with_conflict_copy_checklist_preservation_and_tombstones()
    -> SyncResult<()> {
        let (state, dir) = test_state("memos");

        // 1. Seed desktop canvas sticky note with known id
        {
            let mut wb = state.workbench.write().unwrap();
            wb.canvas_layout = json!({
                "version": 1,
                "activeBoardId": "board-main",
                "boards": [{
                    "id": "board-main",
                    "name": "主桌面",
                    "wallpaper": "dots",
                    "widgets": [{
                        "id": "memo-shared-1",
                        "type": "sticky-note",
                        "title": "发版记录",
                        "size": "S",
                        "tone": "amber",
                        "noteContent": "桌面端原始内容：准备 v3.3.0"
                    }]
                }]
            });
        }
        state.persist_workbench()?;

        // 2. Phone syncs:
        //    - edits `memo-shared-1` with newer timestamp + different content -> conflict copy created!
        //    - adds `memo-checklist` with structured checklist items -> preserved lossless!
        //    - deletes `memo-tomb-1` at ts=5_000_000_000_000 -> tombstone stored!
        let phone_ts = now_ms() + 60_000;
        let resp1 = merge_workbench_sync(
            &state,
            WorkbenchSyncPayload {
                memos: vec![
                    SyncedMemo {
                        id: "memo-shared-1".into(),
                        title: "发版记录".into(),
                        content: "手机端最新修改：已接入 Iroh Blob".into(),
                        items: Vec::new(),
                        updated_at_ms: phone_ts,
                        deleted: false,
                    },
                    SyncedMemo {
                        id: "memo-checklist".into(),
                        title: "手机待办清单".into(),
                        content: "今日任务".into(),
                        items: vec![
                            SyncedMemoCheckItem {
                                id: "item-1".into(),
                                text: "测试断点续传".into(),
                                done: true,
                            },
                            SyncedMemoCheckItem {
                                id: "item-2".into(),
                                text: "检查防撞号剪贴板".into(),
                                done: false,
                            },
                        ],
                        updated_at_ms: phone_ts,
                        deleted: false,
                    },
                    SyncedMemo {
                        id: "memo-tomb-1".into(),
                        title: "".into(),
                        content: "".into(),
                        items: Vec::new(),
                        updated_at_ms: 5_000_000_000_000,
                        deleted: true,
                    },
                ],
                cloud_bookmarks: Vec::new(),
                web_tools: Vec::new(),
            },
        )?;

        assert_eq!(resp1.stats.memos_merged, 3);
        let winner = resp1
            .memos
            .iter()
            .find(|m| m.id == "memo-shared-1")
            .expect("winner memo");
        assert_eq!(winner.content, "手机端最新修改：已接入 Iroh Blob");

        let conflict = resp1
            .memos
            .iter()
            .find(|m| m.title.contains(CONFLICT_SUFFIX))
            .expect("conflict copy must preserve older desktop text");
        assert_eq!(conflict.content, "桌面端原始内容：准备 v3.3.0");

        let chk = resp1
            .memos
            .iter()
            .find(|m| m.id == "memo-checklist")
            .expect("checklist memo");
        assert_eq!(chk.items.len(), 2);
        assert!(chk.items[0].done);
        assert_eq!(chk.items[1].text, "检查防撞号剪贴板");

        // Verify canvas_layout has mirrored all 3 live memos (winner, conflict copy, checklist)!
        {
            let wb = state.workbench.read().unwrap();
            let widgets = wb.canvas_layout["boards"][0]["widgets"]
                .as_array()
                .expect("widgets array");
            assert!(widgets.iter().any(|w| {
                w["id"] == "memo-checklist"
                    && w["noteContent"]
                        .as_str()
                        .unwrap_or("")
                        .contains("☑ 测试断点续传")
            }));
            assert!(
                widgets
                    .iter()
                    .any(|w| w["title"].as_str().unwrap_or("").contains(CONFLICT_SUFFIX))
            );
        }

        // 3. Second sync: stale resurrection of `memo-tomb-1` MUST be blocked, AND checklist `items`
        //    must survive roundtrip 100% lossless!
        let resp2 = merge_workbench_sync(
            &state,
            WorkbenchSyncPayload {
                memos: vec![SyncedMemo {
                    id: "memo-tomb-1".into(),
                    title: "想复活的旧便签".into(),
                    content: "不应复活".into(),
                    items: Vec::new(),
                    updated_at_ms: 4_000_000_000_000,
                    deleted: false,
                }],
                cloud_bookmarks: Vec::new(),
                web_tools: Vec::new(),
            },
        )?;
        assert_eq!(resp2.stats.memos_merged, 0);
        let tomb = resp2
            .memos
            .iter()
            .find(|m| m.id == "memo-tomb-1")
            .expect("tombstone present");
        assert!(tomb.deleted, "stale memo MUST NOT resurrect tombstone");

        let chk_after = resp2
            .memos
            .iter()
            .find(|m| m.id == "memo-checklist")
            .expect("checklist still present");
        assert_eq!(chk_after.items.len(), 2);
        assert_eq!(chk_after.items[0].text, "测试断点续传");
        assert_eq!(chk_after.items[1].text, "检查防撞号剪贴板");

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn workbench_sync_merges_cloud_bookmarks_and_web_tools_with_tombstone_anti_resurrection()
    -> SyncResult<()> {
        let (state, dir) = test_state("bm-tools");
        let t1 = 1_800_000_000_000_i64;
        let t2 = 1_900_000_000_000_i64;

        let resp1 = merge_workbench_sync(
            &state,
            WorkbenchSyncPayload {
                memos: Vec::new(),
                cloud_bookmarks: vec![SyncedCloudBookmark {
                    id: "cbm-1".into(),
                    title: "AI 数据集".into(),
                    provider_id: "baidu".into(),
                    provider_name: "百度网盘".into(),
                    clean_url: "https://pan.baidu.com/s/1demo".into(),
                    extract_code: "abcd".into(),
                    note: "v1".into(),
                    updated_at_ms: t1,
                    deleted: false,
                }],
                web_tools: vec![SyncedWebTool {
                    id: "tool.notion".into(),
                    title: "Notion 工作台".into(),
                    url: "https://www.notion.so/".into(),
                    description: "文档协作".into(),
                    accent_hex: "#2563EB".into(),
                    icon: "globe".into(),
                    updated_at_ms: t1,
                    deleted: false,
                }],
            },
        )?;
        assert_eq!(resp1.stats.bookmarks_merged, 1);
        assert_eq!(resp1.stats.tools_merged, 1);

        {
            let wb = state.workbench.read().unwrap();
            assert!(wb.cloud_bookmarks.iter().any(|b| b.id == "cbm-1"));
            assert!(wb.custom_plugins.iter().any(|p| p.id == "tool.notion"));
        }

        // Delete both at t2 -> removed from WorkbenchState & tombstoned
        let resp2 = merge_workbench_sync(
            &state,
            WorkbenchSyncPayload {
                memos: Vec::new(),
                cloud_bookmarks: vec![SyncedCloudBookmark {
                    id: "cbm-1".into(),
                    updated_at_ms: t2,
                    deleted: true,
                    ..Default::default()
                }],
                web_tools: vec![SyncedWebTool {
                    id: "tool.notion".into(),
                    updated_at_ms: t2,
                    deleted: true,
                    ..Default::default()
                }],
            },
        )?;
        assert_eq!(resp2.stats.bookmarks_merged, 1);
        assert_eq!(resp2.stats.tools_merged, 1);
        {
            let wb = state.workbench.read().unwrap();
            assert!(!wb.cloud_bookmarks.iter().any(|b| b.id == "cbm-1"));
            assert!(!wb.custom_plugins.iter().any(|p| p.id == "tool.notion"));
        }

        // Stale update at t1 MUST NOT resurrect deleted bookmark or web tool!
        let resp3 = merge_workbench_sync(
            &state,
            WorkbenchSyncPayload {
                memos: Vec::new(),
                cloud_bookmarks: vec![SyncedCloudBookmark {
                    id: "cbm-1".into(),
                    title: "复活测试".into(),
                    provider_id: "baidu".into(),
                    provider_name: "百度网盘".into(),
                    clean_url: "https://pan.baidu.com/s/1demo".into(),
                    extract_code: "abcd".into(),
                    note: "stale".into(),
                    updated_at_ms: t1,
                    deleted: false,
                }],
                web_tools: vec![SyncedWebTool {
                    id: "tool.notion".into(),
                    title: "复活工具".into(),
                    url: "https://www.notion.so/".into(),
                    description: "stale".into(),
                    accent_hex: "#2563EB".into(),
                    icon: "globe".into(),
                    updated_at_ms: t1,
                    deleted: false,
                }],
            },
        )?;
        assert_eq!(resp3.stats.bookmarks_merged, 0);
        assert_eq!(resp3.stats.tools_merged, 0);
        {
            let wb = state.workbench.read().unwrap();
            assert!(!wb.cloud_bookmarks.iter().any(|b| b.id == "cbm-1"));
            assert!(!wb.custom_plugins.iter().any(|p| p.id == "tool.notion"));
        }

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
