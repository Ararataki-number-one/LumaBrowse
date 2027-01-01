use crate::browser::win32_layout;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::manager_memory::{webview_memory, webview_memory_target_only};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{Emitter, Manager, WindowEvent};
pub(super) fn handle(win: &tauri::Window, event: &WindowEvent, last_maximized_events: &AtomicBool) {
    if win.label() != "main" {
        return;
    }
    let Some(state_for_exit) = win.try_state::<Arc<AppState>>() else {
        return;
    };
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            if !win32_layout::background_test_mode()
                && !state_for_exit.force_quit.load(Ordering::SeqCst)
            {
                let close_behavior = state_for_exit
                    .library
                    .read()
                    .or_recover()
                    .prefs
                    .close_behavior
                    .clone();
                let running_count = state_for_exit.running_ids().len();
                if close_behavior == "tray" {
                    api.prevent_close();
                    if win.hide().is_ok()
                        && let Some(web) = win.get_webview_window("main")
                    {
                        webview_memory(&web, true);
                    }
                } else if close_behavior == "ask" && running_count > 0 {
                    api.prevent_close();
                    let _ = win.emit(
                        "close-requested-guard",
                        serde_json::json!({ "runningCount": running_count }),
                    );
                }
            }
        }
        WindowEvent::Destroyed => {
            if state_for_exit.keep_profiles_on_exit.load(Ordering::SeqCst) {
                state_for_exit.shutdown_manager_keep_profiles();
            } else {
                state_for_exit.shutdown_all();
            }
        }
        WindowEvent::Focused(focused) => {
            state_for_exit
                .manager_focused
                .store(*focused, Ordering::Release);
            state_for_exit.wake_browser_workers();
            let epoch = state_for_exit
                .focus_epoch
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1);
            if *focused {
                if let Some(web) = win.get_webview_window("main") {
                    webview_memory_target_only(&web, false);
                }
            } else if !win32_layout::background_test_mode() {
                let st_idle = Arc::downgrade(state_for_exit.inner());
                let app_idle = win.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    if let Some(st_idle) = st_idle.upgrade()
                        && st_idle.focus_epoch.load(Ordering::Acquire) == epoch
                        && !st_idle.manager_focused.load(Ordering::Acquire)
                        && !st_idle.force_quit.load(Ordering::Acquire)
                        && let Some(web) = app_idle.get_webview_window("main")
                    {
                        // Use Microsoft's gentle LOW memory target only (no K32EmptyWorkingSet)
                        // so clicking back into the Manager has 0 page-fault stutter!
                        webview_memory_target_only(&web, true);
                    }
                });
            }
        }
        WindowEvent::Resized(_) => {
            let hidden = win.is_minimized().unwrap_or(false);
            if let Some(web) = win.get_webview_window("main") {
                webview_memory(&web, hidden);
            }
            if let Ok(hwnd) = win.hwnd() {
                let now_max = win32_layout::is_maximized(hwnd.0 as isize);
                let prev = last_maximized_events.swap(now_max, Ordering::SeqCst);
                if prev != now_max {
                    let _ = win.emit(
                        "window-maximized-changed",
                        serde_json::json!({ "maximized": now_max }),
                    );
                }
            }
        }
        _ => {}
    }
}
