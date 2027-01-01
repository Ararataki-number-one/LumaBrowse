use crate::browser::page_automation;
use crate::browser::page_automation::{
    ClickArgs, EvalArgs, OpenUrlArgs, ReadDomArgs, RecoverArgs, SnapshotArgs, TypeArgs, WaitArgs,
    WaitIdleArgs,
};
use crate::commands::err;
use crate::core::context::AppState;
use serde_json::Value;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn page_snapshot(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: Option<SnapshotArgs>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        page_automation::snapshot(
            &st.resolve_page_backend(profile_id)?,
            &args.unwrap_or_default(),
        )
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn page_wait_idle(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: Option<WaitIdleArgs>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        page_automation::wait_idle(
            &st.resolve_page_backend(profile_id)?,
            &args.unwrap_or_default(),
        )
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn page_diagnostics(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.page_diagnostics(profile_id))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn recover_profile_page(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    url: Option<String>,
    target_id: Option<String>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.recover_page(profile_id, &RecoverArgs { url, target_id })
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn page_open_url(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: OpenUrlArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::open_url(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_read_dom(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: Option<ReadDomArgs>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    let parsed = args.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::read_dom(&backend, &parsed)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_click(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: ClickArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::click(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_type(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: TypeArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::type_text(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_wait(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: WaitArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::wait_for(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_eval_js(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: EvalArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage(profile_id);
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::eval_js(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}
