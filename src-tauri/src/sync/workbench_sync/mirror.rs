use super::normalize::{
    accent_hex_to_tone, ensure_canvas_layout_object, normalize_tool_icon,
    render_memo_to_note_content,
};
use super::types::{
    MAX_SYNCED_BOOKMARKS, SyncedCloudBookmark, SyncedMemo, SyncedWebTool, WorkbenchSyncState,
};
use crate::plugins::registry::{CloudBookmark, WorkbenchPlugin, WorkbenchState};
use crate::sync::node::SyncResult;
use serde_json::{Value, json};

/// Mirrors merged `WorkbenchSyncState` back into `AppState.workbench` (`canvas_layout`,
/// `cloud_bookmarks`, `custom_plugins`) and persists both state files atomically.
pub(super) fn mirror_sync_state_to_desktop(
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
