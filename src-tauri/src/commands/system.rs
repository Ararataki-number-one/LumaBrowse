use crate::browser::{fingerprint, win32_layout};
use crate::commands::err;
use crate::core::{
    model::{
        ActivityEntry, BackupPreview, Bundle, KEEP_PROXY_SENTINEL, Preferences, ProfileBackup,
        ProfileConfig, ProfileView, now,
    },
    state::{AppState, ControlApiStatus, DpapiStatus, RunningSessionView},
    storage::{MigrationReport, default_v12_profiles_path, import_v12_into_library},
    vault,
};
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, atomic::Ordering};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub version: &'static str,
    pub data_dir: String,
    pub background_test_mode: bool,
    pub profiles: Vec<ProfileView>,
    pub projects: Vec<crate::core::model::ProjectSummary>,
    pub routes: Vec<crate::core::model::RouteView>,
    pub accounts: Vec<crate::accounts::PlatformAccountView>,
    pub extensions: Vec<crate::extensions::hub::ExtensionEntry>,
    pub templates: Vec<ProfileConfig>,
    pub installed_kernels: Vec<crate::browser::engine_manager::InstalledKernel>,
    pub detected_engines: Vec<crate::browser::engines::DetectedEngine>,
    pub prefs: Value,
    pub running: Vec<RunningSessionView>,
    pub activities: Vec<ActivityEntry>,
    pub unread_activities: u64,
    pub control_api: ControlApiStatus,
    pub dpapi: DpapiStatus,
    pub recovery: Option<crate::core::model::LiveSession>,
    pub fingerprint_presets: Value,
}

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, Arc<AppState>>) -> BootstrapState {
    let running_ids = state.running_ids();
    let lib = state.library.read().unwrap();
    let profiles = lib.profiles.iter().map(|p| p.view()).collect();
    let projects = lib.project_summaries(&running_ids);
    let routes = lib.routes.iter().map(|r| r.view()).collect();
    let accounts = lib.accounts.iter().map(|a| a.masked()).collect();
    let extensions = lib.extensions.clone();
    let templates = lib.templates.iter().map(|t| t.masked()).collect();
    let prefs = lib.prefs.masked();
    drop(lib);

    BootstrapState {
        version: env!("CARGO_PKG_VERSION"),
        data_dir: state.data_dir.display().to_string(),
        background_test_mode: win32_layout::background_test_mode(),
        profiles,
        projects,
        routes,
        accounts,
        extensions,
        templates,
        installed_kernels: state.installed_kernels(),
        detected_engines: state.detected_engines(),
        prefs,
        running: state.running_views(),
        activities: state.activities.lock().unwrap().clone(),
        unread_activities: state.unread_activities.load(Ordering::Relaxed),
        control_api: state.control_api_status(),
        dpapi: state.dpapi_status(),
        recovery: state.recovery.lock().unwrap().clone(),
        fingerprint_presets: fingerprint::ui_presets(),
    }
}

#[tauri::command]
pub fn get_prefs(state: State<'_, Arc<AppState>>) -> Value {
    state.library.read().unwrap().prefs.masked()
}

#[tauri::command]
pub fn save_prefs(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mut prefs: Preferences,
) -> Result<Value, String> {
    {
        let mut lib = state.library.write().unwrap();
        // Preserve secrets that never round-trip through DOM
        prefs.api_token = lib.prefs.api_token.clone();
        if prefs.quick.proxy == KEEP_PROXY_SENTINEL {
            prefs.quick.proxy = lib.prefs.quick.proxy.clone();
        }
        prefs.check().map_err(err)?;
        lib.prefs = prefs;
    }
    state.persist().map_err(err)?;
    state.invalidate_engine_cache();
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        let dark = state.library.read().unwrap().prefs.theme == "dark";
        win32_layout::apply_win11_style(hwnd.0 as isize, dark);
    }
    state.emit_state_changed(Some(&app), "save_prefs");
    Ok(state.library.read().unwrap().prefs.masked())
}

