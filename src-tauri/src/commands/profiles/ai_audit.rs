use crate::browser::ai_activity::AiProfileSummary;
use crate::browser::env_audit::{EnvironmentAuditReport, GeoAlignReport};
use crate::commands::err;
use crate::core::context::AppState;
use crate::core::model::{NetworkRulesConfig, ProfileConfig};
use crate::network::proxy_bridge::NetworkLogEntry;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn audit_profile_environment(
    state: State<'_, Arc<AppState>>,
    profile_id: Option<u32>,
    config: Option<ProfileConfig>,
    run_live_check: Option<bool>,
) -> Result<EnvironmentAuditReport, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.audit_profile_environment(profile_id, config, run_live_check.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn align_profile_to_proxy_geo(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    probe_if_missing: Option<bool>,
) -> Result<GeoAlignReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .align_profile_to_proxy_geo(Some(&app), profile_id, probe_if_missing.unwrap_or(false))
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn fix_profile_environment(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<EnvironmentAuditReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .fix_profile_environment(Some(&app), profile_id)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn update_profile_network_rules(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    rules: NetworkRulesConfig,
) -> Result<NetworkRulesConfig, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .update_profile_network_rules(Some(&app), profile_id, rules)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn get_profile_network_logs(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Vec<NetworkLogEntry> {
    state.profile_network_logs(profile_id)
}

#[tauri::command]
pub fn clear_profile_network_logs(state: State<'_, Arc<AppState>>, profile_id: u32) -> bool {
    state.clear_profile_network_logs(profile_id)
}

#[tauri::command]
pub async fn get_ai_activity_overview(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<AiProfileSummary>, String> {
    Ok(state.ai_overview())
}

#[tauri::command]
pub async fn get_profile_ai_timeline(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<AiProfileSummary, String> {
    state
        .ai_activity
        .summary(profile_id, 40)
        .ok_or_else(|| "窗口未运行".into())
}

#[tauri::command]
pub async fn set_profile_human_takeover(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    active: bool,
    duration_secs: Option<u64>,
    reason: Option<String>,
) -> Result<AiProfileSummary, String> {
    state
        .ai_activity
        .set_takeover(profile_id, active, duration_secs, reason.as_deref())
        .ok_or_else(|| "窗口未运行".into())
}
