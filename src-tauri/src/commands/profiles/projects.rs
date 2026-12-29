use crate::browser::win32_layout;
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::ProfileConfig;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn save_template(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
    config: ProfileConfig,
) -> Result<Vec<ProfileConfig>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let tpl = config.template(&name).map_err(err)?;
        let list = {
            let mut lib = state.library.write().or_recover();
            lib.templates.retain(|t| t.name != tpl.name);
            lib.templates.push(tpl);
            lib.templates.iter().map(|t| t.masked()).collect()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_template");
        Ok(list)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_template(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<Vec<ProfileConfig>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let list = {
            let mut lib = state.library.write().or_recover();
            lib.templates.retain(|t| t.name != name);
            lib.templates.iter().map(|t| t.masked()).collect()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_template");
        Ok(list)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn save_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .save_project(&name)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn rename_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    old_name: String,
    new_name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .rename_project(&old_name, &new_name)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "rename_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.library.write().or_recover().delete_project(&name);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn toggle_favorite_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        {
            let mut lib = state.library.write().or_recover();
            if lib.prefs.favorite_projects.iter().any(|g| g == &name) {
                lib.prefs.favorite_projects.retain(|g| g != &name);
            } else {
                lib.prefs.favorite_projects.push(name);
            }
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "favorite_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn set_project_layout(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
    layout: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if !matches!(layout.as_str(), "grid" | "cascade" | "split" | "free") {
            return Err("无效的排列方式".into());
        }
        {
            let mut lib = state.library.write().or_recover();
            lib.prefs.project_layouts.insert(name, layout);
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "project_layout");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn open_project_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<Vec<u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let (ids, layout) = {
            let lib = state.library.read().or_recover();
            let ids: Vec<u32> = lib
                .profiles
                .iter()
                .filter(|p| !p.archived && p.config.group == name)
                .map(|p| p.id)
                .collect();
            let layout = lib
                .prefs
                .project_layouts
                .get(&name)
                .cloned()
                .unwrap_or_else(|| "grid".into());
            (ids, layout)
        };
        let mut opened = Vec::new();
        for id in ids {
            if state.open_profile(Some(&app), id).is_ok() {
                opened.push(id);
            }
        }
        if layout != "free" && !opened.is_empty() {
            let pids: Vec<u32> = {
                let sessions = state.sessions.lock().or_recover();
                opened
                    .iter()
                    .filter_map(|id| sessions.get(id).map(|s| s.pid))
                    .collect()
            };
            win32_layout::wait_for_process_windows(&pids, 5000);
            win32_layout::arrange_process_windows(&pids, &layout);
        }
        Ok(opened)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn close_project_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let running = state.running_ids();
        let ids: Vec<u32> = {
            let lib = state.library.read().or_recover();
            lib.profiles
                .iter()
                .filter(|p| !p.archived && p.config.group == name && running.contains(&p.id))
                .map(|p| p.id)
                .collect()
        };
        let mut closed = 0usize;
        for id in ids {
            if state.close_profile(Some(&app), id).is_ok() {
                closed += 1;
            }
        }
        Ok(closed)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn save_tag(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    old_name: String,
    new_name: String,
    color: u8,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .update_tag(&old_name, &new_name, color)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_tag");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_tag(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .update_tag(&name, "", 0)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_tag");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn dismiss_recovery(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        *state.recovery.lock().or_recover() = None;
        state.replace_live_recovery_snapshot().map_err(err)?;
        state.emit_state_changed(Some(&app), "dismiss_recovery");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn restore_recovery_session(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let rec = state.recovery.lock().or_recover().take();
        state.replace_live_recovery_snapshot().map_err(err)?;
        let mut opened = Vec::new();
        if let Some(session) = rec {
            for win in session.windows {
                let urls = if win.tabs.is_empty() {
                    None
                } else {
                    Some(win.tabs)
                };
                if state
                    .open_profile_with_urls(Some(&app), win.id, urls)
                    .is_ok()
                {
                    opened.push(win.id);
                }
            }
        }
        state.emit_state_changed(Some(&app), "restore_recovery");
        Ok(opened)
    })
    .await
    .map_err(err)?
}
