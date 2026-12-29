//! Disk usage accounting for profiles, extensions and installed engines.

use super::reports::{ProfileStorageItem, StorageUsageReport};
use crate::browser::cache_cleaner::visit_cache;
use crate::core::{RecoverLock, context::AppState, integrity::dir_size_bytes};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::State;

pub fn analyze_storage_at(
    data_dir: &Path,
    profile_meta: &HashMap<u32, (String, bool)>,
    running_ids: &HashSet<u32>,
) -> StorageUsageReport {
    analyze_storage_at_with_extra_kernels(data_dir, profile_meta, running_ids, 0)
}

pub fn analyze_storage_at_with_extra_kernels(
    data_dir: &Path,
    profile_meta: &HashMap<u32, (String, bool)>,
    running_ids: &HashSet<u32>,
    extra_kernels_bytes: u64,
) -> StorageUsageReport {
    let mut database_bytes = 0u64;
    if let Ok(entries) = fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                database_bytes = database_bytes.saturating_add(dir_size_bytes(&p));
            }
        }
    }
    database_bytes = database_bytes.saturating_add(dir_size_bytes(&data_dir.join("cookies")));
    let kernels_bytes = dir_size_bytes(&data_dir.join("engines"))
        .saturating_add(dir_size_bytes(&data_dir.join("kernel-cache")))
        .saturating_add(extra_kernels_bytes);
    let extensions_bytes = dir_size_bytes(&data_dir.join("extensions"));

    let mut profiles_state_bytes = 0u64;
    let mut prunable_cache_bytes = 0u64;
    let mut running_cache_bytes = 0u64;
    let mut items = Vec::new();

    let sessions_root = data_dir.join("sessions");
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
            let total_bytes = dir_size_bytes(&path);
            let (_, cache_bytes) = visit_cache(data_dir, pid, false);
            let cache_bytes = cache_bytes.min(total_bytes);
            let state_bytes = total_bytes.saturating_sub(cache_bytes);
            let is_running = running_ids.contains(&pid);
            profiles_state_bytes = profiles_state_bytes.saturating_add(state_bytes);
            if is_running {
                running_cache_bytes = running_cache_bytes.saturating_add(cache_bytes);
            } else {
                prunable_cache_bytes = prunable_cache_bytes.saturating_add(cache_bytes);
            }
            let (profile_name, trashed) = profile_meta
                .get(&pid)
                .cloned()
                .unwrap_or_else(|| (format!("历史会话目录 #{pid}"), true));
            if total_bytes > 0 {
                items.push(ProfileStorageItem {
                    profile_id: pid,
                    profile_name,
                    running: is_running,
                    trashed,
                    total_bytes,
                    cache_bytes,
                    state_bytes,
                });
            }
        }
    }

    items.sort_by(|a, b| {
        b.cache_bytes
            .cmp(&a.cache_bytes)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
            .then_with(|| a.profile_id.cmp(&b.profile_id))
    });
    let profile_count = items.len();
    items.truncate(10);

    let total_bytes = database_bytes
        .saturating_add(kernels_bytes)
        .saturating_add(extensions_bytes)
        .saturating_add(profiles_state_bytes)
        .saturating_add(prunable_cache_bytes)
        .saturating_add(running_cache_bytes);

    StorageUsageReport {
        data_dir: data_dir.display().to_string(),
        total_bytes,
        database_bytes,
        kernels_bytes,
        extensions_bytes,
        profiles_state_bytes,
        prunable_cache_bytes,
        running_cache_bytes,
        profile_count,
        top_profiles: items,
    }
}

#[tauri::command]
pub async fn analyze_storage_usage(
    state: State<'_, Arc<AppState>>,
) -> Result<StorageUsageReport, String> {
    let data_dir = state.data_dir.clone();
    let running_ids = state.running_ids();
    let installed_kernels = state.installed_kernels();
    let profile_meta: HashMap<u32, (String, bool)> = {
        let lib = state.library.read().or_recover();
        lib.profiles
            .iter()
            .map(|p| (p.id, (p.config.name.clone(), p.trashed > 0 || p.archived)))
            .collect()
    };
    tokio::task::spawn_blocking(move || {
        let local_engines = data_dir.join("engines");
        let local_engines_canon = fs::canonicalize(&local_engines).ok();
        let mut seen_kernel_dirs: HashSet<PathBuf> = HashSet::new();
        let mut extra_kernels_bytes = 0u64;
        for k in &installed_kernels {
            let exe_path = Path::new(&k.executable);
            if !exe_path.exists() {
                continue;
            }
            let canon = fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf());
            if let Some(ref le) = local_engines_canon
                && canon.starts_with(le)
            {
                continue;
            }
            if canon.starts_with(&local_engines) {
                continue;
            }
            let dir_key = canon
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| canon.clone());
            if !seen_kernel_dirs.insert(dir_key.clone()) {
                continue;
            }
            let sz = if k.disk_size_bytes > 0 {
                k.disk_size_bytes
            } else {
                dir_size_bytes(&dir_key)
            };
            extra_kernels_bytes = extra_kernels_bytes.saturating_add(sz);
        }
        analyze_storage_at_with_extra_kernels(
            &data_dir,
            &profile_meta,
            &running_ids,
            extra_kernels_bytes,
        )
    })
    .await
    .map_err(|e| format!("磁盘占用统计失败：{e}"))
}