#[tauri::command]
pub fn window_minimize(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        win32_layout::minimize_window(hwnd.0 as isize);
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
pub fn window_close(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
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
}

#[tauri::command]
pub fn window_hide_to_tray(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<bool, String> {
    if !win32_layout::background_test_mode()
        && let Some(win) = app.get_webview_window("main")
    {
        let _ = win.hide();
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
pub fn window_set_theme(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    theme: String,
) -> Result<(), String> {
    if !matches!(theme.as_str(), "light" | "dark" | "system") {
        return Err("无效的主题设置".into());
    }
    {
        let mut lib = state.library.write().unwrap();
        lib.prefs.theme = theme.clone();
    }
    state.persist().map_err(err)?;
    if let Some(win) = app.get_webview_window("main")
        && let Ok(hwnd) = win.hwnd()
    {
        win32_layout::apply_win11_style(hwnd.0 as isize, theme == "dark");
    }
    state.emit_state_changed(Some(&app), "theme");
    Ok(())
}

#[tauri::command]
pub fn copy_to_clipboard(text: String) -> Result<(), String> {
    win32_layout::set_clipboard_text(&text).map_err(err)
}

#[tauri::command]
pub fn list_activities(state: State<'_, Arc<AppState>>) -> Vec<ActivityEntry> {
    state.activities.lock().unwrap().clone()
}

#[tauri::command]
pub fn clear_activities(state: State<'_, Arc<AppState>>) {
    state.activities.lock().unwrap().clear();
    state.unread_activities.store(0, Ordering::Relaxed);
}

#[tauri::command]
pub fn mark_activities_read(state: State<'_, Arc<AppState>>) {
    state.unread_activities.store(0, Ordering::Relaxed);
}

#[tauri::command]
pub fn open_data_dir(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if win32_layout::background_test_mode() {
        return Ok(());
    }
    std::process::Command::new("explorer.exe")
        .arg(&state.data_dir)
        .spawn()
        .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn export_settings_json(
    state: State<'_, Arc<AppState>>,
    dest_path: String,
) -> Result<usize, String> {
    let lib = state.library.read().unwrap();
    let json = lib.export_settings_json().map_err(err)?;
    let count = lib.profiles.iter().filter(|p| !p.archived).count();
    fs::write(&dest_path, json).map_err(err)?;
    Ok(count)
}

#[tauri::command]
pub fn import_settings_preview(raw_text: String) -> Result<Vec<ProfileConfig>, String> {
    let bundle = Bundle::read(&raw_text).map_err(err)?;
    Ok(bundle.profiles)
}

#[tauri::command]
pub fn import_settings_commit(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    raw_text: String,
) -> Result<Vec<u32>, String> {
    let bundle = Bundle::read(&raw_text).map_err(err)?;
    let mut created = Vec::new();
    {
        let mut lib = state.library.write().unwrap();
        for cfg in bundle.profiles {
            let ids = lib.save_profile(0, cfg, 1).map_err(err)?;
            created.extend(ids);
        }
    }
    state.persist().map_err(err)?;
    state.emit_state_changed(Some(&app), "import_settings");
    state.log_activity(
        Some(&app),
        "success",
        format!("已导入 {} 个窗口配置", created.len()),
        "",
    );
    Ok(created)
}

#[tauri::command]
pub fn import_v12_data(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    source_path: Option<String>,
) -> Result<MigrationReport, String> {
    let path = match source_path.filter(|s| !s.trim().is_empty()) {
        Some(p) => PathBuf::from(p),
        None => default_v12_profiles_path()
            .ok_or("未检测到默认目录的 v1.2 profiles.json，请手动选择文件")?,
    };
    let report = {
        let mut lib = state.library.write().unwrap();
        import_v12_into_library(&mut lib, &path).map_err(err)?
    };
    state.persist().map_err(err)?;
    state.emit_state_changed(Some(&app), "import_v12");
    state.log_activity(
        Some(&app),
        "success",
        format!(
            "已从 v1.2 无损迁移 {} 个窗口、{} 条代理、{} 个账号",
            report.imported_profiles, report.imported_routes, report.imported_accounts
        ),
        &report.source_path,
    );
    Ok(report)
}

#[tauri::command]
pub fn export_profile_backup(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    dest_path: String,
    encrypt: bool,
) -> Result<(), String> {
    let plain = {
        let lib = state.library.read().unwrap();
        let p = lib.get(profile_id).map_err(err)?;
        ProfileBackup::export(p).map_err(err)?
    };
    let output = if encrypt {
        vault::encrypt_backup_json(&plain).map_err(err)?
    } else {
        plain
    };
    fs::write(&dest_path, output).map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn preview_profile_backup(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    source_path: String,
) -> Result<BackupPreview, String> {
    let raw = fs::read_to_string(&source_path).map_err(err)?;
    let (backup, encrypted) = ProfileBackup::read(&raw).map_err(err)?;
    let lib = state.library.read().unwrap();
    let target = lib.get(profile_id).map_err(err)?;
    let changes = backup.diff(target);
    Ok(BackupPreview {
        encrypted,
        exported_at: backup.exported_at,
        profile_name: backup.profile.config.name,
        changes,
    })
}

#[tauri::command]
pub fn restore_profile_backup(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    source_path: String,
) -> Result<ProfileView, String> {
    if state.running_ids().contains(&profile_id) {
        return Err("请先关闭该窗口再恢复备份".into());
    }
    let raw = fs::read_to_string(&source_path).map_err(err)?;
    let (backup, _) = ProfileBackup::read(&raw).map_err(err)?;
    let view = {
        let mut lib = state.library.write().unwrap();
        let p = lib.get_mut(profile_id).map_err(err)?;
        let existing_proxy = p.config.proxy.clone();
        p.config = backup.profile.config;
        if p.config.proxy.is_empty() {
            p.config.proxy = existing_proxy;
        }
        p.bookmarks = backup.profile.bookmarks;
        p.bookmark_titles = backup.profile.bookmark_titles;
        p.color = backup.profile.color;
        p.favorite = backup.profile.favorite;
        p.pinned = backup.profile.pinned;
        p.modified = now();
        p.view()
    };
    state.persist().map_err(err)?;
    state.emit_state_changed(Some(&app), "restore_backup");
    Ok(view)
}

#[tauri::command]
pub fn clear_profile_data(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    clear_all: bool,
) -> Result<(), String> {
    if state.running_ids().contains(&profile_id) {
        return Err("请先关闭该窗口再清理本地数据".into());
    }
    let dir = state.data_dir.join("sessions").join(profile_id.to_string());
    if !dir.exists() {
        return Ok(());
    }
    if clear_all {
        fs::remove_dir_all(&dir).map_err(err)?;
    } else {
        for cache_sub in [
            "Default/Cache",
            "Default/Code Cache",
            "Default/GPUCache",
            "cache2",
        ] {
            let p = dir.join(cache_sub);
            if p.exists() {
                let _ = fs::remove_dir_all(p);
            }
        }
    }
    Ok(())
}
