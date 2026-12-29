use super::normalize::{
    is_valid_bookmark_url, normalize_tool_icon, render_memo_to_note_content, sanitize_id,
    tone_to_accent_hex,
};
use super::storage::{load_sync_state, save_sync_state};
use super::types::{
    SyncedCloudBookmark, SyncedMemo, SyncedWebTool, WorkbenchSyncPayload, WorkbenchSyncState,
};
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::network::address::valid;
use crate::plugins::registry::WorkbenchState;
use crate::sync::node::SyncResult;
use serde_json::Value;
use std::collections::HashSet;

/// Captures local desktop edits, additions, and deletions from `WorkbenchState` into `sync_state`.
pub(super) fn snapshot_desktop_into_sync_state(
    wb: &WorkbenchState,
    sync_state: &mut WorkbenchSyncState,
) {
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
    let _writer = state.board_writer.reserve();
    let wb = state
        .workbench
        .read()
        .map_err(|_| "workbench lock")?
        .clone();
    let mut sync_state = load_sync_state(&state.data_dir)?;
    snapshot_desktop_into_sync_state(&wb, &mut sync_state);
    save_sync_state(&state.data_dir, &sync_state)?;
    Ok(collect_sorted_payload(&sync_state))
}

pub(super) fn collect_sorted_payload(sync_state: &WorkbenchSyncState) -> WorkbenchSyncPayload {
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
