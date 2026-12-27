use crate::browser::{fingerprint, win32_layout};
use crate::commands::err;
use crate::core::RecoverLock;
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityIssue {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub repairable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityHealthReport {
    pub checked_at: u64,
    pub healthy: bool,
    pub redb_ok: bool,
    pub profiles_count: usize,
    pub routes_count: usize,
    pub accounts_count: usize,
    pub extensions_count: usize,
    pub dpapi_checked: usize,
    pub dpapi_healthy: usize,
    pub dpapi_corrupted: usize,
    pub missing_extensions_count: usize,
    pub dangling_refs_count: usize,
    pub orphan_session_dirs_count: usize,
    pub orphan_session_bytes: u64,
    pub issues: Vec<IntegrityIssue>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityRepairReport {
    pub removed_missing_extensions: usize,
    pub cleaned_dangling_refs: usize,
    pub removed_orphan_dirs: usize,
    pub freed_bytes: u64,
    pub report_after: IntegrityHealthReport,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactDatabaseReport {
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub freed_bytes: u64,
    pub compacted: bool,
    pub redb_ok: bool,
    pub dpapi_checked: usize,
    pub dpapi_healthy: usize,
    pub dpapi_corrupted: usize,
}

pub(crate) fn inspect_library_integrity(
    lib: &crate::core::model::Library,
    data_dir: &Path,
    redb_ok: bool,
    dpapi_checked: usize,
    dpapi_healthy: usize,
    dpapi_corrupted: usize,
) -> IntegrityHealthReport {
    let mut issues = Vec::new();
    if !redb_ok {
        issues.push(IntegrityIssue {
            id: "redb-unreadable".into(),
            category: "database".into(),
            severity: "error".into(),
            title: "核心 redb 数据库校验异常".into(),
            detail: "无法读取核心库表 library_v2，请检查磁盘权限或使用备份恢复".into(),
            repairable: false,
        });
    }
    if dpapi_corrupted > 0 {
        issues.push(IntegrityIssue {
            id: "dpapi-corrupted".into(),
            category: "dpapi".into(),
            severity: "error".into(),
            title: format!("检测到 {dpapi_corrupted} 条 DPAPI 密文无法在当前 Windows 账户下解密"),
            detail: "通常由跨主机直接拷贝 redb 文件导致；请在对应代理或账号中重新填写凭据".into(),
            repairable: false,
        });
    }

    // Check physical extension folders
    let mut missing_ext_ids = HashSet::new();
    for ext in &lib.extensions {
        if ext.path.trim().is_empty() || !Path::new(&ext.path).is_dir() {
            missing_ext_ids.insert(ext.id.clone());
            issues.push(IntegrityIssue {
                id: format!("missing-ext-{}", ext.id),
                category: "extension".into(),
                severity: "warn".into(),
                title: format!("扩展「{}」物理目录缺失", ext.name),
                detail: format!("登记路径不存在：{}", ext.path),
                repairable: true,
            });
        }
    }

    let valid_ext_ids: HashSet<&str> = lib
        .extensions
        .iter()
        .filter(|e| !missing_ext_ids.contains(&e.id))
        .map(|e| e.id.as_str())
        .collect();
    let valid_profile_ids: HashSet<u32> = lib.profiles.iter().map(|p| p.id).collect();
    let valid_groups: HashSet<&str> = lib.groups.iter().map(String::as_str).collect();

    // Check dangling references in profiles & accounts
    let mut dangling_refs_count = 0usize;
    for p in &lib.profiles {
        let bad_exts: Vec<&String> = p
            .config
            .extension_ids
            .iter()
            .filter(|eid| !valid_ext_ids.contains(eid.as_str()))
            .collect();
        if !bad_exts.is_empty() {
            dangling_refs_count += bad_exts.len();
            issues.push(IntegrityIssue {
                id: format!("dangling-ext-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "窗口 #{}「{}」挂载了 {} 个已失效扩展引用",
                    p.id,
                    p.config.name,
                    bad_exts.len()
                ),
                detail: "对应扩展已删除或磁盘目录缺失，可一键安全清理悬挂引用".into(),
                repairable: true,
            });
        }
        if !p.config.group.is_empty() && !valid_groups.contains(p.config.group.as_str()) {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("dangling-group-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "窗口 #{}「{}」引用了未登记的项目「{}」",
                    p.id, p.config.name, p.config.group
                ),
                detail: "可一键自动补全项目登记确保筛选与统计一致".into(),
                repairable: true,
            });
        }
        if !p.config.proxy.is_empty()
            && crate::network::address::proxy_arg(&p.config.proxy).is_err()
        {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("invalid-proxy-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!("窗口 #{}「{}」存在格式损坏的代理配置", p.id, p.config.name),
                detail: "可一键重置为直连模式避免启动失败".into(),
                repairable: true,
            });
        }
    }
    for acc in &lib.accounts {
        if acc.profile_id > 0 && !valid_profile_ids.contains(&acc.profile_id) {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("dangling-acc-{}", acc.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "账号「{} · {}」关联了已删除窗口 #{}",
                    acc.platform, acc.username, acc.profile_id
                ),
                detail: "可一键解除失效窗口关联（保留账号与加密密码不变）".into(),
                repairable: true,
            });
        }
    }

    // Check orphan session dirs on disk with no matching profile in redb
    let mut orphan_dirs = 0usize;
    let mut orphan_bytes = 0u64;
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
            if !valid_profile_ids.contains(&pid) {
                let sz = dir_size_bytes(&path);
                orphan_dirs += 1;
                orphan_bytes = orphan_bytes.saturating_add(sz);
                issues.push(IntegrityIssue {
                    id: format!("orphan-session-{pid}"),
                    category: "orphan".into(),
                    severity: "warn".into(),
                    title: format!("检测到孤立会话目录 sessions/{pid}"),
                    detail: format!(
                        "数据库中已无窗口 #{pid} 记录（占用 {:.2} MB），可安全回收磁盘空间",
                        (sz as f64) / (1024.0 * 1024.0)
                    ),
                    repairable: true,
                });
            }
        }
    }

    let healthy = issues.is_empty();
    IntegrityHealthReport {
        checked_at: now(),
        healthy,
        redb_ok,
        profiles_count: lib.profiles.len(),
        routes_count: lib.routes.len(),
        accounts_count: lib.accounts.len(),
        extensions_count: lib.extensions.len(),
        dpapi_checked,
        dpapi_healthy,
        dpapi_corrupted,
        missing_extensions_count: missing_ext_ids.len(),
        dangling_refs_count,
        orphan_session_dirs_count: orphan_dirs,
        orphan_session_bytes: orphan_bytes,
        issues,
    }
}

