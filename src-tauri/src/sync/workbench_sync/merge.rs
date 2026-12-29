use super::mirror::mirror_sync_state_to_desktop;
use super::normalize::{
    is_valid_bookmark_url, make_conflict_memo_title, memo_body_differs, memo_has_body,
    normalize_tool_icon, sanitize_id, sanitize_memo_items,
};
use super::snapshot::{collect_sorted_payload, snapshot_desktop_into_sync_state};
use super::storage::load_sync_state;
use super::types::{
    MAX_SYNCED_BOOKMARKS, MAX_SYNCED_MEMOS, MAX_SYNCED_WEB_TOOLS, SyncedCloudBookmark, SyncedMemo,
    SyncedMemoCheckItem, SyncedWebTool, WORKBENCH_SYNC_STATE_FILE, WorkbenchSyncPayload,
    WorkbenchSyncResponse, WorkbenchSyncStats,
};
use crate::core::context::AppState;
use crate::core::model::{label, multiline_note, now, now_ms};
use crate::core::storage::atomic_write;
use crate::network::address::valid;
use crate::plugins::registry::WorkbenchState;
use crate::sync::node::SyncResult;
use std::path::Path;

/// Executes a full bidirectional `workbench.sync` merge against `AppState`.
pub fn merge_workbench_sync(
    state: &AppState,
    incoming: WorkbenchSyncPayload,
) -> SyncResult<WorkbenchSyncResponse> {
    let writer = state.board_writer.reserve();
    let board = state.workbench.reserve();
    let mut wb = state
        .workbench
        .read()
        .map_err(|_| "workbench lock")?
        .clone();
    let (response, bytes) = plan_merge(&state.data_dir, &mut wb, incoming)?;
    atomic_write(&state.data_dir.join(WORKBENCH_SYNC_STATE_FILE), &bytes)?;
    *board.write() = wb;
    drop((board, writer));
    state.persist_workbench()?;
    Ok(response)
}
pub(in crate::sync) fn simulate_merge(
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
pub(in crate::sync) fn plan_merge(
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
