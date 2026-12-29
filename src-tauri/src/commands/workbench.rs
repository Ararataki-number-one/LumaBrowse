//! Tauri IPC commands for the Personal Workbench Plugin Center (`工作台`),
//! Video Downloader (`视频下载`), Cloud Drive Downloader (`网盘下载`), and Unified Transfer Queue.
use crate::browser::{cdp, win32_layout};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::network::address::valid;
use crate::plugins::{
    cloud_drive::{self, CloudWorkspaceDef, DirectLinkProbe, ParsedCloudLink},
    media_engine::{self, MediaDownloadInput, MediaEngineStatus, ParsedMediaInfo},
    registry::{self, CloudBookmark, CustomWebPluginInput, TransferRecord, WorkbenchPluginView},
    transfers::{self, DirectDownloadInput},
};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path, sync::Arc};
use tauri::{AppHandle, State};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchOverview {
    pub plugins: Vec<WorkbenchPluginView>,
    pub download_dir: String,
    pub cloud_workspaces: Vec<CloudWorkspaceDef>,
    pub cloud_bookmarks: Vec<CloudBookmark>,
    pub cloud_drive_profiles: BTreeMap<String, u32>,
    pub transfers: Vec<TransferRecord>,
    pub media_engine: MediaEngineStatus,
    pub canvas_layout: serde_json::Value,
}

