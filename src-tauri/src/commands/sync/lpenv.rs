//! Export, preview and import encrypted environment bundles.

use super::events::emit_sync_changed;
use crate::commands::err;
use crate::core::{RecoverLock, context::AppState, model::now_ms, storage::atomic_write};
use crate::sync::{
    payload::{
        BUNDLE_SCHEMA_V2, LpenvBundle, LpenvImportReport, LpenvPreviewReport, PullModules,
        build_env_payload, commit_lpenv_bundle, decrypt_lpenv_bundle, encrypt_lpenv_bundle,
        preview_lpenv_bundle,
    },
    rpc::{apply_cookies_to_profile, harvest_profile_cookies_and_tabs},
};
use serde::Serialize;
use std::{path::Path, sync::Arc};
use tauri::{AppHandle, State};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LpenvExportReport {
    pub output_path: String,
    pub environment_count: usize,
    pub total_cookies: usize,
    pub total_vault_entries: usize,
    pub bytes_written: usize,
    pub armored: bool,
}

#[tauri::command]
pub async fn sync_export_lpenv(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_ids: Vec<u32>,
    output_path: String,
    passphrase: Option<String>,
    recipient_x25519: Option<String>,
    armored: Option<bool>,
) -> Result<LpenvExportReport, String> {
    let passphrase = zeroize::Zeroizing::new(passphrase);
    if profile_ids.is_empty() {
        return Err("请至少选择一个要导出的浏览器环境".into());
    }
    let clean_path = output_path.trim().to_owned();
    if clean_path.is_empty() {
        return Err("导出文件路径不能为空".into());
    }
    let use_armor = armored.unwrap_or(false);
    let state_arc = state.inner().clone();

    let report = tokio::task::spawn_blocking(move || -> Result<LpenvExportReport, String> {
        let mut envs = Vec::with_capacity(profile_ids.len());
        let mut total_cookies = 0usize;
        let mut total_vault = 0usize;

        for &pid in &profile_ids {
            let (_, cookies, tabs) = harvest_profile_cookies_and_tabs(&state_arc, pid);
            let lib = state_arc.library.read().or_recover();
            let p = lib.get(pid).map_err(err)?;
            let payload = build_env_payload(&lib, p, &cookies, &tabs, PullModules::all());
            total_cookies += payload.cookies.len();
            total_vault += payload.vault.len();
            envs.push(payload);
        }

        let bundle = LpenvBundle {
            ai_quota_pool: None,
            vault: vec![],
            workbench: None,
            schema: BUNDLE_SCHEMA_V2.to_owned(),
            exported_at_ms: now_ms(),
            environments: envs,
        };
        let encrypted = encrypt_lpenv_bundle(
            &bundle,
            passphrase.as_deref(),
            recipient_x25519.as_deref(),
            use_armor,
        )
        .map_err(err)?;
        atomic_write(Path::new(&clean_path), &encrypted).map_err(err)?;

        Ok(LpenvExportReport {
            output_path: clean_path,
            environment_count: bundle.environments.len(),
            total_cookies,
            total_vault_entries: total_vault,
            bytes_written: encrypted.len(),
            armored: use_armor,
        })
    })
    .await
    .map_err(|e| e.to_string())??;

    state.log_activity(
        Some(&app),
        "success",
        format!(
            "已导出 {} 个环境至 .lpenv 加密包（age v1）",
            report.environment_count
        ),
        format!(
            "Cookie {} 条 · 账号 {} 条 · {} KB",
            report.total_cookies,
            report.total_vault_entries,
            (report.bytes_written / 1024).max(1)
        ),
    );
    Ok(report)
}

#[tauri::command]
pub async fn sync_preview_lpenv(
    state: State<'_, Arc<AppState>>,
    input_path: String,
    passphrase: Option<String>,
    identity_x25519: Option<String>,
) -> Result<LpenvPreviewReport, String> {
    let passphrase = zeroize::Zeroizing::new(passphrase);
    let identity_x25519 = zeroize::Zeroizing::new(identity_x25519);
    let state_arc = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<LpenvPreviewReport, String> {
        let raw = crate::sync::payload::read_bundle(input_path.trim())
            .map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;
        let lib = state_arc.library.read().or_recover();
        Ok(preview_lpenv_bundle(&lib, &bundle))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sync_import_lpenv(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input_path: String,
    passphrase: Option<String>,
    identity_x25519: Option<String>,
    selected_uuids: Vec<String>,
) -> Result<LpenvImportReport, String> {
    let passphrase = zeroize::Zeroizing::new(passphrase);
    let identity_x25519 = zeroize::Zeroizing::new(identity_x25519);
    let state_arc = state.inner().clone();
    let report = tokio::task::spawn_blocking(move || -> Result<LpenvImportReport, String> {
        let raw = crate::sync::payload::read_bundle(input_path.trim())
            .map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;

        let (report, cookies_per_profile) = {
            let mut lib = state_arc.library.write().or_recover();
            commit_lpenv_bundle(&mut lib, &bundle, &selected_uuids).map_err(err)?
        };

        for (pid, cookie_items) in cookies_per_profile {
            if apply_cookies_to_profile(&state_arc, pid, &cookie_items)? != cookie_items.len() {
                return Err("Cookie 暂存容量不足，部分未导入".into());
            }
        }

        state_arc.persist().map_err(err)?;
        Ok(report)
    })
    .await
    .map_err(|e| e.to_string())??;

    state.emit_state_changed(Some(&app), "sync_import_lpenv");
    emit_sync_changed(&app, "lpenv_imported");
    state.log_activity(
        Some(&app),
        "success",
        format!(
            "已从 .lpenv 导入：新增 {} / 更新 {} 个环境",
            report.created_profiles, report.updated_profiles
        ),
        format!(
            "Cookie {} 条 · 账号 +{}/~{}/冲突 {}",
            report.cookies_staged, report.vault.added, report.vault.updated, report.vault.conflicts
        ),
    );
    Ok(report)
}
