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
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::Ordering};
use tauri::{AppHandle, Emitter, Manager, State};

pub const SAFE_CACHE_REL_DIRS: &[&str] = &[
    "Default/Cache",
    "Default/Code Cache",
    "Default/GPUCache",
    "Default/DawnGraphiteCache",
    "Default/DawnWebGPUCache",
    "Default/Service Worker/CacheStorage",
    "Default/Service Worker/ScriptCache",
    "GrShaderCache",
    "GraphiteDawnCache",
    "ShaderCache",
    "DawnCache",
    "Crashpad",
    "BrowserMetrics",
    "cache2",
];

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStorageItem {
    pub profile_id: u32,
    pub profile_name: String,
    pub running: bool,
    pub trashed: bool,
    pub total_bytes: u64,
    pub cache_bytes: u64,
    pub state_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsageReport {
    pub data_dir: String,
    pub total_bytes: u64,
    pub database_bytes: u64,
    pub kernels_bytes: u64,
    pub extensions_bytes: u64,
    pub profiles_state_bytes: u64,
    pub prunable_cache_bytes: u64,
    pub running_cache_bytes: u64,
    pub profile_count: usize,
    pub top_profiles: Vec<ProfileStorageItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneCachesReport {
    pub cleaned_profiles: usize,
    pub skipped_running: usize,
    pub freed_bytes: u64,
}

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
        for cache_sub in SAFE_CACHE_REL_DIRS {
            let p = dir.join(cache_sub);
            if p.exists() {
                let _ = fs::remove_dir_all(p);
            }
        }
    }
    Ok(())
}

pub fn analyze_storage_at(
    data_dir: &Path,
    profile_meta: &HashMap<u32, (String, bool)>,
    running_ids: &HashSet<u32>,
) -> StorageUsageReport {
    let mut database_bytes = 0u64;
    if let Ok(entries) = fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                database_bytes = database_bytes.saturating_add(dir_size_bytes(&p));
            }
        }
    }
    database_bytes = database_bytes.saturating_add(dir_size_bytes(&data_dir.join("cookies")));
    let kernels_bytes = dir_size_bytes(&data_dir.join("engines"))
        .saturating_add(dir_size_bytes(&data_dir.join("kernel-cache")));
    let extensions_bytes = dir_size_bytes(&data_dir.join("extensions"));

    let mut profiles_state_bytes = 0u64;
    let mut prunable_cache_bytes = 0u64;
    let mut running_cache_bytes = 0u64;
    let mut items = Vec::new();

    let sessions_root = data_dir.join("sessions");
    if let Ok(entries) = fs::read_dir(&sessions_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            let total_bytes = dir_size_bytes(&path);
            let mut cache_bytes = 0u64;
            for rel in SAFE_CACHE_REL_DIRS {
                let sub = path.join(rel);
                if sub.exists() {
                    cache_bytes = cache_bytes.saturating_add(dir_size_bytes(&sub));
                }
            }
            let cache_bytes = cache_bytes.min(total_bytes);
            let state_bytes = total_bytes.saturating_sub(cache_bytes);
            let is_running = running_ids.contains(&pid);
            profiles_state_bytes = profiles_state_bytes.saturating_add(state_bytes);
            if is_running {
                running_cache_bytes = running_cache_bytes.saturating_add(cache_bytes);
            } else {
                prunable_cache_bytes = prunable_cache_bytes.saturating_add(cache_bytes);
            }
            let (profile_name, trashed) = profile_meta
                .get(&pid)
                .cloned()
                .unwrap_or_else(|| (format!("历史会话目录 #{pid}"), true));
            if total_bytes > 0 {
                items.push(ProfileStorageItem {
                    profile_id: pid,
                    profile_name,
                    running: is_running,
                    trashed,
                    total_bytes,
                    cache_bytes,
                    state_bytes,
                });
            }
        }
    }

    items.sort_by(|a, b| {
        b.cache_bytes
            .cmp(&a.cache_bytes)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
            .then_with(|| a.profile_id.cmp(&b.profile_id))
    });
    let profile_count = items.len();
    items.truncate(10);

    let total_bytes = database_bytes
        .saturating_add(kernels_bytes)
        .saturating_add(extensions_bytes)
        .saturating_add(profiles_state_bytes)
        .saturating_add(prunable_cache_bytes)
        .saturating_add(running_cache_bytes);

    StorageUsageReport {
        data_dir: data_dir.display().to_string(),
        total_bytes,
        database_bytes,
        kernels_bytes,
        extensions_bytes,
        profiles_state_bytes,
        prunable_cache_bytes,
        running_cache_bytes,
        profile_count,
        top_profiles: items,
    }
}

pub fn prune_caches_at(
    data_dir: &Path,
    ids: Option<&[u32]>,
    running_ids: &HashSet<u32>,
) -> PruneCachesReport {
    let sessions_root = data_dir.join("sessions");
    let targets: Vec<u32> = match ids.filter(|v| !v.is_empty()) {
        Some(list) => list.to_vec(),
        None => fs::read_dir(&sessions_root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                if !e.path().is_dir() {
                    return None;
                }
                e.file_name().to_str().and_then(|s| s.parse::<u32>().ok())
            })
            .collect(),
    };

    let mut cleaned_profiles = 0usize;
    let mut skipped_running = 0usize;
    let mut freed_bytes = 0u64;

    for pid in targets {
        if running_ids.contains(&pid) {
            skipped_running += 1;
            continue;
        }
        let session_dir = sessions_root.join(pid.to_string());
        if !session_dir.is_dir() {
            continue;
        }
        let mut freed_this = 0u64;
        for rel in SAFE_CACHE_REL_DIRS {
            let sub = session_dir.join(rel);
            if sub.exists() {
                let sz = dir_size_bytes(&sub);
                if fs::remove_dir_all(&sub).is_ok() {
                    freed_this = freed_this.saturating_add(sz);
                }
            }
        }
        if freed_this > 0 {
            cleaned_profiles += 1;
            freed_bytes = freed_bytes.saturating_add(freed_this);
        }
    }

    PruneCachesReport {
        cleaned_profiles,
        skipped_running,
        freed_bytes,
    }
}

