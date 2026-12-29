use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{
    context::AppState,
    model::{label, now},
};
use crate::extensions::hub::{self, ExtensionEntry};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn list_extensions(state: State<'_, Arc<AppState>>) -> Vec<ExtensionEntry> {
    state.library.read().or_recover().extensions.clone()
}

#[tauri::command]
pub async fn import_extension_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    folder_path: String,
    group: String,
    copy: bool,
) -> Result<ExtensionEntry, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let entry = hub::import_folder(&state.data_dir, Path::new(&folder_path), &group, copy)
            .map_err(err)?;
        {
            let mut lib = state.library.write().or_recover();
            lib.extensions.push(entry.clone());
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "import_extension");
        state.log_activity(
            Some(&app),
            "success",
            format!("已导入扩展「{}」", entry.name),
            &entry.version,
        );
        Ok(entry)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_extension_crx(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    crx_path: String,
    group: String,
) -> Result<ExtensionEntry, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let entry = hub::import_crx(&state.data_dir, Path::new(&crx_path), &group).map_err(err)?;
        {
            let mut lib = state.library.write().or_recover();
            lib.extensions.push(entry.clone());
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "import_extension_crx");
        state.log_activity(
            Some(&app),
            "success",
            format!("已解包 CRX 扩展「{}」", entry.name),
            &entry.version,
        );
        Ok(entry)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn update_extension_group(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    group: String,
) -> Result<ExtensionEntry, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let clean = label(&group, 24, false).map_err(err)?;
        let updated = {
            let mut lib = state.library.write().or_recover();
            let ext = lib
                .extensions
                .iter_mut()
                .find(|e| e.id == id)
                .ok_or("找不到指定扩展")?;
            ext.group = clean;
            ext.clone()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "update_extension");
        Ok(updated)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn remove_extension(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let removed = {
            let mut lib = state.library.write().or_recover();
            let pos = lib
                .extensions
                .iter()
                .position(|e| e.id == id)
                .ok_or("找不到指定扩展")?;
            let item = lib.extensions.remove(pos);
            for p in &mut lib.profiles {
                p.config.extension_ids.retain(|eid| eid != &id);
            }
            item
        };
        hub::remove_managed_dir(&state.data_dir, &removed);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "remove_extension");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn attach_extension_to_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    extension_id: String,
    profile_ids: Vec<u32>,
    sync_exact: bool,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let target_set: HashSet<u32> = profile_ids.into_iter().collect();
        let (ext_name, changed) = {
            let mut lib = state.library.write().or_recover();
            let ext_name = lib
                .extensions
                .iter()
                .find(|e| e.id == extension_id)
                .map(|e| e.name.clone())
                .ok_or("找不到指定扩展")?;
            let mut changed = 0usize;
            for p in &mut lib.profiles {
                if p.archived {
                    continue;
                }
                let want = target_set.contains(&p.id);
                let has = p.config.extension_ids.iter().any(|id| id == &extension_id);
                if want && !has {
                    p.config.extension_ids.push(extension_id.clone());
                    p.modified = now();
                    changed += 1;
                } else if sync_exact && !want && has {
                    p.config.extension_ids.retain(|id| id != &extension_id);
                    p.modified = now();
                    changed += 1;
                }
            }
            (ext_name, changed)
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "attach_extension");
        state.log_activity(
            Some(&app),
            "success",
            format!("已更新扩展「{ext_name}」的窗口挂载配置（变更 {changed} 项）"),
            "",
        );
        Ok(changed)
    })
    .await
    .map_err(err)?
}
