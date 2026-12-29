use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::BookmarkItem;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn list_profile_bookmarks(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Vec<BookmarkItem>, String> {
    let lib = state.library.read().or_recover();
    let p = lib.get(profile_id).map_err(err)?;
    Ok(p.bookmarks_list())
}

#[tauri::command]
pub async fn save_profile_bookmarks(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    items: Vec<BookmarkItem>,
) -> Result<Vec<BookmarkItem>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let updated = {
            let mut lib = state.library.write().or_recover();
            let p = lib.get_mut(profile_id).map_err(err)?;
            p.set_bookmarks(items).map_err(err)?;
            p.bookmarks_list()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_profile_bookmarks");
        Ok(updated)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn batch_apply_bookmarks(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_ids: Vec<u32>,
    items: Vec<BookmarkItem>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if profile_ids.is_empty() || items.is_empty() {
            return Err("请选择至少一个目标窗口并填写至少一条有效书签".into());
        }
        let mut updated_profiles = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            let ids: std::collections::HashSet<_> = profile_ids.iter().copied().collect();
            for p in &mut lib.profiles {
                if ids.contains(&p.id) {
                    p.merge_bookmarks(&items).map_err(err)?;
                    updated_profiles += 1;
                }
            }
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "batch_apply_bookmarks");
        state.log_activity(
            Some(&app),
            "success",
            format!(
                "已向 {updated_profiles} 个窗口批量下发 {} 条书签",
                items.len()
            ),
            "下次启动 Chromium 自动无损合并至原生书签栏",
        );
        Ok(updated_profiles)
    })
    .await
    .map_err(err)?
}