fn redact_log_field(raw: &str) -> String {
    let mut out = raw.to_owned();
    // Redact any accidental DPAPI blob
    while let Some(pos) = out.find("dpapi:v1:") {
        let end = out[pos..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .map(|o| pos + o)
            .unwrap_or(out.len());
        out.replace_range(pos..end, "[REDACTED_DPAPI]");
    }
    // Redact all Bearer tokens on the line via advancing cursor
    let mut bearer_from = 0;
    while let Some(rel) = out[bearer_from..].find("Bearer ") {
        let tok_start = bearer_from + rel + 7;
        let end = out[tok_start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .map(|o| tok_start + o)
            .unwrap_or(out.len());
        out.replace_range(tok_start..end, "[REDACTED]");
        bearer_from = tok_start + "[REDACTED]".len();
    }
    // Redact scheme://user:pass@host credential segments
    for scheme in ["http://", "https://", "socks5://", "socks4://"] {
        let mut search_from = 0;
        while let Some(rel) = out[search_from..].find(scheme) {
            let start = search_from + rel + scheme.len();
            let rest = &out[start..];
            let stop = rest
                .find(|c: char| c.is_whitespace() || c == '/' || c == '"' || c == '\'')
                .unwrap_or(rest.len());
            if let Some(at_pos) = rest[..stop].find('@') {
                out.replace_range(start..start + at_pos, "***:***");
                search_from = start + 8;
            } else {
                search_from = start + stop;
            }
        }
    }
    out
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub version: &'static str,
    pub data_dir: String,
    pub background_test_mode: bool,
    pub profiles: Box<serde_json::value::RawValue>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub compact_profiles: bool,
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
    pub fingerprint_presets: &'static Value,
    pub workbench_plugins: Vec<crate::plugins::registry::WorkbenchPluginView>,
}

#[tauri::command]
pub fn get_bootstrap_state(
    state: State<'_, Arc<AppState>>,
    compact: Option<bool>,
) -> Result<BootstrapState, String> {
    let running_ids = state.running_ids();
    let lib = state.library.read().or_recover();
    let compact_profiles = compact == Some(true) && lib.profiles.len() >= 32;
    let profiles = serde_json::value::to_raw_value(&super::bootstrap::Rows {
        profiles: &lib.profiles,
        base: compact_profiles.then_some(&lib.prefs.quick),
    })
    .map_err(err)?;
    let projects = lib.project_summaries(&running_ids);
    let routes = lib.routes.iter().map(|r| r.view()).collect();
    let accounts = lib.accounts.iter().map(|a| a.masked()).collect();
    let extensions = lib.extensions.clone();
    let templates = lib.templates.iter().map(|t| t.masked()).collect();
    let prefs = lib.prefs.masked();
    drop(lib);
    let workbench_plugins = state.workbench.read().or_recover().plugin_views();

    Ok(BootstrapState {
        compact_profiles,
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
        activities: state.activities.lock().or_recover().clone(),
        unread_activities: state.unread_activities.load(Ordering::Relaxed),
        control_api: state.control_api_status(),
        dpapi: state.dpapi_status(),
        recovery: state.recovery.lock().or_recover().clone(),
        fingerprint_presets: fingerprint::ui_presets(),
        workbench_plugins,
    })
}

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
        if prefs.quick.proxy == KEEP_PROXY_SENTINEL {
            prefs.quick.proxy = lib.prefs.quick.proxy.clone();
        }
        prefs.check().map_err(err)?;
        let changed = lib.prefs.engine_paths != prefs.engine_paths
            || lib.prefs.active_kernels != prefs.active_kernels;
        lib.prefs = prefs;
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
    let _ = win.with_webview(|view| {
        // SAFETY: runs on the controller's thread. TrySuspend itself rejects
        // requests if visibility has changed. Old runtimes keep LOW policy.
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
            crate::webview_memory(&win, true);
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
        crate::webview_memory(&win, true);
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

#[tauri::command]
pub fn copy_to_clipboard(text: String) -> Result<(), String> {
    win32_layout::set_clipboard_text(&text).map_err(err)
}

#[tauri::command]
pub fn list_activities(state: State<'_, Arc<AppState>>) -> Vec<ActivityEntry> {
    state.activities.lock().or_recover().clone()
}

#[tauri::command]
pub fn clear_activities(state: State<'_, Arc<AppState>>) {
    state.activities.lock().or_recover().clear();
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
    let lib = state.library.read().or_recover();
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
        let mut lib = state.library.write().or_recover();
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
        let mut lib = state.library.write().or_recover();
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
        let lib = state.library.read().or_recover();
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
    let lib = state.library.read().or_recover();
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
        let mut lib = state.library.write().or_recover();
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
    analyze_storage_at_with_extra_kernels(data_dir, profile_meta, running_ids, 0)
}

pub fn analyze_storage_at_with_extra_kernels(
    data_dir: &Path,
    profile_meta: &HashMap<u32, (String, bool)>,
    running_ids: &HashSet<u32>,
    extra_kernels_bytes: u64,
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
        .saturating_add(dir_size_bytes(&data_dir.join("kernel-cache")))
        .saturating_add(extra_kernels_bytes);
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
    let installed_kernels = state.installed_kernels();
    let profile_meta: HashMap<u32, (String, bool)> = {
        let lib = state.library.read().or_recover();
        lib.profiles
            .iter()
            .map(|p| (p.id, (p.config.name.clone(), p.trashed > 0 || p.archived)))
            .collect()
    };
    tokio::task::spawn_blocking(move || {
        let local_engines = data_dir.join("engines");
        let local_engines_canon = fs::canonicalize(&local_engines).ok();
        let mut seen_kernel_dirs: HashSet<PathBuf> = HashSet::new();
        let mut extra_kernels_bytes = 0u64;
        for k in &installed_kernels {
            let exe_path = Path::new(&k.executable);
            if !exe_path.exists() {
                continue;
            }
            let canon = fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf());
            if let Some(ref le) = local_engines_canon
                && canon.starts_with(le)
            {
                continue;
            }
            if canon.starts_with(&local_engines) {
                continue;
            }
            let dir_key = canon
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| canon.clone());
            if !seen_kernel_dirs.insert(dir_key.clone()) {
                continue;
            }
            let sz = if k.disk_size_bytes > 0 {
                k.disk_size_bytes
            } else {
                dir_size_bytes(&dir_key)
            };
            extra_kernels_bytes = extra_kernels_bytes.saturating_add(sz);
        }
        analyze_storage_at_with_extra_kernels(
            &data_dir,
            &profile_meta,
            &running_ids,
            extra_kernels_bytes,
        )
    })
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

#[tauri::command]
pub async fn compact_database(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<CompactDatabaseReport, String> {
    let state_arc = Arc::clone(&state);
    let report = tokio::task::spawn_blocking(move || -> Result<CompactDatabaseReport, String> {
        let mut storage = state_arc.storage.lock().or_recover();
        let (before_bytes, after_bytes, compacted) = storage.compact_database().map_err(err)?;
        let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) =
            storage.verify_redb_dpapi_health();
        drop(storage);
        if !redb_ok {
            return Err("数据库紧缩后完整性校验失败".into());
        }
        Ok(CompactDatabaseReport {
            before_bytes,
            after_bytes,
            freed_bytes: before_bytes.saturating_sub(after_bytes),
            compacted,
            redb_ok,
            dpapi_checked,
            dpapi_healthy,
            dpapi_corrupted,
        })
    })
    .await
    .map_err(|e| format!("数据库紧缩任务异常：{e}"))??;

    let before_mb = (report.before_bytes as f64) / (1024.0 * 1024.0);
    let after_mb = (report.after_bytes as f64) / (1024.0 * 1024.0);
    let freed_mb = (report.freed_bytes as f64) / (1024.0 * 1024.0);
    state.log_activity(
        Some(&app),
        "success",
        "已完成 redb 核心数据库在线紧缩",
        format!(
            "{before_mb:.2} MB → {after_mb:.2} MB（释放 {freed_mb:.2} MB · DPAPI {}/{} 正常）",
            report.dpapi_healthy, report.dpapi_checked
        ),
    );
    Ok(report)
}

#[tauri::command]
pub async fn run_integrity_health_check(
    state: State<'_, Arc<AppState>>,
) -> Result<IntegrityHealthReport, String> {
    let state_arc = Arc::clone(&state);
    tokio::task::spawn_blocking(move || {
        let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) = state_arc
            .storage
            .lock()
            .or_recover()
            .verify_redb_dpapi_health();
        let lib = state_arc.library.read().or_recover();
        inspect_library_integrity(
            &lib,
            &state_arc.data_dir,
            redb_ok,
            dpapi_checked,
            dpapi_healthy,
            dpapi_corrupted,
        )
    })
    .await
    .map_err(|e| format!("数据完整性体检失败：{e}"))
}

#[tauri::command]
pub async fn repair_integrity_issues(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<IntegrityRepairReport, String> {
    let state_arc = Arc::clone(&state);
    let running_ids = state.running_ids();
    let (
        removed_missing_extensions,
        cleaned_dangling_refs,
        removed_orphan_dirs,
        freed_bytes,
        report_after,
    ) = tokio::task::spawn_blocking(move || -> Result<_, String> {
        let removed_missing_extensions: usize;
        let mut cleaned_dangling_refs = 0usize;
        let valid_profile_ids: HashSet<u32>;

        {
            let mut lib = state_arc.library.write().or_recover();

            // 1. Remove missing-folder extension registrations
            let before_ext = lib.extensions.len();
            lib.extensions
                .retain(|e| !e.path.trim().is_empty() && Path::new(&e.path).is_dir());
            removed_missing_extensions = before_ext.saturating_sub(lib.extensions.len());

            let valid_ext_ids: HashSet<String> =
                lib.extensions.iter().map(|e| e.id.clone()).collect();
            let existing_groups: HashSet<String> = lib.groups.iter().cloned().collect();
            valid_profile_ids = lib.profiles.iter().map(|p| p.id).collect();

            // 2. Clean dangling extensionIds, missing group registrations & corrupted proxy URLs
            let mut groups_to_add = Vec::new();
            for p in &mut lib.profiles {
                let before_ids = p.config.extension_ids.len();
                p.config
                    .extension_ids
                    .retain(|eid| valid_ext_ids.contains(eid));
                cleaned_dangling_refs += before_ids.saturating_sub(p.config.extension_ids.len());

                if !p.config.group.is_empty() && !existing_groups.contains(&p.config.group) {
                    groups_to_add.push(p.config.group.clone());
                    cleaned_dangling_refs += 1;
                }
                if !p.config.proxy.is_empty()
                    && crate::network::address::proxy_arg(&p.config.proxy).is_err()
                {
                    p.config.proxy.clear();
                    cleaned_dangling_refs += 1;
                }
            }
            for g in groups_to_add {
                lib.ensure_group(&g);
            }

            // 3. Unlink accounts pointing to deleted profiles (keeps account + encrypted secrets intact)
            for acc in &mut lib.accounts {
                if acc.profile_id > 0 && !valid_profile_ids.contains(&acc.profile_id) {
                    acc.profile_id = 0;
                    cleaned_dangling_refs += 1;
                }
            }
        }

        // 4. Safely remove orphan sessions/<id> dirs with no matching profile & not running
        let mut removed_orphan_dirs = 0usize;
        let mut freed_bytes = 0u64;
        let sessions_root = state_arc.data_dir.join("sessions");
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
                if !valid_profile_ids.contains(&pid) && !running_ids.contains(&pid) {
                    let sz = dir_size_bytes(&path);
                    if fs::remove_dir_all(&path).is_ok() {
                        removed_orphan_dirs += 1;
                        freed_bytes = freed_bytes.saturating_add(sz);
                    }
                }
            }
        }

        state_arc.persist().map_err(err)?;

        let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) = state_arc
            .storage
            .lock()
            .or_recover()
            .verify_redb_dpapi_health();
        let lib = state_arc.library.read().or_recover();
        let report_after = inspect_library_integrity(
            &lib,
            &state_arc.data_dir,
            redb_ok,
            dpapi_checked,
            dpapi_healthy,
            dpapi_corrupted,
        );
        Ok((
            removed_missing_extensions,
            cleaned_dangling_refs,
            removed_orphan_dirs,
            freed_bytes,
            report_after,
        ))
    })
    .await
    .map_err(|e| format!("安全修复执行失败：{e}"))??;

    state.emit_state_changed(Some(&app), "repair_integrity");
    state.log_activity(
        Some(&app),
        "success",
        "已完成数据完整性一键安全修复",
        format!(
            "清理 {removed_missing_extensions} 个缺失扩展、{cleaned_dangling_refs} 处悬挂引用、{removed_orphan_dirs} 个孤立会话目录"
        ),
    );
    Ok(IntegrityRepairReport {
        removed_missing_extensions,
        cleaned_dangling_refs,
        removed_orphan_dirs,
        freed_bytes,
        report_after,
    })
}

