//! Settings transfer, legacy migration and per-profile backup or restore.

use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    model::{BackupPreview, Bundle, ProfileBackup, ProfileConfig, ProfileView, now},
    storage::{MigrationReport, default_v12_profiles_path, import_v12_into_library},
    vault,
};
use std::{fs, path::PathBuf, sync::Arc};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn export_settings_json(
    state: State<'_, Arc<AppState>>,
    dest_path: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let lib = state.library.read().or_recover();
        let json = lib.export_settings_json().map_err(err)?;
        let count = lib.profiles.iter().filter(|p| !p.archived).count();
        fs::write(&dest_path, json).map_err(err)?;
        Ok(count)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_settings_preview(raw_text: String) -> Result<Vec<ProfileConfig>, String> {
    tokio::task::spawn_blocking(move || {
        let bundle = Bundle::read(&raw_text).map_err(err)?;
        Ok(bundle.profiles)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_settings_commit(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    raw_text: String,
) -> Result<Vec<u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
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
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_v12_data(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    source_path: Option<String>,
) -> Result<MigrationReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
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
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn export_profile_backup(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    dest_path: String,
    encrypt: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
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
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn preview_profile_backup(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    source_path: String,
) -> Result<BackupPreview, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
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
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn restore_profile_backup(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    source_path: String,
) -> Result<ProfileView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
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
    })
    .await
    .map_err(err)?
}
