//! Online database compaction, health checks and consistency repair.

use super::reports::{CompactDatabaseReport, IntegrityHealthReport, IntegrityRepairReport};
use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    integrity::{dir_size_bytes, inspect_library_integrity},
};
use std::{collections::HashSet, fs, path::Path, sync::Arc};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn compact_database(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<CompactDatabaseReport, String> {
    let state_arc = Arc::clone(&state);
    let report = tokio::task::spawn_blocking(move || -> Result<CompactDatabaseReport, String> {
        let (
            (before_bytes, after_bytes, compacted),
            (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted),
        ) = state_arc
            .storage
            .with(|db| {
                db.compact_database()
                    .map(|report| (report, db.verify_redb_dpapi_health()))
            })
            .map_err(err)?;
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
        let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) =
            state_arc.storage.with(|db| db.verify_redb_dpapi_health());
        inspect_library_integrity(
            &state_arc.library,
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
    let (
        removed_missing_extensions,
        cleaned_dangling_refs,
        removed_orphan_dirs,
        freed_bytes,
        report_after,
    ) = tokio::task::spawn_blocking(move || -> Result<_, String> {
        let maintenance = state_arc.cache_gate.reserve();
        let mut running_ids = state_arc.running_ids();
        running_ids.extend(
            state_arc
                .opening_profiles
                .lock()
                .or_recover()
                .iter()
                .copied(),
        );
        let transaction = state_arc.library.reserve();
        let removed_missing_extensions: usize;
        let mut cleaned_dangling_refs = 0usize;
        let valid_profile_ids: HashSet<u32>;

        {
            let mut lib = state_arc.library.read().or_recover().clone();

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
            *transaction.write() = lib;
        }

        // 4. Safely remove orphan sessions/<id> dirs with no matching profile & not running
        let mut removed_orphan_dirs = 0usize;
        let mut freed_bytes = 0u64;
        let sessions_root =
            crate::core::paths::managed(&state_arc.data_dir, Path::new("sessions")).map_err(err)?;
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
                if crate::core::paths::plain_or_absent(&path).is_ok()
                    && !valid_profile_ids.contains(&pid)
                    && !running_ids.contains(&pid)
                {
                    let sz = dir_size_bytes(&path);
                    if fs::remove_dir_all(&path).is_ok() {
                        removed_orphan_dirs += 1;
                        freed_bytes = freed_bytes.saturating_add(sz);
                    }
                }
            }
        }

        drop((transaction, maintenance));
        state_arc.persist().map_err(err)?;

        let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) =
            state_arc.storage.with(|db| db.verify_redb_dpapi_health());
        let report_after = inspect_library_integrity(
            &state_arc.library,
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
