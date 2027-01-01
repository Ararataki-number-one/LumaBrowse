use crate::browser::cdp::CdpTarget;
use crate::browser::page_automation::PageBackend;
use crate::browser::{cdp, webdriver, win32_layout};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::network::address::valid;
use std::sync::Arc;
use tauri::State;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningTabItem {
    pub profile_id: u32,
    pub profile_name: String,
    pub serial: String,
    pub target_id: String,
    pub title: String,
    pub url: String,
}

#[tauri::command]
pub async fn list_all_running_tabs(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<RunningTabItem>, String> {
    use futures_util::{StreamExt, stream};
    let sessions: Vec<_> = state
        .sessions
        .lock()
        .or_recover()
        .values()
        .filter_map(|s| Some((s.profile_id, s.cdp_port?, s.clone())))
        .collect();
    let targets: Vec<_> = {
        let lib = state.library.read().or_recover();
        let index: std::collections::HashMap<_, _> = lib
            .profiles
            .iter()
            .filter(|p| !p.archived && p.trashed == 0)
            .map(|p| (p.id, &p.config.name))
            .collect();
        sessions
            .into_iter()
            .filter_map(|(id, port, s)| Some((id, (*index.get(&id)?).clone(), port, s)))
            .collect()
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(1800);
    let all = stream::iter(targets)
        .map(|(profile_id, name, port, s)| async move {
            let pages = cdp::bounded_tabs(port, std::time::Duration::from_millis(380), deadline)
                .await
                .unwrap_or_else(|| s.tabs.lock().or_recover().clone());
            pages
                .into_iter()
                .filter(|t| cdp::is_user_visible_tab_url(&t.url))
                .map(|t| RunningTabItem {
                    profile_id,
                    profile_name: name.clone(),
                    serial: format!("LB-{profile_id:03}"),
                    target_id: t.id,
                    title: t.title,
                    url: t.url,
                })
                .collect::<Vec<_>>()
        })
        .buffered(8)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .flatten()
        .collect();
    Ok(all)
}

#[tauri::command]
pub async fn list_profile_tabs(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Vec<CdpTarget>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::list_page_targets(port).map_err(err),
            PageBackend::WebDriver { port, session_id } => {
                webdriver::list_tabs(port, &session_id, std::time::Duration::from_secs(3))
                    .map_err(err)
            }
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn create_profile_tab(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    url: String,
) -> Result<CdpTarget, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = state.ai_activity.engage(profile_id);
        if url != "about:blank" && !valid(&url) {
            return Err("网址需以 http:// 或 https:// 开头".into());
        }
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::create_tab(port, &url).map_err(err),
            PageBackend::WebDriver { port, session_id } => {
                webdriver::new_tab(port, &session_id, &url).map_err(err)
            }
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn activate_profile_tab(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = state.ai_activity.engage(profile_id);
        let session = state
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口未运行")?;
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => {
                cdp::activate_tab(port, &target_id).map_err(err)?;
                state.tab_activated(&session, &target_id);
            }
            PageBackend::WebDriver { port, session_id } => {
                webdriver::switch_window(port, &session_id, &target_id).map_err(err)?
            }
        }
        if !win32_layout::background_test_mode() {
            let _ = win32_layout::focus_process_window(session.pid);
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn close_profile_tab(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _active = state.ai_activity.engage(profile_id);
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::close_tab(port, &target_id).map_err(err),
            PageBackend::WebDriver { port, session_id } => {
                webdriver::close_tab(port, &session_id, &target_id).map_err(err)
            }
        }
    })
    .await
    .map_err(err)?
}
