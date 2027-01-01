use crate::browser::win32_layout;
use crate::core::context::AppState;
use crate::manager_memory::webview_memory;
use std::sync::{Arc, atomic::Ordering};
use tauri::{
    Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

pub(super) fn setup_system_tray(app: &tauri::App, state: Arc<AppState>) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "tray_show", "显示主控台", true, None::<&str>)?;
    let arrange_item = MenuItem::with_id(
        app,
        "tray_arrange",
        "平铺排列所有运行窗口",
        true,
        None::<&str>,
    )?;
    let close_all_item = MenuItem::with_id(
        app,
        "tray_close_all",
        "安全关闭所有隔离窗口",
        true,
        None::<&str>,
    )?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "彻底退出", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&show_item, &arrange_item, &close_all_item, &sep, &quit_item],
    )?;

    let mut tray_builder = TrayIconBuilder::with_id("luma-main-tray")
        .tooltip("lulu浏览器 — 本地多窗口指纹浏览器")
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon().cloned() {
        tray_builder = tray_builder.icon(icon);
    }

    let state_menu = state.clone();
    tray_builder
        .on_menu_event(move |app_handle, event| match event.id().as_ref() {
            "tray_show" => {
                if let Some(win) = app_handle.get_webview_window("main") {
                    webview_memory(&win, false);
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "tray_arrange" => {
                let ids = state_menu.running_ids();
                let pids: Vec<u32> = state_menu
                    .running_views()
                    .into_iter()
                    .filter(|s| ids.contains(&s.profile_id))
                    .map(|s| s.pid)
                    .collect();
                if !pids.is_empty() {
                    let _ = win32_layout::arrange_process_windows(&pids, "grid");
                }
            }
            "tray_close_all" => {
                let state = state_menu.clone();
                let handle = app_handle.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    state.close_all_profiles(Some(&handle))
                });
            }
            "tray_quit" if !state_menu.force_quit.swap(true, Ordering::SeqCst) => {
                let state = state_menu.clone();
                let handle = app_handle.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    state.shutdown_all();
                    handle.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && let Some(win) = tray.app_handle().get_webview_window("main")
            {
                webview_memory(&win, false);
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        })
        .build(app)?;
    Ok(())
}
