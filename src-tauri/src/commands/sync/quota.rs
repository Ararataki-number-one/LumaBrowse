//! AI quota operations and local setup guide commands.

use crate::commands::err;
use crate::core::context::AppState;
use serde_json::Value;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn ai_copy_guide(state: State<'_, Arc<AppState>>, kind: String) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        crate::sync::ai_quota::copy_guide(&state, &kind).map_err(str::to_owned)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn ai_quota_command(
    state: State<'_, Arc<AppState>>,
    input: Value,
) -> Result<Value, String> {
    crate::sync::ai_quota::command(state.inner().clone(), input, true)
        .await
        .map_err(str::to_owned)
}
