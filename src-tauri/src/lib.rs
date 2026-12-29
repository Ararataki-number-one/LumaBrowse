#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
// Linking the real session watcher pulls in comctl32!TaskDialogIndirect via
// Tauri. The GNU lib test executable needs the same v6 manifest as the app.
#[cfg(all(test, windows, target_env = "gnu"))]
#[link(name = "resource", kind = "static", modifiers = "-bundle")]
unsafe extern "C" {}

pub mod accounts;
pub mod automation;
pub mod browser;
pub mod commands;
pub mod core;
pub mod extensions;
pub mod network;
pub mod plugins;
pub mod sync;
pub mod updater;

use crate::browser::win32_layout;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{
    Emitter, Manager, WindowEvent,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

// WebView2 may reclaim caches while the manager is minimized or in
// the tray. Older runtimes simply keep their default memory policy.
pub(crate) fn webview_memory(window: &tauri::WebviewWindow, background: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL, ICoreWebView2_19,
    };
    use windows::core::Interface;
    // Only the single manager WebView uses this policy. A resize while
    // already visible must not issue another COM call.
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if HIDDEN.swap(background, Ordering::Relaxed) == background {
        return;
    }
    // Native iconification is authoritative even if an attached debugger
    // keeps the page lifecycle visible.
    if let Some(state) = window.try_state::<Arc<AppState>>() {
        state.set_manager_hidden(background);
    }
    let _ = window.emit("manager-background", background);
    let _ = window.with_webview(move |view| {
        // SAFETY: Tauri runs the closure on the controller's owning thread.
        unsafe {
            // WM_SIZE alone does not update WebView2 visibility in Wry.
            // Hiding the controller pauses rendering and fires visibilitychange
            // before the renderer decides if it is safe to sleep.
            let _ = view.controller().SetIsVisible(!background);
            if let Ok(core) = view.controller().CoreWebView2()
                && let Ok(core) = core.cast::<ICoreWebView2_19>()
            {
                let _ = core.SetMemoryUsageTargetLevel(if background { LOW } else { NORMAL });
            }
        }
    });
    if background && !win32_layout::background_test_mode() {
        let _ = std::thread::Builder::new()
            .name("mgr-bg-trim".into())
            .spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(600));
                let _ = browser::memory::trim_manager_working_set();
            });
    }
}

/// Adjusts only WebView2 memory target level without toggling controller visibility so an
/// unfocused Manager window sitting behind a browser shrinks cleanly without white-flashing.
pub(crate) fn webview_memory_target_only(window: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL, ICoreWebView2_19,
    };
    use windows::core::Interface;
    let _ = window.with_webview(move |view| {
        // SAFETY: Tauri runs the closure on the controller's owning thread.
        unsafe {
            if let Ok(core) = view.controller().CoreWebView2()
                && let Ok(core) = core.cast::<ICoreWebView2_19>()
            {
                let _ = core.SetMemoryUsageTargetLevel(if low { LOW } else { NORMAL });
            }
        }
    });
}

fn setup_system_tray(app: &tauri::App, state: Arc<AppState>) -> tauri::Result<()> {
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
                let _ = state_menu.close_all_profiles(Some(app_handle));
            }
            "tray_quit" => {
                state_menu.force_quit.store(true, Ordering::SeqCst);
                state_menu.shutdown_all();
                app_handle.exit(0);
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

fn resolve_data_dir() -> Result<PathBuf, StartupError> {
    if let Some(custom) = std::env::var_os("LUMA_DATA_DIR").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(custom));
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(StartupError::DataDirectory)?;
    Ok(base.join("LumaBrowse-v2"))
}

