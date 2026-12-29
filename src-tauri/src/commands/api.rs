use crate::browser::win32_layout;
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{context::AppState, state::ControlApiStatus};
use serde_json::json;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn get_control_api_status(state: State<'_, Arc<AppState>>) -> ControlApiStatus {
    state.control_api_status()
}

#[tauri::command]
pub async fn set_control_api_enabled(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
    port: Option<u16>,
) -> Result<ControlApiStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let res = state
            .start_or_stop_control_api(Some(app.clone()), enabled, port)
            .map_err(err)?;
        state.emit_state_changed(Some(&app), "control_api");
        Ok(res)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn rotate_control_api_token(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ControlApiStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let res = state.rotate_control_api_token(Some(&app)).map_err(err)?;
        state.emit_state_changed(Some(&app), "rotate_token");
        Ok(res)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn copy_control_api_token(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let token = state.library.read().or_recover().prefs.api_token.clone();
        if token.is_empty() {
            return Err("尚未生成本地 API Token，请先启用本地控制 API".into());
        }
        win32_layout::set_sensitive_clipboard(&token).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn get_mcp_config_snippet(state: State<'_, Arc<AppState>>) -> String {
    let lumactl = state.exe_dir.join("lumactl.exe");
    let snippet = json!({
        "mcpServers": {
            "lumabrowse": {
                "command": lumactl.display().to_string(),
                "args": ["mcp"]
            }
        }
    });
    serde_json::to_string_pretty(&snippet).unwrap_or_default()
}
