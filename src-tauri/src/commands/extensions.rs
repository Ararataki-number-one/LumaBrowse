use crate::commands::err;
use crate::core::{model::label, state::AppState};
use crate::extensions::hub::{self, ExtensionEntry};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn list_extensions(state: State<'_, Arc<AppState>>) -> Vec<ExtensionEntry> {
    state.library.read().unwrap().extensions.clone()
}

#[tauri::command]
pub fn import_extension_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    folder_path: String,
    group: String,
    copy: bool,
) -> Result<ExtensionEntry, String> {
    let entry =
        hub::import_folder(&state.data_dir, Path::new(&folder_path), &group, copy).map_err(err)?;
    {
        let mut lib = state.library.write().unwrap();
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
}

#[tauri::command]
pub fn import_extension_crx(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    crx_path: String,
    group: String,
) -> Result<ExtensionEntry, String> {
    let entry = hub::import_crx(&state.data_dir, Path::new(&crx_path), &group).map_err(err)?;
    {
        let mut lib = state.library.write().unwrap();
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
}

#[tauri::command]
pub fn update_extension_group(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    group: String,
) -> Result<ExtensionEntry, String> {
    let clean = label(&group, 24, false).map_err(err)?;
    let updated = {
        let mut lib = state.library.write().unwrap();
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
}

#[tauri::command]
pub fn remove_extension(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let removed = {
        let mut lib = state.library.write().unwrap();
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
}