#[tauri::command]
pub async fn analyze_storage_usage(
    state: State<'_, Arc<AppState>>,
) -> Result<StorageUsageReport, String> {
    let data_dir = state.data_dir.clone();
    let running_ids = state.running_ids();
    let profile_meta: HashMap<u32, (String, bool)> = {
        let lib = state.library.read().unwrap();
        lib.profiles
            .iter()
            .map(|p| (p.id, (p.config.name.clone(), p.trashed > 0 || p.archived)))
            .collect()
    };
    tokio::task::spawn_blocking(move || analyze_storage_at(&data_dir, &profile_meta, &running_ids))
        .await
        .map_err(|e| format!("磁盘占用统计失败：{e}"))
}

#[tauri::command]
pub async fn prune_profile_caches(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Option<Vec<u32>>,
) -> Result<PruneCachesReport, String> {
    let data_dir = state.data_dir.clone();
    let running_ids = state.running_ids();
    let report = tokio::task::spawn_blocking(move || {
        prune_caches_at(&data_dir, ids.as_deref(), &running_ids)
    })
    .await
    .map_err(|e| format!("清理浏览器缓存失败：{e}"))?;

    if report.freed_bytes > 0 || report.cleaned_profiles > 0 {
        let mb = (report.freed_bytes as f64) / (1024.0 * 1024.0);
        state.log_activity(
            Some(&app),
            "success",
            format!("已安全瘦身 {} 个窗口的浏览器缓存", report.cleaned_profiles),
            format!(
                "释放 {:.2} MB（100% 保留 Cookie 与登录态，跳过 {} 个运行中窗口）",
                mb, report.skipped_running
            ),
        );
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_caches_preserves_cookies_and_local_storage() {
        let dir = std::env::temp_dir().join(format!("luma-v29-cache-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        // Profile 1 (stopped): has login state + large cache
        let p1 = dir.join("sessions").join("1");
        fs::create_dir_all(p1.join("Default").join("Cache")).unwrap();
        fs::create_dir_all(p1.join("Default").join("Code Cache")).unwrap();
        fs::create_dir_all(p1.join("Default").join("Local Storage").join("leveldb")).unwrap();
        fs::create_dir_all(p1.join("GrShaderCache")).unwrap();
        fs::write(
            p1.join("Default").join("Cookies"),
            b"SQLiteCookieSessionToken",
        )
        .unwrap();
        fs::write(
            p1.join("Default")
                .join("Local Storage")
                .join("leveldb")
                .join("000003.log"),
            b"auth_token=KEEP_ME",
        )
        .unwrap();
        fs::write(p1.join("Default").join("Bookmarks"), b"{\"roots\":{}}").unwrap();
        fs::write(p1.join("Default").join("Preferences"), b"{\"ok\":true}").unwrap();
        fs::write(
            p1.join("Default").join("Cache").join("f_001"),
            vec![0xAA; 128 * 1024],
        )
        .unwrap();
        fs::write(
            p1.join("Default").join("Code Cache").join("js_1"),
            vec![0xBB; 64 * 1024],
        )
        .unwrap();
        fs::write(
            p1.join("GrShaderCache").join("shader.bin"),
            vec![0xCC; 32 * 1024],
        )
        .unwrap();

        // Profile 2 (running): must be skipped completely
        let p2 = dir.join("sessions").join("2");
        fs::create_dir_all(p2.join("Default").join("Cache")).unwrap();
        fs::write(
            p2.join("Default").join("Cache").join("live.bin"),
            vec![0xDD; 50 * 1024],
        )
        .unwrap();

        let mut meta = HashMap::new();
        meta.insert(1, ("亚马逊主店".to_owned(), false));
        meta.insert(2, ("运行中广告户".to_owned(), false));
        let mut running = HashSet::new();
        running.insert(2);

        let before = analyze_storage_at(&dir, &meta, &running);
        assert_eq!(before.prunable_cache_bytes, 224 * 1024);
        assert_eq!(before.running_cache_bytes, 50 * 1024);
        assert_eq!(before.top_profiles.len(), 2);
        assert_eq!(before.top_profiles[0].profile_id, 1);

        let pruned = prune_caches_at(&dir, None, &running);
        assert_eq!(pruned.cleaned_profiles, 1);
        assert_eq!(pruned.skipped_running, 1);
        assert_eq!(pruned.freed_bytes, 224 * 1024);

        // Login state 100% preserved, caches removed, running profile untouched
        assert!(p1.join("Default").join("Cookies").is_file());
        assert!(
            p1.join("Default")
                .join("Local Storage")
                .join("leveldb")
                .join("000003.log")
                .is_file()
        );
        assert!(p1.join("Default").join("Bookmarks").is_file());
        assert!(p1.join("Default").join("Preferences").is_file());
        assert!(!p1.join("Default").join("Cache").exists());
        assert!(!p1.join("Default").join("Code Cache").exists());
        assert!(!p1.join("GrShaderCache").exists());
        assert!(p2.join("Default").join("Cache").join("live.bin").is_file());

        let after = analyze_storage_at(&dir, &meta, &running);
        assert_eq!(after.prunable_cache_bytes, 0);
        assert_eq!(after.running_cache_bytes, 50 * 1024);

        let _ = fs::remove_dir_all(&dir);
    }
}
