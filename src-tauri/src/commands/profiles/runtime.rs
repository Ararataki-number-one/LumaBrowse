use crate::browser::engines::LaunchMode;
use crate::browser::memory::MemoryTelemetrySnapshot;
use crate::browser::page_automation::PageBackend;
use crate::browser::screencast::{PageScreenshot, ScreencastInput, ScreencastSessionInfo};
use crate::browser::{cdp, screencast, win32_layout};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::state::WindowRectView;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn open_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
    mode: Option<LaunchMode>,
    urls: Option<Vec<String>>,
) -> Result<crate::core::state::RunningSessionView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .open_profile_with_mode(Some(&app), id, mode.unwrap_or(LaunchMode::Visible), urls)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn switch_profile_mode(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
    mode: LaunchMode,
) -> Result<crate::core::state::RunningSessionView, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.switch_profile_mode(Some(&app), id, mode))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}

#[tauri::command]
pub async fn freeze_profile_background_tabs(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    keep_target_id: Option<String>,
) -> Result<cdp::FreezeTabsReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .freeze_inactive_profile_tabs(Some(&app), profile_id, keep_target_id.as_deref())
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn get_memory_telemetry(
    state: State<'_, Arc<AppState>>,
    force_refresh: Option<bool>,
) -> Result<MemoryTelemetrySnapshot, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.memory_snapshot(force_refresh.unwrap_or(false)))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn start_profile_screencast(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: Option<String>,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: Option<u8>,
) -> Result<ScreencastSessionInfo, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        match st.resolve_page_backend(profile_id) {
            Ok(PageBackend::Cdp(port)) => st.screencasts.start(
                profile_id,
                port,
                target_id.as_deref(),
                max_width.unwrap_or(1280),
                max_height.unwrap_or(800),
                quality.unwrap_or(72),
                app,
            ),
            Ok(PageBackend::WebDriver { port, session_id }) => st.screencasts.start_webdriver(
                profile_id,
                port,
                session_id,
                target_id.as_deref(),
                max_width.unwrap_or(1280),
                max_height.unwrap_or(800),
                app,
            ),
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub fn stop_profile_screencast(state: State<'_, Arc<AppState>>, profile_id: u32) -> bool {
    state.screencasts.stop(profile_id)
}

#[tauri::command]
pub async fn send_screencast_input(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    input: ScreencastInput,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.screencasts.send_input(profile_id, input).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn capture_profile_screenshot(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: Option<String>,
) -> Result<PageScreenshot, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        match st.resolve_page_backend(profile_id) {
            Ok(PageBackend::Cdp(port)) => {
                screencast::capture_screenshot(profile_id, port, target_id.as_deref(), 78)
            }
            Ok(PageBackend::WebDriver { port, session_id }) => {
                screencast::capture_webdriver_screenshot(
                    profile_id,
                    port,
                    &session_id,
                    target_id.as_deref(),
                )
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn close_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.close_profile(Some(&app), id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn close_all_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.close_all_profiles(Some(&app)))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn focus_profile(state: State<'_, Arc<AppState>>, id: u32) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let pid = state.sessions.lock().or_recover().get(&id).map(|s| s.pid);
        pid.is_some_and(win32_layout::focus_process_window)
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn list_running_window_rects(
    state: State<'_, Arc<AppState>>,
    ids: Option<Vec<u32>>,
) -> Result<Vec<WindowRectView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.running_window_rects(ids.as_deref()))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn arrange_windows(
    state: State<'_, Arc<AppState>>,
    mode: String,
    ids: Option<Vec<u32>>,
    project: Option<String>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let target_ids: Vec<u32> = if let Some(list) = ids {
            list
        } else if let Some(proj) = project {
            let lib = state.library.read().or_recover();
            lib.profiles
                .iter()
                .filter(|p| !p.archived && p.config.group == proj)
                .map(|p| p.id)
                .collect()
        } else {
            state.running_ids().into_iter().collect()
        };
        let sessions = state.sessions.lock().or_recover();
        let pids: Vec<u32> = target_ids
            .into_iter()
            .filter_map(|id| sessions.get(&id).map(|s| s.pid))
            .collect();
        drop(sessions);
        win32_layout::arrange_process_windows(&pids, &mode)
    })
    .await
    .map_err(err)
}
