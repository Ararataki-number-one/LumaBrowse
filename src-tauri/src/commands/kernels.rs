use crate::browser::{
    engine_manager::{self, CatalogKernel, InstalledKernel},
    engines::DetectedEngine,
};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{
    context::AppState,
    model::{local_path, normalize_runtime, now},
};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn list_detected_engines(state: State<'_, Arc<AppState>>) -> Vec<DetectedEngine> {
    state.detected_engines()
}

#[tauri::command]
pub fn list_installed_kernels(state: State<'_, Arc<AppState>>) -> Vec<InstalledKernel> {
    state.installed_kernels()
}

#[tauri::command]
pub async fn fetch_kernel_catalog(
    state: State<'_, Arc<AppState>>,
    force_refresh: bool,
) -> Result<Vec<CatalogKernel>, String> {
    if !force_refresh
        && let Some((ts, cached)) = state.catalog_cache.lock().or_recover().clone()
        && now().saturating_sub(ts) < 600
    {
        return Ok(cached);
    }
    let list = engine_manager::fetch_catalog_live().await;
    *state.catalog_cache.lock().or_recover() = Some((now(), list.clone()));
    Ok(list)
}

#[tauri::command]
pub async fn install_kernel_from_catalog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    kernel: CatalogKernel,
) -> Result<InstalledKernel, String> {
    let cancel_token = Arc::new(AtomicBool::new(false));
    {
        let mut map = state.kernel_download_cancels.lock().or_recover();
        if let Some(prev) = map.insert(kernel.id.clone(), cancel_token.clone()) {
            prev.store(true, Ordering::Release);
        }
    }
    let app_clone = app.clone();
    let kid = kernel.id.clone();
    let result = engine_manager::install_from_url_async(
        &state.data_dir,
        &kernel,
        cancel_token.clone(),
        move |prog| {
            let _ = app_clone.emit(
                "kernel-download-progress",
                json!({
                    "kernelId": kid,
                    "percent": prog.percent,
                    "stage": prog.stage,
                    "downloadedBytes": prog.downloaded_bytes,
                    "totalBytes": prog.total_bytes,
                    "speedBytesPerSec": prog.speed_bytes_per_sec,
                    "etaSeconds": prog.eta_seconds,
                    "cancelled": false,
                    "done": prog.percent >= 100,
                }),
            );
        },
    )
    .await;

    state
        .kernel_download_cancels
        .lock()
        .or_recover()
        .remove(&kernel.id);

    let installed = result.map_err(|e| {
        let msg = e.to_string();
        let was_cancelled = cancel_token.load(Ordering::Acquire) || msg.contains("取消");
        let _ = app.emit(
            "kernel-download-progress",
            json!({
                "kernelId": kernel.id,
                "percent": 0,
                "stage": if was_cancelled { "已取消下载" } else { "安装失败" },
                "downloadedBytes": 0,
                "totalBytes": null,
                "speedBytesPerSec": 0,
                "etaSeconds": null,
                "cancelled": was_cancelled,
                "done": true,
                "error": if was_cancelled { serde_json::Value::Null } else { json!(msg) },
            }),
        );
        if was_cancelled {
            state.log_activity(
                Some(&app),
                "warn",
                format!("已取消下载内核 {}", kernel.name),
                "临时分片文件已自动清理",
            );
        }
        msg
    })?;

    // Auto-set newly installed Fingerprint-Chromium or Camoucat as active if family has no active selection yet
    {
        let mut lib = state.library.write().or_recover();
        if installed.is_fingerprint_patched
            || !lib.prefs.active_kernels.contains_key(&installed.family)
        {
            lib.prefs
                .active_kernels
                .insert(installed.family.clone(), installed.id.clone());
        }
    }
    let _ = state.persist();
    state.invalidate_engine_cache();
    state.emit_state_changed(Some(&app), "install_kernel");
    state.log_activity(
        Some(&app),
        "success",
        format!("已安装内核 {}", installed.name),
        &installed.version,
    );
    Ok(installed)
}

#[tauri::command]
pub fn cancel_kernel_download(
    state: State<'_, Arc<AppState>>,
    kernel_id: String,
) -> Result<bool, String> {
    if let Some(flag) = state
        .kernel_download_cancels
        .lock()
        .or_recover()
        .get(&kernel_id)
    {
        flag.store(true, Ordering::Release);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn install_kernel_from_zip(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    family: String,
    name: String,
    version: String,
    zip_path: String,
    expected_sha256: String,
) -> Result<InstalledKernel, String> {
    let fam = normalize_runtime(&family);
    let id = format!(
        "{}-{}",
        if name.to_ascii_lowercase().contains("fingerprint") {
            "fp-chromium"
        } else {
            &fam
        },
        version
            .chars()
            .map(
                |c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '-'
                }
            )
            .collect::<String>()
    );
    let data_dir = state.data_dir.clone();
    let zip = PathBuf::from(zip_path);
    let installed = tokio::task::spawn_blocking(move || {
        engine_manager::install_from_zip(
            &data_dir,
            &fam,
            &id,
            &name,
            &version,
            &zip,
            &expected_sha256,
            |_, _| {},
        )
    })
    .await
    .map_err(err)?
    .map_err(err)?;

    state.invalidate_engine_cache();
    state.emit_state_changed(Some(&app), "install_kernel_zip");
    Ok(installed)
}

#[tauri::command]
pub fn remove_installed_kernel(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    kernel_id: String,
) -> Result<(), String> {
    engine_manager::remove_installed(&state.data_dir, &kernel_id).map_err(err)?;
    {
        let mut lib = state.library.write().or_recover();
        lib.prefs.active_kernels.retain(|_, v| v != &kernel_id);
    }
    state.persist().map_err(err)?;
    state.invalidate_engine_cache();
    state.emit_state_changed(Some(&app), "remove_kernel");
    Ok(())
}

#[tauri::command]
pub fn set_active_kernel(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    family: String,
    kernel_id: String,
) -> Result<(), String> {
    let fam = normalize_runtime(&family);
    {
        let mut lib = state.library.write().or_recover();
        if kernel_id.trim().is_empty() {
            lib.prefs.active_kernels.remove(&fam);
        } else {
            lib.prefs.active_kernels.insert(fam, kernel_id);
        }
    }
    state.persist().map_err(err)?;
    state.invalidate_engine_cache();
    state.emit_state_changed(Some(&app), "set_active_kernel");
    Ok(())
}

#[tauri::command]
pub fn set_custom_engine_path(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    family: String,
    path: String,
) -> Result<Vec<DetectedEngine>, String> {
    let fam = normalize_runtime(&family);
    let clean = local_path(&path).map_err(err)?;
    if !clean.is_empty() && !std::path::Path::new(&clean).is_file() {
        return Err("指定的浏览器程序文件不存在".into());
    }
    {
        let mut lib = state.library.write().or_recover();
        if clean.is_empty() {
            lib.prefs.engine_paths.remove(&fam);
        } else {
            lib.prefs.engine_paths.insert(fam, clean);
        }
    }
    state.persist().map_err(err)?;
    state.invalidate_engine_cache();
    state.emit_state_changed(Some(&app), "set_engine_path");
    Ok(state.detected_engines())
}
