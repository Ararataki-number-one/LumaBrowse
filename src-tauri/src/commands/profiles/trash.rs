use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeTrashReport {
    pub purged_count: usize,
    pub freed_bytes: u64,
}

use crate::core::{integrity::dir_size_bytes, paths::managed};

#[tauri::command]
pub async fn purge_trashed_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Option<Vec<u32>>,
) -> Result<PurgeTrashReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _maintenance = state.cache_gate.reserve();
        let mut running = state.running_ids();
        running.extend(state.opening_profiles.lock().or_recover().iter().copied());
        let targets: Vec<u32> = {
            let lib = state.library.read().or_recover();
            match ids.filter(|v| !v.is_empty()) {
                Some(requested) => {
                    for &id in &requested {
                        if running.contains(&id) {
                            return Err("请先关闭正在运行的窗口再彻底清理".into());
                        }
                        let p = lib.get(id).map_err(err)?;
                        if p.trashed == 0 && !p.archived {
                            return Err("只能彻底清理已移入回收站的窗口".into());
                        }
                    }
                    requested
                }
                None => lib
                    .profiles
                    .iter()
                    .filter(|p| (p.trashed > 0 || p.archived) && !running.contains(&p.id))
                    .map(|p| p.id)
                    .collect(),
            }
        };
        if targets.is_empty() {
            return Ok(PurgeTrashReport {
                purged_count: 0,
                freed_bytes: 0,
            });
        }

        let mut freed_bytes = 0u64;
        for &id in &targets {
            let session_dir = managed(&state.data_dir, &Path::new("sessions").join(id.to_string()))
                .map_err(err)?;
            freed_bytes = freed_bytes.saturating_add(dir_size_bytes(&session_dir));
            let _ = std::fs::remove_dir_all(&session_dir);
            let cookie_file = managed(
                &state.data_dir,
                &Path::new("cookies").join(format!("{id}.json")),
            )
            .map_err(err)?;
            freed_bytes = freed_bytes.saturating_add(dir_size_bytes(&cookie_file));
            let _ = std::fs::remove_file(&cookie_file);
        }

        state
            .library
            .write()
            .or_recover()
            .delete_profiles(&targets, true);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "purge_trashed_profiles");
        let mb = (freed_bytes as f64) / (1024.0 * 1024.0);
        state.log_activity(
            Some(&app),
            "success",
            format!("已彻底清理 {} 个回收站窗口", targets.len()),
            format!("物理释放本地缓存 {:.2} MB", mb),
        );
        Ok(PurgeTrashReport {
            purged_count: targets.len(),
            freed_bytes,
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Vec<u32>,
    permanent: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _maintenance = state.cache_gate.reserve();
        let mut running = state.running_ids();
        running.extend(state.opening_profiles.lock().or_recover().iter().copied());
        if ids.iter().any(|id| running.contains(id)) {
            return Err("请先关闭正在运行的窗口再删除".into());
        }
        state
            .library
            .write()
            .or_recover()
            .delete_profiles(&ids, permanent);
        if permanent {
            for id in &ids {
                let dir = managed(&state.data_dir, &Path::new("sessions").join(id.to_string()))
                    .map_err(err)?;
                let _ = std::fs::remove_dir_all(dir);
                let cookie_file = managed(
                    &state.data_dir,
                    &Path::new("cookies").join(format!("{id}.json")),
                )
                .map_err(err)?;
                let _ = std::fs::remove_file(cookie_file);
            }
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_profiles");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn restore_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Vec<u32>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.library.write().or_recover().restore_profiles(&ids);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "restore_profiles");
        Ok(())
    })
    .await
    .map_err(err)?
}