#[tauri::command]
pub async fn get_workbench_state(
    state: State<'_, Arc<AppState>>,
) -> Result<WorkbenchOverview, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let installing = state.ytdlp_install_cancel.lock().or_recover().is_some();
        let (plugins, dl_dir, bookmarks, drive_profiles, transfers, canvas_layout) = {
            let wb = state.workbench.read().or_recover();
            (
                wb.plugin_views(),
                wb.effective_download_dir(&state.data_dir),
                wb.cloud_bookmarks.clone(),
                wb.cloud_drive_profiles.clone(),
                wb.transfer_history.clone(),
                wb.canvas_layout.clone(),
            )
        };
        let media_engine = media_engine::detect_media_engine(&state.data_dir, &dl_dir, installing);
        WorkbenchOverview {
            plugins,
            download_dir: dl_dir.display().to_string(),
            cloud_workspaces: cloud_drive::builtin_cloud_workspaces(),
            cloud_bookmarks: bookmarks,
            cloud_drive_profiles: drive_profiles,
            transfers,
            media_engine,
            canvas_layout,
        }
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn save_workbench_canvas_layout(
    state: State<'_, Arc<AppState>>,
    layout: serde_json::Value,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let serialized = serde_json::to_vec(&layout).map_err(err)?;
        if serialized.len() > 512 * 1024 {
            return Err("工作台画布布局数据超过 512 KB 上限".into());
        }
        {
            let mut wb = state.workbench.write().or_recover();
            wb.canvas_layout = layout;
        }
        state.persist_workbench().map_err(err)?;
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn set_workbench_plugin_enabled(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    plugin_id: String,
    enabled: bool,
) -> Result<Vec<WorkbenchPluginView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let views = {
            let mut wb = state.workbench.write().or_recover();
            wb.set_enabled(&plugin_id, enabled).map_err(err)?;
            wb.plugin_views()
        };
        state.persist_workbench().map_err(err)?;
        state.emit_state_changed(Some(&app), "workbench_plugins");
        Ok(views)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn set_workbench_plugin_pinned(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    plugin_id: String,
    pinned: bool,
) -> Result<Vec<WorkbenchPluginView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let views = {
            let mut wb = state.workbench.write().or_recover();
            wb.set_pinned(&plugin_id, pinned).map_err(err)?;
            wb.plugin_views()
        };
        state.persist_workbench().map_err(err)?;
        state.emit_state_changed(Some(&app), "workbench_plugins");
        Ok(views)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn save_custom_workbench_plugin(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input: CustomWebPluginInput,
) -> Result<WorkbenchPluginView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let want_pin = input.pin_to_sidebar;
        let plugin = registry::build_custom_web_plugin(input).map_err(err)?;
        let id = plugin.id.clone();
        let name = plugin.name.clone();
        let view = {
            let mut wb = state.workbench.write().or_recover();
            wb.upsert_custom_plugin(plugin).map_err(err)?;
            if let Some(pin) = want_pin {
                let _ = wb.set_pinned(&id, pin);
            }
            wb.plugin_views()
                .into_iter()
                .find(|v| v.plugin.id == id)
                .ok_or_else(|| "保存工作台卡片失败".to_owned())?
        };
        state.persist_workbench().map_err(err)?;
        state.log_activity(
            Some(&app),
            "success",
            format!("已保存工作台卡片「{name}」"),
            "",
        );
        state.emit_state_changed(Some(&app), "workbench_plugins");
        Ok(view)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_local_workbench_plugin(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    folder_path: String,
) -> Result<WorkbenchPluginView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let trimmed = folder_path.trim();
        if trimmed.is_empty() {
            return Err("请选择包含 luma-plugin.json 的本地插件目录或清单文件".into());
        }
        let plugin = registry::load_local_plugin_manifest(Path::new(trimmed)).map_err(err)?;
        let id = plugin.id.clone();
        let name = plugin.name.clone();
        let view = {
            let mut wb = state.workbench.write().or_recover();
            wb.upsert_custom_plugin(plugin).map_err(err)?;
            wb.plugin_views()
                .into_iter()
                .find(|v| v.plugin.id == id)
                .ok_or_else(|| "导入本地插件失败".to_owned())?
        };
        state.persist_workbench().map_err(err)?;
        state.log_activity(
            Some(&app),
            "success",
            format!("已导入本地工作台插件「{name}」"),
            id,
        );
        state.emit_state_changed(Some(&app), "workbench_plugins");
        Ok(view)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn remove_workbench_plugin(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    plugin_id: String,
) -> Result<Vec<WorkbenchPluginView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let views = {
            let mut wb = state.workbench.write().or_recover();
            wb.remove_custom_plugin(&plugin_id).map_err(err)?;
            wb.plugin_views()
        };
        state.persist_workbench().map_err(err)?;
        state.log_activity(Some(&app), "info", "已移除自定义工作台插件", plugin_id);
        state.emit_state_changed(Some(&app), "workbench_plugins");
        Ok(views)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn set_workbench_download_dir(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    dir: String,
) -> Result<String, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let trimmed = dir.trim();
        if trimmed.chars().any(char::is_control) {
            return Err("下载目录路径包含非法控制字符".into());
        }
        let effective = {
            let mut wb = state.workbench.write().or_recover();
            wb.download_dir = trimmed.to_owned();
            wb.effective_download_dir(&state.data_dir)
        };
        std::fs::create_dir_all(&effective).map_err(err)?;
        state.persist_workbench().map_err(err)?;
        state.emit_state_changed(Some(&app), "workbench_download_dir");
        Ok(effective.display().to_string())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn open_workbench_plugin_url(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    url: String,
    profile_id: u32,
    copy_code: Option<String>,
) -> Result<u32, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let clean_url = url.trim();
        if !valid(clean_url) {
            return Err("仅支持打开合法的 http:// 或 https:// 网址".into());
        }
        if let Some(code) = copy_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let _ = win32_layout::set_sensitive_clipboard(code);
        }

        let target_profile_id = if profile_id > 0 {
            profile_id
        } else {
            let lib = state.library.read().or_recover();
            lib.profiles
                .iter()
                .find(|p| !p.archived && p.trashed == 0)
                .map(|p| p.id)
                .ok_or_else(|| "当前没有可用的隔离浏览器窗口，请先创建一个窗口".to_owned())?
        };

        let running_cdp = {
            let sessions = state.sessions.lock().or_recover();
            sessions
                .get(&target_profile_id)
                .map(|s| (s.cdp_port, s.pid))
        };
        if let Some((Some(port), pid)) = running_cdp {
            let _ = cdp::create_tab(port, clean_url).map_err(err)?;
            if !win32_layout::background_test_mode() {
                win32_layout::focus_process_window(pid);
            }
            return Ok(target_profile_id);
        }

        state
            .open_profile_with_urls(
                Some(&app),
                target_profile_id,
                Some(vec![clean_url.to_owned()]),
            )
            .map_err(err)?;
        Ok(target_profile_id)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn detect_media_engine(
    state: State<'_, Arc<AppState>>,
) -> Result<MediaEngineStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let installing = state.ytdlp_install_cancel.lock().or_recover().is_some();
        let dl_dir = state
            .workbench
            .read()
            .or_recover()
            .effective_download_dir(&state.data_dir);
        media_engine::detect_media_engine(&state.data_dir, &dl_dir, installing)
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn install_or_update_yt_dlp(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<MediaEngineStatus, String> {
    let emitter = crate::commands::sync::tauri_sync_emitter(app);
    media_engine::install_or_update_yt_dlp(Some(emitter), state.inner().clone(), None)
        .await
        .map_err(err)
}

#[tauri::command]
pub fn cancel_yt_dlp_install(state: State<'_, Arc<AppState>>) -> bool {
    media_engine::cancel_yt_dlp_install(&state)
}

#[tauri::command]
pub async fn parse_media_url(
    state: State<'_, Arc<AppState>>,
    url: String,
    profile_id: u32,
) -> Result<ParsedMediaInfo, String> {
    media_engine::parse_media_url(&state, &url, profile_id)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn start_media_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input: MediaDownloadInput,
) -> Result<TransferRecord, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let emitter = crate::commands::sync::tauri_sync_emitter(app);
        transfers::enqueue_media_download(Some(emitter), state, input).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn parse_cloud_links(raw_text: String) -> Vec<ParsedCloudLink> {
    cloud_drive::parse_cloud_share_text(&raw_text)
}

#[tauri::command]
pub async fn probe_cloud_direct_link(
    state: State<'_, Arc<AppState>>,
    url: String,
    profile_id: u32,
) -> Result<DirectLinkProbe, String> {
    cloud_drive::probe_direct_link(&state, &url, profile_id)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn save_cloud_bookmark(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    bookmark: CloudBookmark,
) -> Result<CloudBookmark, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let saved = {
            let mut wb = state.workbench.write().or_recover();
            wb.save_bookmark(bookmark).map_err(err)?
        };
        state.persist_workbench().map_err(err)?;
        state.emit_state_changed(Some(&app), "workbench_bookmarks");
        Ok(saved)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_cloud_bookmark(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<Vec<CloudBookmark>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let list = {
            let mut wb = state.workbench.write().or_recover();
            wb.delete_bookmark(&id);
            wb.cloud_bookmarks.clone()
        };
        state.persist_workbench().map_err(err)?;
        state.emit_state_changed(Some(&app), "workbench_bookmarks");
        Ok(list)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn set_cloud_drive_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    profile_id: u32,
) -> Result<BTreeMap<String, u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let clean_provider = provider_id.trim().to_ascii_lowercase();
        if clean_provider.is_empty() || clean_provider.len() > 32 {
            return Err("无效的网盘标识".into());
        }
        let map = {
            let mut wb = state.workbench.write().or_recover();
            if profile_id == 0 {
                wb.cloud_drive_profiles.remove(&clean_provider);
            } else {
                wb.cloud_drive_profiles.insert(clean_provider, profile_id);
            }
            wb.cloud_drive_profiles.clone()
        };
        state.persist_workbench().map_err(err)?;
        state.emit_state_changed(Some(&app), "workbench_drive_profiles");
        Ok(map)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn start_direct_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input: DirectDownloadInput,
) -> Result<TransferRecord, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let emitter = crate::commands::sync::tauri_sync_emitter(app);
        transfers::enqueue_direct_download(Some(emitter), state, input).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn list_transfers(state: State<'_, Arc<AppState>>) -> Vec<TransferRecord> {
    transfers::list_transfers(&state)
}

#[tauri::command]
pub async fn cancel_transfer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let emitter = crate::commands::sync::tauri_sync_emitter(app);
        transfers::cancel_transfer(Some(&emitter), &state, &id)
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn retry_transfer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<TransferRecord, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let emitter = crate::commands::sync::tauri_sync_emitter(app);
        transfers::retry_transfer(Some(emitter), state, &id).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn remove_transfer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let ok = transfers::remove_transfer(&state, &id);
        if ok {
            state.emit_state_changed(Some(&app), "workbench_transfers");
        }
        ok
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn clear_finished_transfers(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let removed = transfers::clear_finished_transfers(&state);
        if removed > 0 {
            state.emit_state_changed(Some(&app), "workbench_transfers");
        }
        removed
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn open_transfer_location(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || transfers::open_transfer_location(&state, &id).map_err(err))
        .await
        .map_err(err)?
}