fn resolve_exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug, PartialEq)]
pub enum StartupError {
    DataDirectory,
    DatabaseBusy,
    DatabaseRecovery,
    State,
    Tauri,
}
impl StartupError {
    fn hint(&self) -> &'static str {
        match self {
            Self::DataDirectory => "数据目录不可用，请检查权限和剩余空间后重试。",
            Self::DatabaseBusy => "本地数据库正在使用，请关闭其他实例后重试。",
            Self::DatabaseRecovery => {
                "本地数据库需要恢复。请先备份数据目录，再从可用备份恢复。请勿删除原库。"
            }
            Self::State => "无法读取本地状态或内置预设。请检查当前 Windows 账户并保留原始数据。",
            Self::Tauri => "应用初始化失败，请检查 WebView2 运行环境后重试。",
        }
    }
}
fn initialize(data: PathBuf, exe: PathBuf) -> Result<Arc<AppState>, StartupError> {
    std::fs::create_dir_all(&data).map_err(|_| StartupError::DataDirectory)?;
    if !browser::fingerprint::valid_presets() {
        return Err(StartupError::State);
    }
    AppState::init(data, exe).map_err(|e| {
        if let Some(err) = e.downcast_ref::<redb::DatabaseError>() {
            return if matches!(err, redb::DatabaseError::DatabaseAlreadyOpen) {
                StartupError::DatabaseBusy
            } else {
                StartupError::DatabaseRecovery
            };
        }
        if e.is::<std::io::Error>() {
            StartupError::DataDirectory
        } else if e.is::<core::storage::NeedsRecovery>() {
            StartupError::DatabaseRecovery
        } else {
            StartupError::State
        }
    })
}
pub fn run() {
    if let Err(error) = try_run() {
        report_startup_error(error);
    }
}
fn report_startup_error(error: StartupError) {
    let hint = error.hint();
    if std::env::var_os("LUMA_TEST_BACKGROUND").is_none() {
        use windows::{
            Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
            core::{HSTRING, w},
        };
        // SAFETY: strings live through this synchronous Windows dialog.
        unsafe {
            MessageBoxW(None, &HSTRING::from(hint), w!("lulu浏览器"), MB_ICONERROR);
        }
    }
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{hint}");
}
pub fn try_run() -> Result<(), StartupError> {
    let start = std::time::Instant::now();
    let entry = std::time::SystemTime::now();
    let data_dir = resolve_data_dir()?;
    std::fs::create_dir_all(&data_dir).map_err(|_| StartupError::DataDirectory)?;
    let webview_dir = data_dir.join("manager_webview");
    let exe_dir = resolve_exe_dir();
    let updated_from = updater::parse_updated_from_arg(std::env::args());
    let open_profile_on_boot = browser::desktop_shortcut::parse_open_profile_arg(std::env::args());
    // Single-instance IPC relay: if LumaBrowse is already running on this data_dir, forward
    // `--open-profile <id>` (from a desktop shortcut) or main-window wake request and exit 0.
    if browser::desktop_shortcut::try_forward_to_running_instance(&data_dir, open_profile_on_boot) {
        return Ok(());
    }
    // Open redb and discover engines in parallel with the hidden WebView2
    // controller. Both have to succeed before showing or handling user input.
    let loading = std::thread::Builder::new()
        .name("app-state".into())
        .spawn(move || {
            let state = initialize(data_dir, exe_dir)?;
            if let Some(old_ver) = updated_from {
                state.updater.set_just_updated_from(Some(old_ver));
            }
            Ok((state, start.elapsed().as_micros()))
        })
        .map_err(|_| StartupError::State)?;
    let last_maximized = Arc::new(AtomicBool::new(false));
    let last_maximized_setup = last_maximized.clone();
    let last_maximized_events = last_maximized.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let bg = win32_layout::background_test_mode();
            let mut builder = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("lulu浏览器")
            .inner_size(1380.0, 860.0)
            .min_inner_size(860.0, 620.0)
            .decorations(false)
            .transparent(true)
            .resizable(true)
            .visible(false)
            .initialization_script(include_str!("bootstrap.js"))
            .data_directory(webview_dir);

            // Keep Manager WebView2 silky 60/120Hz (full D3D11 hardware compositing on low-power iGPU)
            // while stripping Edge 159's heavy SkiaGraphite / Dawn D3D12 / Vulkan / background bloat.
            // Never pass --disable-gpu here: software rasterizing a HiDPI transparent Mica window causes UI stutter!
            let lean_webview_args = "--force_low_power_gpu --use-angle=d3d11 --renderer-process-limit=1 --disable-background-networking --disable-sync --disable-component-update --disable-domain-reliability --disable-breakpad --disk-cache-size=33554432 --media-cache-size=16777216 --disable-features=SkiaGraphite,Vulkan,UseVulkan,WebGPUService,msSmartScreenProtection,msEdgeMouseGesture,msEdgeSidebarV2,OptimizationHints,OptimizationGuideModelDownloading,MediaRouter,DialMediaRouteProvider,SpareRendererForSitePerProcess,Translate";
            if bg {
                let mut extra_args = format!(
                    "{lean_webview_args} --disable-backgrounding-occluded-windows --disable-renderer-backgrounding"
                );
                if let Some(port) = std::env::var("LUMA_TEST_CDP_PORT")
                    .ok()
                    .and_then(|s| s.trim().parse::<u16>().ok())
                    .filter(|&p| p > 0)
                {
                    extra_args.push_str(&format!(" --remote-debugging-port={port}"));
                }
                builder = builder
                    .additional_browser_args(&extra_args)
                    .focused(false)
                    .focusable(false)
                    .skip_taskbar(true)
                    .position(
                        win32_layout::OFFSCREEN as f64,
                        win32_layout::OFFSCREEN as f64,
                    );
            } else {
                builder = builder
                    .additional_browser_args(lean_webview_args)
                    .center();
            }

            let before = start.elapsed().as_micros();
            let window = builder.build();
            let built = start.elapsed().as_micros();
            let loaded = loading.join().unwrap_or(Err(StartupError::State));
            let (state_for_setup, init, win) = match (loaded, window) {
                (Ok((state, init)), Ok(win)) => (state, init, win),
                (state, _) => {
                    report_startup_error(state.err().unwrap_or(StartupError::Tauri));
                    app.handle().exit(1);
                    return Ok(());
                }
            };
            app.manage(state_for_setup.clone());
            let activity_handle = app.handle().clone();
            let activity_state = Arc::downgrade(&state_for_setup);
            state_for_setup.ai_activity.on_change(move |profile_id| {
                if activity_state.upgrade().is_some_and(|st| !st.manager_hidden.load(Ordering::Acquire)) {
                    let _ = activity_handle.emit("ai-activity-updated", serde_json::json!({ "profileId": profile_id }));
                }
            });
            // Start authenticated loopback single-instance relay so desktop `.lnk` shortcuts
            // (`--open-profile <id>`) work seamlessly even while LumaBrowse is already running.
            {
                let st_ipc = state_for_setup.clone();
                let h_ipc = app.handle().clone();
                if let Ok(srv) =
                    browser::desktop_shortcut::InstanceIpcServer::start(&state_for_setup.data_dir, move |pid_opt| {
                        if let Some(pid) = pid_opt {
                            let st_open = st_ipc.clone();
                            let h_open = h_ipc.clone();
                            tauri::async_runtime::spawn_blocking(move || {
                                let _ = st_open.open_profile(Some(&h_open), pid);
                            });
                        } else if !bg
                            && let Some(main_win) = h_ipc.get_webview_window("main")
                        {
                            webview_memory(&main_win, false);
                            let _ = main_win.show();
                            let _ = main_win.unminimize();
                            let _ = main_win.set_focus();
                        }
                    })
                {
                    *state_for_setup.instance_ipc.lock().or_recover() = Some(srv);
                }
            }
            if bg && std::env::var_os("LUMA_STAGE_TRACE").is_some() {
                let stamps = serde_json::json!({
                    "entry": entry.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros(),
                    "init": init, "before": before, "built": built
                });
                let _ = std::fs::write(state_for_setup.data_dir.join("stages.json"), stamps.to_string());
            }
            let emitter = commands::sync::tauri_sync_emitter(app.handle().clone());
            state_for_setup.sync.ai.set_emitter(emitter.clone());
            let (theme, reduce_transparency) = {
                let lib = state_for_setup.library.read().or_recover();
                (lib.prefs.theme.clone(), lib.prefs.reduce_transparency)
            };
            if let Ok(hwnd) = win.hwnd() {
                let raw = hwnd.0 as isize;
                win32_layout::apply_window_appearance(raw, &theme, reduce_transparency);
                let _ = win32_layout::show_manager_window(raw);
                last_maximized_setup.store(win32_layout::is_maximized(raw), Ordering::SeqCst);
            }
            // Strict gate: NEVER mount a visible system tray icon under LUMA_TEST_BACKGROUND=1
            if !bg {
                let _ = setup_system_tray(app, state_for_setup.clone());
            }
            // Auto-start Control API only if explicitly enabled by user preferences
            let api_enabled = state_for_setup
                .library
                .read()
                .or_recover()
                .prefs
                .api_enabled;
            if api_enabled {
                let _ = state_for_setup.start_or_stop_control_api(
                    Some(app.handle().clone()),
                    true,
                    None,
                );
            }
            // A paired desktop must stay reachable even if the renderer fails to start.
            // With no trusted peers, an explicit sync request starts the transport.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = state_for_setup;
                let _ = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    state.first_paint.notified(),
                ).await;
                if state.force_quit.load(Ordering::SeqCst) {
                    return;
                }
                state.start_telemetry(handle.clone());
                state.start_kernel_maintenance(handle.clone());
                if let Some(pid) = open_profile_on_boot {
                    let st_boot = state.clone();
                    let h_boot = handle.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = st_boot.open_profile(Some(&h_boot), pid);
                    })
                    .await;
                }
                tauri::async_runtime::spawn(sync::cloud_sync::watch_changes(Arc::downgrade(&state)));
                if sync::node::should_start_transport(&state.data_dir) {
                    let _ = state.sync.ensure_started(state.clone(), Some(emitter), None).await;
                }
            });
            Ok(())
        })
        .on_window_event(move |win, event| {
            if win.label() != "main" {
                return;
            }
            let Some(state_for_exit) = win.try_state::<Arc<AppState>>() else { return };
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
                            if let Some(web) = win.get_webview_window("main") {
                                webview_memory(&web, true);
                            }
                            let _ = win.hide();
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
                    let epoch = state_for_exit.focus_epoch.fetch_add(1, Ordering::AcqRel) + 1;
                    if *focused {
                        if let Some(web) = win.get_webview_window("main") {
                            webview_memory_target_only(&web, false);
                        }
                    } else if !win32_layout::background_test_mode() {
                        let st_idle = state_for_exit.inner().clone();
                        let app_idle = win.app_handle().clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                            if st_idle.focus_epoch.load(Ordering::Acquire) == epoch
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
        })
        .invoke_handler(tauri::generate_handler![
            // System & Window
            commands::system::get_bootstrap_state,
            commands::system::get_prefs,
            commands::system::save_prefs,
            commands::system::window_minimize,
            commands::system::window_suspend_idle,
            commands::system::window_toggle_maximize,
            commands::system::window_close,
            commands::system::window_hide_to_tray,
            commands::system::window_start_dragging,
            commands::system::window_is_maximized,
            commands::system::window_set_theme,
            commands::system::set_window_appearance,
            commands::system::copy_to_clipboard,
            commands::system::list_activities,
            commands::system::clear_activities,
            commands::system::mark_activities_read,
            commands::system::open_data_dir,
            commands::system::export_settings_json,
            commands::system::import_settings_preview,
            commands::system::import_settings_commit,
            commands::system::import_v12_data,
            commands::system::export_profile_backup,
            commands::system::preview_profile_backup,
            commands::system::restore_profile_backup,
            commands::system::clear_profile_data,
            commands::system::analyze_storage_usage,
            commands::system::prune_profile_caches,
            commands::system::compact_database,
            commands::system::run_integrity_health_check,
            commands::system::repair_integrity_issues,
            commands::system::export_activity_logs,
            // Profiles, Projects, Templates, Tags, Live Tabs
            commands::profiles::list_profiles,
            commands::profiles::save_profile,
            commands::profiles::inline_update_profile,
            commands::profiles::clone_profile,
            commands::profiles::batch_clone_profile,
            commands::profiles::list_profile_bookmarks,
            commands::profiles::save_profile_bookmarks,
            commands::profiles::batch_apply_bookmarks,
            commands::profiles::delete_profiles,
            commands::profiles::restore_profiles,
            commands::profiles::purge_trashed_profiles,
            commands::profiles::reorder_profiles,
            commands::profiles::batch_edit_profiles,
            commands::profiles::generate_fingerprint,
            commands::profiles::open_profile,
            commands::profiles::switch_profile_mode,
            commands::profiles::get_memory_telemetry,
            commands::profiles::freeze_profile_background_tabs,
            commands::system::scan_browser_caches,
            commands::system::clean_browser_caches,
            commands::profiles::start_profile_screencast,
            commands::profiles::stop_profile_screencast,
            commands::profiles::send_screencast_input,
            commands::profiles::capture_profile_screenshot,
            commands::profiles::audit_profile_environment,
            commands::profiles::align_profile_to_proxy_geo,
            commands::profiles::fix_profile_environment,
            commands::profiles::update_profile_network_rules,
            commands::profiles::get_profile_network_logs,
            commands::profiles::clear_profile_network_logs,
            commands::profiles::get_ai_activity_overview,
            commands::profiles::get_profile_ai_timeline,
            commands::profiles::set_profile_human_takeover,
            commands::profiles::page_snapshot,
            commands::profiles::page_wait_idle,
            commands::profiles::page_diagnostics,
            commands::profiles::recover_profile_page,
            commands::profiles::page_open_url,
            commands::profiles::page_read_dom,
            commands::profiles::page_click,
            commands::profiles::page_type,
            commands::profiles::page_wait,
            commands::profiles::page_eval_js,
            // v4.0.0 Flagship Suite (Hibernation, Snapshots, Desktop Shortcuts, AI Grid Wall, Synchronizer & RPA Macros)
            commands::flagship::list_hibernated_profiles,
            commands::flagship::hibernate_profile,
            commands::flagship::wake_hibernated_profile,
            commands::flagship::discard_hibernated_profile,
            commands::flagship::list_profile_snapshots,
            commands::flagship::create_profile_snapshot,
            commands::flagship::restore_profile_snapshot,
            commands::flagship::delete_profile_snapshot,
            commands::flagship::create_profile_desktop_shortcut,
            commands::flagship::capture_grid_wall_snapshots,
            commands::flagship::sync_broadcast_action,
            commands::flagship::list_rpa_macros,
            commands::flagship::save_rpa_macro,
            commands::flagship::delete_rpa_macro,
            commands::flagship::run_rpa_macro,
            commands::flagship::audit_all_profiles_summary,
            commands::flagship::fix_all_profiles_environment,
            commands::flagship::hibernate_all_running_profiles,
            commands::flagship::optimize_browser_memory,
            commands::profiles::close_profile,
            commands::profiles::close_all_profiles,
            commands::profiles::focus_profile,
            commands::profiles::list_running_window_rects,
            commands::profiles::arrange_windows,
            commands::profiles::list_all_running_tabs,
            commands::profiles::list_profile_tabs,
            commands::profiles::create_profile_tab,
            commands::profiles::activate_profile_tab,
            commands::profiles::close_profile_tab,
            commands::profiles::save_template,
            commands::profiles::delete_template,
            commands::profiles::save_project,
            commands::profiles::rename_project,
            commands::profiles::delete_project,
            commands::profiles::toggle_favorite_project,
            commands::profiles::set_project_layout,
            commands::profiles::open_project_profiles,
            commands::profiles::close_project_profiles,
            commands::profiles::save_tag,
            commands::profiles::delete_tag,
            commands::profiles::dismiss_recovery,
            commands::profiles::restore_recovery_session,
            // Proxies & Live Bridge
            commands::proxies::list_routes,
            commands::proxies::save_route,
            commands::proxies::delete_routes,
            commands::proxies::deduplicate_routes,
            commands::proxies::batch_update_route_group,
            commands::proxies::smart_parse_proxies,
            commands::proxies::batch_import_routes,
            commands::proxies::assign_proxies_to_profiles,
            commands::proxies::probe_proxies,
            commands::proxies::probe_local_network,
            commands::proxies::probe_proxy_address,
            commands::proxies::sync_route_geo_to_bound_profiles,
            commands::proxies::hot_swap_proxy,
            commands::proxies::sync_profile_geo_from_proxy,
            commands::proxies::get_bridge_snapshot,
            // Kernels
            commands::kernels::list_detected_engines,
            commands::kernels::list_installed_kernels,
            commands::kernels::fetch_kernel_catalog,
            commands::kernels::install_kernel_from_catalog,
            commands::kernels::cancel_kernel_download,
            commands::kernels::install_kernel_from_zip,
            commands::kernels::remove_installed_kernel,
            commands::kernels::set_active_kernel,
            commands::kernels::set_custom_engine_path,
            commands::kernels::inspect_kernels_health,
            commands::kernels::repair_kernel_storage,
            commands::kernels::repair_or_update_kernel,
            commands::kernels::check_kernel_updates_now,
            // Extensions
            commands::extensions::list_extensions,
            commands::extensions::import_extension_folder,
            commands::extensions::import_extension_crx,
            commands::extensions::update_extension_group,
            commands::extensions::attach_extension_to_profiles,
            commands::extensions::remove_extension,
            // Platform Accounts & 2FA
            commands::accounts::list_accounts,
            commands::accounts::save_account,
            commands::accounts::batch_save_accounts,
            commands::accounts::delete_account,
            commands::accounts::copy_account_password,
            commands::accounts::preview_account_totp,
            commands::accounts::batch_preview_totp,
            commands::accounts::copy_account_totp,
            commands::accounts::open_account_in_profile,
            // Cookies
            commands::cookies::list_profile_cookies,
            commands::cookies::preview_import_cookies,
            commands::cookies::import_profile_cookies,
            commands::cookies::export_profile_cookies,
            commands::cookies::clear_profile_cookies,
            commands::cookies::copy_cookies_between_profiles,
            // Local Control API & MCP
            commands::api::get_control_api_status,
            commands::api::set_control_api_enabled,
            commands::api::rotate_control_api_token,
            commands::api::copy_control_api_token,
            commands::api::get_mcp_config_snippet,
            // Personal Workbench Plugin Center, Video Downloader, Cloud Drive Hub & Transfers
            commands::workbench::get_workbench_state,
            commands::workbench::set_workbench_plugin_enabled,
            commands::workbench::set_workbench_plugin_pinned,
            commands::workbench::save_custom_workbench_plugin,
            commands::workbench::import_local_workbench_plugin,
            commands::workbench::remove_workbench_plugin,
            commands::workbench::set_workbench_download_dir,
            commands::workbench::open_workbench_plugin_url,
            commands::workbench::detect_media_engine,
            commands::workbench::install_or_update_yt_dlp,
            commands::workbench::cancel_yt_dlp_install,
            commands::workbench::parse_media_url,
            commands::workbench::start_media_download,
            commands::workbench::parse_cloud_links,
            commands::workbench::probe_cloud_direct_link,
            commands::workbench::save_cloud_bookmark,
            commands::workbench::delete_cloud_bookmark,
            commands::workbench::set_cloud_drive_profile,
            commands::workbench::start_direct_download,
            commands::workbench::list_transfers,
            commands::workbench::cancel_transfer,
            commands::workbench::retry_transfer,
            commands::workbench::remove_transfer,
            commands::workbench::clear_finished_transfers,
            commands::workbench::open_transfer_location,
            commands::workbench::save_workbench_canvas_layout,
            // LumaPocket Sync v2.0 (Iroh P2P, Pairing, Proxy Tunnel, Blob Transfer, Bento Sync & age .lpenv)
            commands::sync::sync_get_companion_status,
            commands::sync::sync_install_scrcpy,
            commands::sync::sync_cancel_scrcpy_install,
            commands::sync::sync_list_adb_devices,
            commands::sync::sync_connect_adb_wireless,
            commands::sync::sync_launch_scrcpy,
            commands::sync::sync_open_external_url,
            commands::sync::sync_run_diagnostics,
            commands::sync::ai_copy_guide,
            commands::sync::ai_quota_command,
            commands::sync::cloud_sync_get_config,
            commands::sync::cloud_sync_save_config,
            commands::sync::cloud_sync_test_connection,
            commands::sync::cloud_sync_push_now,
            commands::sync::cloud_sync_preview_pull,
            commands::sync::cloud_sync_pull_commit,
            commands::sync::sync_get_status,
            commands::sync::sync_start_pairing,
            commands::sync::sync_cancel_pairing,
            commands::sync::sync_respond_pair_request,
            commands::sync::sync_remove_trusted_peer,
            commands::sync::sync_set_profile_enabled,
            commands::sync::sync_dismiss_handoff_notice,
            commands::sync::sync_pull_profile_from_peer,
            commands::sync::sync_push_profile_to_peer,
            commands::sync::sync_export_lpenv,
            commands::sync::sync_preview_lpenv,
            commands::sync::sync_import_lpenv,
            commands::sync::sync_send_file_to_peer,
            commands::sync::sync_workbench_with_peer,
            commands::sync::sync_send_inbox_to_peer,
            commands::sync::sync_list_inbox,
            commands::sync::sync_dismiss_inbox_item,
            commands::sync::sync_fetch_remote_tabs,
            // Portable In-App Auto-Updater
            commands::updater::updater_get_status,
            commands::updater::updater_check_now,
            commands::updater::updater_set_install_on_exit,
            commands::updater::updater_download_update,
            commands::updater::updater_cancel_download,
            commands::updater::updater_skip_version,
            commands::updater::updater_install_and_restart,
            commands::updater::updater_open_staged_dir,
        ])
        .build(tauri::generate_context!())
        .map_err(|_| StartupError::Tauri)?
        .run(move |app, event| {
            if let tauri::RunEvent::Exit = event
                && let Some(exit_update) = app.try_state::<Arc<AppState>>()
            {
                win32_layout::clear_sensitive_clipboard();
                exit_update.stop_and_flush();
                let _ = exit_update.updater.install_pending(
                    &exit_update.data_dir,
                    &exit_update.exe_dir,
                    false,
                );
            }
        });
    Ok(())
}

#[cfg(test)]
mod startup_tests {
    use super::*;
    #[test]
    fn busy_corrupt_and_unavailable_are_distinct() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = initialize(root.clone(), root.clone()).unwrap();
        assert_eq!(
            initialize(root.clone(), root.clone()).err(),
            Some(StartupError::DatabaseBusy)
        );
        drop(state);
        let db = root.join("lumabrowse.redb");
        std::fs::write(&db, b"").unwrap();
        assert_eq!(
            initialize(root.clone(), root.clone()).err(),
            Some(StartupError::DatabaseRecovery)
        );
        assert_eq!(
            initialize(db.clone(), root.clone()).err(),
            Some(StartupError::DataDirectory)
        );
        assert_eq!(std::fs::metadata(db).unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(root);
    }
}
