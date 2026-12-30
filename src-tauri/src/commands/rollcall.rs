//! Tauri IPC commands for evening roll-call check-in.

use crate::core::context::AppState;
use crate::rollcall::model::{
    ActionResult, RollCallConfigPatch, RollCallStatusSnapshot, SmsSendResponse, SsoStartResponse,
    normalize_actual_location,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn rollcall_get_status(
    state: State<'_, Arc<AppState>>,
) -> Result<RollCallStatusSnapshot, String> {
    Ok(state.rollcall.status_snapshot())
}

#[tauri::command]
pub fn rollcall_update_config(
    state: State<'_, Arc<AppState>>,
    patch: RollCallConfigPatch,
) -> Result<RollCallStatusSnapshot, String> {
    state.rollcall.update_config(patch)
}

#[tauri::command]
pub async fn rollcall_sso_start(
    state: State<'_, Arc<AppState>>,
    username: Option<String>,
    password: Option<String>,
    save_credentials: Option<bool>,
) -> Result<SsoStartResponse, String> {
    state
        .rollcall
        .start_sso(username, password, save_credentials.unwrap_or(true))
        .await
}

#[tauri::command]
pub async fn rollcall_sms_send(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<SmsSendResponse, String> {
    state.rollcall.send_sms_code(&session_id).await
}

#[tauri::command]
pub async fn rollcall_sms_verify(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    code: String,
) -> Result<SsoStartResponse, String> {
    state.rollcall.verify_sms_code(&session_id, &code).await
}

#[tauri::command]
pub async fn rollcall_cookie_exchange(
    state: State<'_, Arc<AppState>>,
    cookie: Option<String>,
    save_cookie: Option<bool>,
) -> Result<SsoStartResponse, String> {
    state
        .rollcall
        .exchange_cookie(cookie, save_cookie.unwrap_or(true))
        .await
}

#[tauri::command]
pub async fn rollcall_probe(state: State<'_, Arc<AppState>>) -> Result<ActionResult, String> {
    state.rollcall.run_now("probe", true, false).await
}

#[tauri::command]
pub async fn rollcall_run_now(
    state: State<'_, Arc<AppState>>,
    force: Option<bool>,
) -> Result<ActionResult, String> {
    state
        .rollcall
        .run_now("manual", false, force.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn rollcall_test_notify(state: State<'_, Arc<AppState>>) -> Result<ActionResult, String> {
    state.rollcall.test_notify().await
}

#[tauri::command]
pub fn rollcall_import_fzu_dir(
    state: State<'_, Arc<AppState>>,
    dir_path: String,
) -> Result<RollCallStatusSnapshot, String> {
    let trimmed = dir_path.trim();
    if trimmed.is_empty() {
        return Err("目录路径不能为空".into());
    }
    state.rollcall.import_fzu_dir(&PathBuf::from(trimmed))
}

#[tauri::command]
pub fn rollcall_normalize_address(raw: String) -> String {
    normalize_actual_location(&raw)
}
