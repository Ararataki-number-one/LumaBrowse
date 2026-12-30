//! Window lifecycle, idle suspension and native shell interactions.

use crate::browser::win32_layout;
use crate::commands::err;
use crate::core::{RecoverLock, context::AppState};
use std::sync::{Arc, atomic::Ordering};
use tauri::{AppHandle, Emitter, Manager, State};

/// Only the idle manager may sleep. Recheck native state to close the race
/// with restore and profile launch. Showing the controller resumes it.
#[tauri::command]
pub fn window_suspend_idle(app: AppHandle, state: State<'_, Arc<AppState>>) {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::ICoreWebView2_3, TrySuspendCompletedHandler,
    };
    use windows::core::Interface;
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    if (win.is_visible().unwrap_or(true) && !win.is_minimized().unwrap_or(false))
        || !state.sessions.lock().or_recover().is_empty()
        || !state.opening_profiles.lock().or_recover().is_empty()
        || state.sync.current_node().is_some()
    {
        return;
    }
    let Some(ticket) = crate::manager_memory::hidden_ticket() else {
        return;
    };
    let owner = Arc::downgrade(state.inner());
    let _ = win.with_webview(move |view| {
        let Some(state) = owner.upgrade() else { return };
        if crate::manager_memory::hidden_ticket() != Some(ticket)
            || !state.manager_hidden.load(Ordering::Acquire)
            || state.force_quit.load(Ordering::Acquire)
            || !state.sessions.lock().or_recover().is_empty()
            || !state.opening_profiles.lock().or_recover().is_empty()
            || state.sync.current_node().is_some()
        {
            return;
        }
        // SAFETY: with_webview keeps the controller alive on its owning COM thread.
        // The checked interface and completion handler live through TrySuspend.
        unsafe {
            if let Ok(core) = view.controller().CoreWebView2()
                && let Ok(core) = core.cast::<ICoreWebView2_3>()
            {
                let done = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                let _ = core.TrySuspend(&done);
            }
        }
    });
}

#[tauri::command]
pub fn window_minimize(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        win32_layout::minimize_window(hwnd.0 as isize);
        if win.is_minimized().unwrap_or(false) {
            crate::manager_memory::webview_memory(&win, true);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn window_toggle_maximize(app: AppHandle) -> Result<bool, String> {
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        let maximized = win32_layout::toggle_maximize_window(hwnd.0 as isize);
        let _ = app.emit(
            "window-maximized-changed",
            serde_json::json!({ "maximized": maximized }),
        );
        return Ok(maximized);
    }
    Ok(false)
}

#[tauri::command]
pub async fn window_close(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.force_quit.store(true, Ordering::SeqCst);
        state.shutdown_all();
        if win32_layout::background_test_mode() {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.close();
            }
        } else {
            app.exit(0);
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn window_hide_to_tray(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<bool, String> {
    if !win32_layout::background_test_mode()
        && let Some(win) = app.get_webview_window("main")
    {
        win.hide().map_err(err)?;
        crate::manager_memory::webview_memory(&win, true);
    }
    let running = state.running_ids().len();
    state.log_activity(
        Some(&app),
        "info",
        "主控台已最小化至系统托盘",
        format!("当前 {running} 个隔离浏览器窗口继续在后台运行"),
    );
    Ok(true)
}

#[tauri::command]
pub fn window_start_dragging(app: AppHandle) -> Result<(), String> {
    if win32_layout::background_test_mode() {
        return Ok(());
    }
    if let Some(win) = app.get_webview_window("main") {
        win.start_dragging().map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn window_is_maximized(app: AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .is_some_and(|h| win32_layout::is_maximized(h.0 as isize))
}

#[tauri::command]
pub async fn copy_to_clipboard(text: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || win32_layout::set_clipboard_text(&text).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn open_data_dir(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if win32_layout::background_test_mode() {
            return Ok(());
        }
        std::process::Command::new("explorer.exe")
            .arg(&state.data_dir)
            .spawn()
            .map_err(err)?;
        Ok(())
    })
    .await
    .map_err(err)?
}
