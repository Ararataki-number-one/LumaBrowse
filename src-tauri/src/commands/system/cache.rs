//! Cache scan, pruning and profile data cleanup with active-session guards.

use super::reports::PruneCachesReport;
use crate::browser::cache_cleaner::{CacheCleanReport, CacheScanReport, visit_cache};
use crate::commands::err;
use crate::core::{RecoverLock, context::AppState};
use std::{collections::HashSet, fs, path::Path, sync::Arc};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn scan_browser_caches(
    state: State<'_, Arc<AppState>>,
) -> Result<CacheScanReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.scan_browser_caches())
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn clean_browser_caches(
    state: State<'_, Arc<AppState>>,
    profile_id: Option<u32>,
) -> Result<CacheCleanReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.clean_browser_caches(profile_id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn clear_profile_data(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    clear_all: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.with_cache_access(|busy| {
            if busy.contains(&profile_id) {
                return Err("请先关闭该窗口再清理本地数据".into());
            }
            let dir = state.data_dir.join("sessions").join(profile_id.to_string());
            if !dir.exists() {
                return Ok(());
            }
            if clear_all {
                if let Ok(cfg) = state
                    .library
                    .read()
                    .or_recover()
                    .get(profile_id)
                    .map(|p| p.config.clone())
                {
                    let _ = crate::browser::snapshots::create_snapshot(
                        &state.data_dir,
                        profile_id,
                        "彻底清理前自动保护",
                        &cfg,
                        Vec::new(),
                        cfg.pages.clone(),
                    );
                }
                fs::remove_dir_all(&dir).map_err(err)?;
            } else {
                visit_cache(&state.data_dir, profile_id, true);
            }
            Ok(())
        })
    })
    .await
    .map_err(err)?
}

pub fn prune_caches_at(
    data_dir: &Path,
    ids: Option<&[u32]>,
    running_ids: &HashSet<u32>,
) -> PruneCachesReport {
    let sessions_root = data_dir.join("sessions");
    let targets: Vec<u32> = match ids.filter(|v| !v.is_empty()) {
        Some(list) => list.to_vec(),
        None => fs::read_dir(&sessions_root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                if !e.path().is_dir() {
                    return None;
                }
                e.file_name().to_str().and_then(|s| s.parse::<u32>().ok())
            })
            .collect(),
    };

    let mut cleaned_profiles = 0usize;
    let mut skipped_running = 0usize;
    let mut freed_bytes = 0u64;

    for pid in targets {
        if running_ids.contains(&pid) {
            skipped_running += 1;
            continue;
        }
        let (files, freed_this) = visit_cache(data_dir, pid, true);
        if files > 0 {
            cleaned_profiles += 1;
            freed_bytes = freed_bytes.saturating_add(freed_this);
        }
    }

    PruneCachesReport {
        cleaned_profiles,
        skipped_running,
        freed_bytes,
    }
}

#[tauri::command]
pub async fn prune_profile_caches(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Option<Vec<u32>>,
) -> Result<PruneCachesReport, String> {
    let st = state.inner().clone();
    let report = tokio::task::spawn_blocking(move || {
        st.with_cache_access(|busy| prune_caches_at(&st.data_dir, ids.as_deref(), busy))
    })
    .await
    .map_err(|e| format!("清理浏览器缓存失败：{e}"))?;

    if report.freed_bytes > 0 || report.cleaned_profiles > 0 {
        let mb = (report.freed_bytes as f64) / (1024.0 * 1024.0);
        state.log_activity(
            Some(&app),
            "success",
            format!("已安全瘦身 {} 个窗口的浏览器缓存", report.cleaned_profiles),
            format!(
                "释放 {:.2} MB（100% 保留 Cookie 与登录态，跳过 {} 个运行中窗口）",
                mb, report.skipped_running
            ),
        );
    }
    Ok(report)
}
