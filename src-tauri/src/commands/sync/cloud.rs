//! Cloud configuration, connectivity, snapshot transfer and restore commands.

use super::events::emit_sync_changed;
use crate::commands::err;
use crate::core::context::AppState;
use crate::sync::cloud_sync::{self, Action, CloudInput};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn cloud_sync_get_config(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || cloud_sync::get(&state).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn cloud_sync_save_config(
    state: State<'_, Arc<AppState>>,
    input: CloudInput,
) -> Result<Value, String> {
    cloud_sync::save(&state, input).await.map_err(err)
}

#[tauri::command]
pub async fn cloud_sync_test_connection(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    cloud_sync::run(state.inner().clone(), Action::Test)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn cloud_sync_push_now(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    cloud_sync::run(state.inner().clone(), Action::Push)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn cloud_sync_preview_pull(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    cloud_sync::run(state.inner().clone(), Action::Preview)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn cloud_sync_pull_commit(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    selected_uuids: Vec<String>,
    include_workbench: bool,
) -> Result<Value, String> {
    let v = cloud_sync::run(
        state.inner().clone(),
        Action::Restore(selected_uuids, include_workbench),
    )
    .await
    .map_err(err)?;
    if v["status"] != "Committed" && v["status"] != "Partial" {
        return Ok(v);
    }
    state.emit_state_changed(Some(&app), "cloud_restore");
    emit_sync_changed(&app, "cloud_restore");
    let _ = app.emit("sync-workbench-updated", json!({"stats":v["workbench"]}));
    Ok(v)
}