#[tauri::command]
pub fn export_activity_logs(
    state: State<'_, Arc<AppState>>,
    format: String,
    dest_path: Option<String>,
) -> Result<String, String> {
    let entries: Vec<ActivityEntry> = state
        .activities
        .lock()
        .or_recover()
        .iter()
        .map(|a| ActivityEntry {
            id: a.id,
            at: a.at,
            level: a.level.clone(),
            message: redact_log_field(&a.message),
            detail: redact_log_field(&a.detail),
        })
        .collect();

    let output = if format.eq_ignore_ascii_case("csv") {
        let mut csv = String::from("\u{feff}id,timestamp,level,message,detail\n");
        for e in &entries {
            csv.push_str(&format!(
                "{},{},{},{},{}\n",
                e.id,
                e.at,
                csv_escape(&e.level),
                csv_escape(&e.message),
                csv_escape(&e.detail)
            ));
        }
        csv
    } else {
        serde_json::to_string_pretty(&serde_json::json!({
            "format": "LumaBrowse/activity-log-v1",
            "sanitized": true,
            "exportedAt": now(),
            "count": entries.len(),
            "entries": entries,
        }))
        .map_err(err)?
    };

    if let Some(dest) = dest_path.filter(|s| !s.trim().is_empty()) {
        fs::write(&dest, &output).map_err(err)?;
    }
    Ok(output)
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

    #[test]
    fn integrity_check_and_log_redaction() {
        let dir = std::env::temp_dir().join(format!("luma-v211-integrity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sessions").join("9999")).unwrap();
        fs::write(
            dir.join("sessions").join("9999").join("junk.bin"),
            vec![1u8; 4096],
        )
        .unwrap();

        let mut lib = crate::core::model::Library::empty();
        let ids = lib
            .save_profile(
                0,
                ProfileConfig {
                    name: "体检测试窗".into(),
                    note: "第一行备注\n第二行交接".into(),
                    extension_ids: vec!["ext-missing".into()],
                    ..Default::default()
                },
                1,
            )
            .unwrap();
        assert_eq!(
            lib.get(ids[0]).unwrap().config.note,
            "第一行备注\n第二行交接"
        );
        lib.extensions.push(crate::extensions::hub::ExtensionEntry {
            id: "ext-missing".into(),
            name: "丢失目录扩展".into(),
            version: "1.0".into(),
            description: String::new(),
            path: dir.join("does_not_exist").display().to_string(),
            group: String::new(),
            source: "folder".into(),
            added: 1,
        });

        let rep = inspect_library_integrity(&lib, &dir, true, 2, 2, 0);
        assert!(!rep.healthy);
        assert_eq!(rep.missing_extensions_count, 1);
        assert_eq!(rep.dangling_refs_count, 1);
        assert_eq!(rep.orphan_session_dirs_count, 1);
        assert_eq!(rep.orphan_session_bytes, 4096);

        let redacted = redact_log_field(
            "Bearer tok_first_111 http://secretUser:secretPass@1.2.3.4:8080 Bearer tok_second_222 dpapi:v1:AAA111",
        );
        assert!(!redacted.contains("secretPass"));
        assert!(!redacted.contains("tok_first_111"));
        assert!(!redacted.contains("tok_second_222"));
        assert!(!redacted.contains("AAA111"));
        assert_eq!(redacted.matches("Bearer [REDACTED]").count(), 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
