//! Settings transfer, legacy migration and per-profile backup or restore.

use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    limits::{BACKUP_LIMIT, MAX_BATCH},
    model::{BackupPreview, Bundle, Profile, ProfileBackup, ProfileConfig, ProfileView},
    storage::{MigrationReport, atomic_write, default_v12_profiles_path, import_v12_into_library},
    vault,
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{AppHandle, State};
use zeroize::Zeroizing;

#[tauri::command]
pub async fn export_settings_json(
    state: State<'_, Arc<AppState>>,
    dest_path: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let lib = state.library.read().or_recover();
        let json = lib.export_settings_json().map_err(err)?;
        let count = lib
            .profiles
            .iter()
            .filter(|p| !p.archived && p.trashed == 0)
            .take(MAX_BATCH)
            .count();
        drop(lib);
        atomic_write(Path::new(&dest_path), json.as_bytes()).map_err(err)?;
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
        let created = state
            .commit_library_import(move |lib| {
                let mut created = Vec::new();
                for cfg in bundle.profiles {
                    let ids = lib.save_profile(0, cfg, 1)?;
                    created.extend(ids);
                }
                Ok(created)
            })
            .map_err(err)?;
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
        let report = state
            .commit_library_import(|lib| import_v12_into_library(lib, &path))
            .map_err(err)?;
        state.emit_state_changed(Some(&app), "import_v12");
        state.log_activity(
            Some(&app),
            "success",
            format!(
                "已从 v1.2 迁移 {} 个窗口、{} 条代理、{} 个账号",
                report.imported_profiles, report.imported_routes, report.imported_accounts
            ),
            "",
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
        if output.len() > BACKUP_LIMIT {
            return Err("加密后的备份超过 32 MiB 导入上限".into());
        }
        atomic_write(Path::new(&dest_path), output.as_bytes()).map_err(err)?;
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
    tokio::task::spawn_blocking(move || preview(&state, profile_id, &source_path).map_err(err))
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
        let view = restore(&state, profile_id, &source_path).map_err(err)?;
        state.emit_state_changed(Some(&app), "restore_backup");
        Ok(view)
    })
    .await
    .map_err(err)?
}

fn read_backup(path: &str) -> crate::core::Result<Zeroizing<String>> {
    let raw = crate::core::paths::read_optional(Path::new(path), BACKUP_LIMIT)?
        .ok_or("未找到备份文件")?;
    Ok(Zeroizing::new(
        String::from_utf8(raw).map_err(|_| "备份不是 UTF-8 文本")?,
    ))
}

fn binding(path: &str, raw: &str, target: &Profile) -> crate::core::Result<[u8; 32]> {
    let mut digest = Sha256::new();
    digest.update(path.len().to_le_bytes());
    digest.update(path.as_bytes());
    digest.update(raw.len().to_le_bytes());
    digest.update(raw.as_bytes());
    serde_json::to_writer(&mut digest, target)?;
    Ok(digest.finalize().into())
}

fn preview(state: &AppState, id: u32, path: &str) -> crate::core::Result<BackupPreview> {
    state.backup_preview.lock().or_recover().take();
    let raw = read_backup(path)?;
    let (backup, encrypted) = ProfileBackup::read(&raw)?;
    let target = state.library.read().or_recover().get(id)?.clone();
    let changes = backup.diff(&target);
    *state.backup_preview.lock().or_recover() =
        Some((binding(path, &raw, &target)?, Instant::now()));
    Ok(BackupPreview {
        encrypted,
        exported_at: backup.exported_at,
        profile_name: backup.profile.config.name,
        changes,
    })
}

fn restore(state: &AppState, id: u32, path: &str) -> crate::core::Result<ProfileView> {
    let (expected, time) = state
        .backup_preview
        .lock()
        .or_recover()
        .take()
        .ok_or("请先预览该备份")?;
    let raw = read_backup(path)?;
    let (backup, _) = ProfileBackup::read(&raw)?;
    state.with_cache_access(|busy| {
        if busy.contains(&id) {
            return Err("请先关闭该窗口再恢复备份".into());
        }
        state.commit_library_import(|lib| {
            let p = lib.get_mut(id)?;
            if p.trashed != 0
                || p.archived
                || time.elapsed() >= Duration::from_secs(900)
                || binding(path, &raw, p)? != expected
            {
                return Err("备份或目标窗口已更改，或预览已过期，请重新预览".into());
            }
            let proxy = std::mem::take(&mut p.config.proxy);
            p.config = backup.profile.config;
            p.config.proxy = proxy;
            p.bookmarks = backup.profile.bookmarks;
            p.bookmark_titles = backup.profile.bookmark_titles;
            p.color = backup.profile.color;
            p.favorite = backup.profile.favorite;
            p.pinned = backup.profile.pinned;
            p.bump_sync_revision();
            Ok(p.view())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn changed_backup_or_target_requires_new_preview_and_never_imports_a_route()
    -> crate::core::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let mut profile = state.library.read().or_recover().profiles[0].clone();
        let id = profile.id;
        profile.config.name = "restored".into();
        let raw = ProfileBackup::export(&profile)?;
        let path = root.join("sample.json").to_string_lossy().into_owned();
        fs::write(&path, &raw)?;
        assert!(restore(&state, id, &path).is_err());
        preview(&state, id, &path)?;
        fs::write(&path, format!("{raw} "))?;
        assert!(restore(&state, id, &path).is_err());
        preview(&state, id, &path)?;
        let route = "http://127.0.0.1:18181";
        state.library.write().or_recover().get_mut(id)?.config.proxy = route.into();
        assert!(restore(&state, id, &path).is_err());
        preview(&state, id, &path)?;
        let saved = restore(&state, id, &path)?;
        assert_eq!(saved.config.name, "restored");
        assert_eq!(
            state
                .storage
                .with(|db| db.load_library())?
                .get(id)?
                .config
                .proxy,
            route
        );
        assert!(restore(&state, id, &path).is_err());
        let mut injected: serde_json::Value = serde_json::from_str(&raw)?;
        injected["profile"]["config"]["proxy"] = "http://127.0.0.1:19090".into();
        fs::write(&path, injected.to_string())?;
        assert!(preview(&state, id, &path).is_err());
        fs::File::create(&path)?.set_len(BACKUP_LIMIT as u64 + 1)?;
        assert!(preview(&state, id, &path).is_err());
        drop(state);
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
    #[test]
    fn rejected_import_leaves_memory_and_redb_unchanged() -> crate::core::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let n = state.library.read().or_recover().profiles.len();
        let result = state.commit_library_import::<()>(|lib| {
            lib.save_profile(
                0,
                ProfileConfig {
                    name: "candidate".into(),
                    ..Default::default()
                },
                1,
            )?;
            Err("second record rejected".into())
        });
        assert!(result.is_err());
        assert_eq!(state.library.read().or_recover().profiles.len(), n);
        assert_eq!(
            state.storage.with(|db| db.load_library())?.profiles.len(),
            n
        );
        drop(state);
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
}
