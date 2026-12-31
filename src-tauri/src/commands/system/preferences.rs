//! Read and persist user preferences and apply window appearance changes.

use crate::browser::win32_layout;
use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    model::{KEEP_PROXY_SENTINEL, Preferences},
};
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn get_prefs(state: State<'_, Arc<AppState>>) -> Value {
    state.library.read().or_recover().prefs.masked()
}

#[tauri::command]
pub async fn save_prefs(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mut prefs: Preferences,
) -> Result<Value, String> {
    {
        let mut lib = state.library.write().or_recover();
        // Preserve secrets that never round-trip through DOM
        prefs.api_token = lib.prefs.api_token.clone();
        // The API command owns these fields. A delayed theme or layout save
        // must not silently re-enable a listener on the next app launch.
        prefs.api_enabled = lib.prefs.api_enabled;
        prefs.api_port = lib.prefs.api_port;
        if prefs.quick.proxy == KEEP_PROXY_SENTINEL {
            prefs.quick.proxy = lib.prefs.quick.proxy.clone();
        }
        prefs.check().map_err(err)?;
        let freeze_changed = lib.prefs.auto_freeze_idle_tabs != prefs.auto_freeze_idle_tabs
            || lib.prefs.auto_freeze_idle_mins != prefs.auto_freeze_idle_mins;
        let kernel_schedule_changed = lib.prefs.kernel_auto_check_updates
            != prefs.kernel_auto_check_updates
            || lib.prefs.kernel_update_interval_hours != prefs.kernel_update_interval_hours;
        // A form opened before a maintenance cycle may have a stale timestamp.
        prefs.last_kernel_check_at = lib.prefs.last_kernel_check_at;
        let scheduling_changed = freeze_changed
            || lib.prefs.auto_hibernate_enabled != prefs.auto_hibernate_enabled
            || lib.prefs.browser_performance_mode != prefs.browser_performance_mode;
        let changed = lib.prefs.engine_paths != prefs.engine_paths
            || lib.prefs.active_kernels != prefs.active_kernels;
        lib.prefs = prefs;
        if freeze_changed {
            state.reset_idle_tab_timers();
        }
        if kernel_schedule_changed {
            state.kernel_schedule_changed.notify_one();
        }
        if scheduling_changed {
            state.wake_telemetry();
        }
        if changed {
            state.invalidate_engine_cache();
        }
    }
    state.persist_preferences().await.map_err(err)?;
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        let (theme, reduce_transparency) = {
            let lib = state.library.read().or_recover();
            (lib.prefs.theme.clone(), lib.prefs.reduce_transparency)
        };
        win32_layout::apply_window_appearance(hwnd.0 as isize, &theme, reduce_transparency);
    }
    state.emit_state_changed(Some(&app), "save_prefs");
    Ok(state.library.read().or_recover().prefs.masked())
}

#[tauri::command]
pub async fn window_set_theme(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    theme: String,
) -> Result<(), String> {
    if !matches!(theme.as_str(), "light" | "dark" | "warm" | "system") {
        return Err("无效的主题设置".into());
    }
    let reduce_transparency = {
        let mut lib = state.library.write().or_recover();
        lib.prefs.theme = theme.clone();
        lib.prefs.reduce_transparency
    };
    state.persist_preferences().await.map_err(err)?;
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        win32_layout::apply_window_appearance(hwnd.0 as isize, &theme, reduce_transparency);
    }
    state.emit_state_changed(Some(&app), "theme");
    Ok(())
}

#[tauri::command]
pub async fn set_window_appearance(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    theme: String,
    reduce_transparency: bool,
) -> Result<(), String> {
    if !matches!(theme.as_str(), "light" | "dark" | "warm" | "system") {
        return Err("无效的主题设置".into());
    }
    {
        let mut lib = state.library.write().or_recover();
        lib.prefs.theme = theme.clone();
        lib.prefs.reduce_transparency = reduce_transparency;
    }
    state.persist_preferences().await.map_err(err)?;
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        win32_layout::apply_window_appearance(hwnd.0 as isize, &theme, reduce_transparency);
    }
    state.emit_state_changed(Some(&app), "appearance");
    Ok(())
}
