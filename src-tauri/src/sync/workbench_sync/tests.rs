use super::merge::merge_workbench_sync;
use super::types::{
    CONFLICT_SUFFIX, SyncedCloudBookmark, SyncedMemo, SyncedMemoCheckItem, SyncedWebTool,
    WorkbenchSyncPayload,
};
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::sync::node::SyncResult;
use serde_json::json;
use std::fs;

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
