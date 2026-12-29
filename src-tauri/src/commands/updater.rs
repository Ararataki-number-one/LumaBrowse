//! Tauri IPC commands for LumaBrowse Portable In-App Auto-Updater.

use crate::core::RecoverLock;
use std::sync::{Arc, atomic::Ordering};

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

use crate::browser::win32_layout;
use crate::commands::err;
use crate::core::context::AppState;
use crate::core::model::now;
use crate::updater::{AppUpdateStatus, UpdaterEventEmitter};

pub fn tauri_updater_emitter(app: AppHandle) -> UpdaterEventEmitter {
    Arc::new(move |event: &str, payload: Value| {
        let _ = app.emit(event, payload);
    })
}

fn current_status(state: &AppState) -> AppUpdateStatus {
    let (auto_check, skipped, last_checked) = {
        let lib = state.library.read().or_recover();
        (
            lib.prefs.auto_check_updates,
            lib.prefs.skipped_update_version.clone(),
            lib.prefs.last_update_check_at,
        )
    };
    let running_count = state.running_ids().len();
    state.updater.status_snapshot(
        &state.exe_dir,
        auto_check,
        &skipped,
        last_checked,
        running_count,
    )
}

#[tauri::command]
pub async fn updater_get_status(
    state: State<'_, Arc<AppState>>,
) -> Result<AppUpdateStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || current_status(&state))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn updater_check_now(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<AppUpdateStatus, String> {
    let check_res = state.updater.check_now().await;
    let checked_at = now();
    {
        let mut lib = state.library.write().or_recover();
        lib.prefs.last_update_check_at = checked_at;
    }
    let writer = state.inner().clone();
    let _ = tokio::task::spawn_blocking(move || writer.persist()).await;
    state.emit_state_changed(Some(&app), "updater_checked");

    match check_res {
        Ok(manifest) => {
            let status = current_status(&state);
            if status.update_available {
                state.log_activity(
                    Some(&app),
                    "info",
                    format!("检测到新版本 v{}", manifest.version),
                    "可在「软件设置 → 软件更新」一键校验下载并安装",
                );
            }
            Ok(status)
        }
        Err(e) => Err(err(e)),
    }
}

#[tauri::command]
pub async fn updater_set_install_on_exit(
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<AppUpdateStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.updater.set_install_on_exit(enabled);
        current_status(&state)
    })
    .await
    .map_err(err)
}
#[tauri::command]
pub async fn updater_download_update(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<AppUpdateStatus, String> {
    let status = current_status(&state);
    if !status.update_available {
        return Err("当前已是最新版本，暂无可下载更新".into());
    }
    if status.download_state == "downloading" || status.download_state == "verifying" {
        return Ok(status);
    }

    let state_arc = state.inner().clone();
    let app_clone = app.clone();
    let emitter = tauri_updater_emitter(app.clone());
    let target_ver = status
        .available_update
        .as_ref()
        .map(|m| m.version.clone())
        .unwrap_or_default();

    state.log_activity(
        Some(&app),
        "info",
        format!("开始下载并校验 lulu浏览器 v{target_ver}"),
        "启用官方 HTTPS 域名白名单 + 整包与文件清单双重 SHA-256 校验",
    );

    tauri::async_runtime::spawn(async move {
        match state_arc
            .updater
            .download_and_stage(&state_arc.data_dir, Some(emitter))
            .await
        {
            Ok(_) => {
                state_arc.log_activity(
                    Some(&app_clone),
                    "success",
                    format!("lulu浏览器 v{target_ver} 更新包已通过双重 SHA-256 校验"),
                    "可在「软件设置」点击「立即重启并安装」完成便携覆盖升级",
                );
            }
            Err(e) => {
                state_arc.log_activity(
                    Some(&app_clone),
                    "warn",
                    format!("更新包下载或校验未完成（v{target_ver}）"),
                    e.to_string(),
                );
            }
        }
    });

    // Brief yield so the spawned task transitions download_state to "downloading" cleanly
    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    Ok(current_status(&state))
}

#[tauri::command]
pub async fn updater_cancel_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let cancelled = state.updater.cancel_active_download();
        if cancelled {
            state.log_activity(
                Some(&app),
                "info",
                "已请求取消更新下载",
                "正在清理临时分片文件",
            );
        }
        Ok(cancelled)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn updater_skip_version(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    version: String,
) -> Result<AppUpdateStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let clean = version
            .trim()
            .trim_start_matches(['v', 'V'])
            .chars()
            .take(64)
            .collect::<String>();
        {
            let mut lib = state.library.write().or_recover();
            lib.prefs.skipped_update_version = clean.clone();
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "updater_skip_version");
        if !clean.is_empty() {
            state.log_activity(Some(&app), "info", format!("已跳过更新版本 v{clean}"), "");
        }
        Ok(current_status(&state))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn updater_install_and_restart(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    close_running_profiles: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let (_staged_root, staged_ver) = state
            .updater
            .get_staged_info()
            .ok_or("未检测到已校验就绪的更新包，请先完成下载")?;

        let old_version = env!("CARGO_PKG_VERSION");

        if close_running_profiles {
            let _ = state.close_all_profiles(Some(&app));
        }

        state
            .updater
            .install_pending(&state.data_dir, &state.exe_dir, true)
            .map_err(err)?;

        state.log_activity(
            Some(&app),
            "success",
            format!("正在应用便携热替换更新 v{old_version} → v{staged_ver}"),
            "支持异常自动回滚至原版本",
        );

        state.force_quit.store(true, Ordering::SeqCst);
        state
            .keep_profiles_on_exit
            .store(!close_running_profiles, Ordering::SeqCst);
        if close_running_profiles {
            state.shutdown_all();
        } else {
            state.shutdown_manager_keep_profiles();
        }

        if !win32_layout::background_test_mode() {
            app.exit(0);
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn updater_open_staged_dir(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let target = state
            .updater
            .get_staged_info()
            .map(|(p, _)| p)
            .unwrap_or_else(|| state.data_dir.join("updates"));
        let _ = std::fs::create_dir_all(&target);
        if win32_layout::background_test_mode() {
            return Ok(());
        }
        std::process::Command::new("explorer.exe")
            .arg(&target)
            .spawn()
            .map_err(err)?;
        Ok(())
    })
    .await
    .map_err(err)?
}
