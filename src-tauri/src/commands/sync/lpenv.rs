//! Export, preview and import encrypted environment bundles.

use super::events::emit_sync_changed;
use crate::browser::{cdp, cookies};
use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    model::now_ms,
    storage::{RestorePlan, atomic_write},
};
use crate::sync::{
    payload::{
        BUNDLE_SCHEMA_V2, EnvironmentBudget, LpenvBundle, LpenvImportReport, LpenvPreviewReport,
        PullModules, build_env_payload, commit_lpenv_bundle, decrypt_lpenv_bundle,
        encrypt_lpenv_bundle, preview_lpenv_bundle,
    },
    rpc::harvest_profile_cookies_and_tabs,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{AppHandle, State};

const PREVIEW_TTL: Duration = Duration::from_secs(15 * 60);

fn operation(state: &AppState) -> Result<tokio::sync::OwnedSemaphorePermit, String> {
    state
        .sync
        .offline_operations
        .clone()
        .try_acquire_owned()
        .map_err(|_| "正在处理其他加密包，请稍后再试".to_owned())
}

fn preview_id(path: &str, raw: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(path.len().to_le_bytes())
        .chain_update(path.as_bytes())
        .chain_update(raw)
        .finalize()
        .into()
}

fn check_preview(
    saved: Option<([u8; 32], Instant)>,
    path: &str,
    raw: &[u8],
    now: Instant,
) -> Result<(), String> {
    if let Some((digest, at)) = saved
        && now.saturating_duration_since(at) < PREVIEW_TTL
        && digest == preview_id(path, raw)
    {
        Ok(())
    } else {
        Err("加密包已变更或预览已失效，请重新预览".into())
    }
}

fn import_verified(
    state: &AppState,
    bundle: &LpenvBundle,
    selection: &[String],
) -> Result<LpenvImportReport, String> {
    // Match cloud restore's ordering. A failed merge, DPAPI encode or journal
    // commit leaves readers on the previous library and no live cookie writes.
    let writer = state.writer.reserve();
    let transaction = state.library.reserve();
    let mut next = state.library.read().or_recover().clone();
    let (report, batches) = commit_lpenv_bundle(&mut next, bundle, selection).map_err(err)?;
    let stripes = cookies::lock_queues(batches.iter().map(|(id, _)| *id));
    let mut plan = RestorePlan {
        id: uuid::Uuid::new_v4().to_string(),
        files: vec![],
    };
    for (id, items) in &batches {
        let (bytes, result) = cookies::prepare(&state.data_dir, *id, items).map_err(err)?;
        if result.count() != items.len() {
            return Err("Cookie 暂存容量不足或格式错误，未导入".into());
        }
        plan.add(format!("pending_cookies/{id}.dpapi"), bytes)
            .map_err(err)?;
    }
    let status = state
        .storage
        .with(|db| db.commit_offline_restore(&next, plan, None))
        .map_err(err)?;
    if status != "Committed" {
        return Err(if status == "RetryRequired" {
            "导入中断，请重启后重新预览".into()
        } else {
            "导入失败，已回滚".into()
        });
    }
    *transaction.write() = next;
    drop((stripes, transaction));
    let saved = state.library.read().or_recover().clone();
    state.sync.auto_cloud.library_changed(&saved);
    drop((saved, writer));
    // Live delivery is deliberately last. Offline and failed targets keep
    // their durable queue for the next launch.
    for (id, _) in batches {
        let port = state
            .sessions
            .lock()
            .or_recover()
            .get(&id)
            .and_then(|s| s.cdp_port);
        if let Some(port) = port
            && cookies::deliver(&state.data_dir, id, |items| cdp::set_cookies(port, items)).is_err()
        {
            state.log_activity(
                None,
                "warn",
                format!("窗口 #{id} 的 Cookie 已加密暂存"),
                "下次打开窗口时重试",
            );
        }
    }
    Ok(report)
}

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
    if profile_ids.len() > crate::core::limits::MAX_PROFILES
        || profile_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != profile_ids.len()
    {
        return Err("导出列表包含重复环境或超过窗口上限".into());
    }
    let clean_path = output_path.trim().to_owned();
    if clean_path.is_empty() {
        return Err("导出文件路径不能为空".into());
    }
    let use_armor = armored.unwrap_or(false);
    let state_arc = state.inner().clone();
    let permit = operation(&state_arc)?;

    let report = tokio::task::spawn_blocking(move || -> Result<LpenvExportReport, String> {
        let _permit = permit;
        let mut envs = Vec::with_capacity(profile_ids.len());
        let mut budget = EnvironmentBudget::default();
        let mut total_cookies = 0usize;
        let mut total_vault = 0usize;

        for &pid in &profile_ids {
            let (_, cookies, tabs) = harvest_profile_cookies_and_tabs(&state_arc, pid);
            let lib = state_arc.library.read().or_recover();
            let p = lib.get(pid).map_err(err)?;
            let payload = build_env_payload(&lib, p, &cookies, &tabs, PullModules::all());
            drop(lib);
            budget
                .account(&payload)
                .map_err(|_| "加密包原始数据超过 32 MiB，请分批导出")?;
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
    let permit = operation(&state_arc)?;
    tokio::task::spawn_blocking(move || -> Result<LpenvPreviewReport, String> {
        let _permit = permit;
        *state_arc.sync.offline_preview.lock().or_recover() = None;
        let raw = crate::sync::payload::read_bundle(input_path.trim())
            .map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;
        let report = preview_lpenv_bundle(&state_arc.library.read().or_recover(), &bundle);
        *state_arc.sync.offline_preview.lock().or_recover() =
            Some((preview_id(input_path.trim(), &raw), Instant::now()));
        Ok(report)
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
    let permit = operation(&state_arc)?;
    let report = tokio::task::spawn_blocking(move || -> Result<LpenvImportReport, String> {
        let _permit = permit;
        let preview = state_arc.sync.offline_preview.lock().or_recover().take();
        let raw = crate::sync::payload::read_bundle(input_path.trim())
            .map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        check_preview(preview, input_path.trim(), &raw, Instant::now())?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;
        drop(raw);
        import_verified(&state_arc, &bundle, &selected_uuids)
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_requires_same_bytes_path_and_fresh_single_use_ticket() {
        let now = Instant::now();
        let mut token = Some((preview_id("a", b"before"), now));
        assert!(check_preview(token, "a", b"after", now).is_err());
        assert!(check_preview(token, "b", b"before", now).is_err());
        assert!(check_preview(token, "a", b"before", now + PREVIEW_TTL).is_err());
        assert!(check_preview(token.take(), "a", b"before", now).is_ok());
        assert!(check_preview(token.take(), "a", b"before", now).is_err());
    }

    #[test]
    fn offline_queue_error_leaves_memory_and_storage_unchanged() -> crate::core::Result<()> {
        use crate::sync::payload::SyncedCookie;
        use std::fs;
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root)?;
        let state = AppState::init(root.clone(), root.clone())?;
        let (id, before, mut env) = {
            let lib = state.library.read().or_recover();
            let profile = &lib.profiles[0];
            (
                profile.id,
                profile.config.name.clone(),
                build_env_payload(&lib, profile, &[], &[], PullModules::all()),
            )
        };
        env.identity.name = "local-committed".into();
        env.cookies.push(SyncedCookie {
            name: "fixture".into(),
            value: "ok".into(),
            domain: "example.org".into(),
            host_only: true,
            path: "/".into(),
            ..Default::default()
        });
        let mut bundle = LpenvBundle {
            ai_quota_pool: None,
            vault: vec![],
            workbench: None,
            schema: BUNDLE_SCHEMA_V2.into(),
            exported_at_ms: now_ms(),
            environments: vec![env],
        };
        let queued = root.join(format!("pending_cookies/{id}.dpapi"));
        fs::create_dir_all(queued.parent().ok_or("missing queue parent")?)?;
        fs::write(&queued, b"invalid-local-fixture")?;
        assert!(import_verified(&state, &bundle, &[]).is_err());
        assert_eq!(
            state.library.read().or_recover().get(id)?.config.name,
            before
        );
        assert_eq!(
            state
                .storage
                .with(|db| db.load_library())?
                .get(id)?
                .config
                .name,
            before
        );
        assert_eq!(fs::read(&queued)?, b"invalid-local-fixture");
        fs::remove_file(queued)?;
        bundle.environments[0].cookies.clear();
        let report = import_verified(&state, &bundle, &[])?;
        assert_eq!(report.updated_profiles, 1);
        assert_eq!(
            state.library.read().or_recover().get(id)?.config.name,
            "local-committed"
        );
        assert_eq!(
            state
                .storage
                .with(|db| db.load_library())?
                .get(id)?
                .config
                .name,
            "local-committed"
        );
        drop(state);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
