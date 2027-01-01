mod tray;
mod window;

use crate::browser::win32_layout;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::manager_memory::webview_memory;
use crate::{browser, commands, core, sync, updater};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{Emitter, Manager};
use tray::setup_system_tray;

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
pub(super) fn report_startup_error(error: StartupError) {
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
pub(super) fn builder() -> Result<Option<tauri::Builder<tauri::Wry>>, StartupError> {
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
        return Ok(None);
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
    let last_maximized_events = last_maximized;

    Ok(Some(tauri::Builder::default()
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
            .initialization_script(include_str!("../bootstrap.js"))
            .data_directory(webview_dir);

            // Let Windows choose the display adapter for D3D11 compositing on hybrid GPUs
            // while stripping Edge 159's heavy SkiaGraphite / Dawn D3D12 / Vulkan / background bloat.
            // Never pass --disable-gpu here: software rasterizing a HiDPI transparent Mica window causes UI stutter!
            let lean_webview_args = "--no-first-run --disable-default-apps --disable-extensions --disable-component-extensions-with-background-pages --use-angle=d3d11 --renderer-process-limit=1 --disable-background-networking --disable-sync --disable-component-update --disable-domain-reliability --disable-breakpad --disk-cache-size=33554432 --media-cache-size=16777216 --disable-features=Prewarm,OptimizationGuideOnDeviceModel,SkiaGraphite,Vulkan,UseVulkan,WebGPUService,msSmartScreenProtection,msEdgeMouseGesture,msEdgeSidebarV2,OptimizationHints,OptimizationGuideModelDownloading,MediaRouter,DialMediaRouteProvider,SpareRendererForSitePerProcess,Translate";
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
                state.rollcall.start_scheduler();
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
.on_window_event(move |win,event| window::handle(win,event,&last_maximized_events))))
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
