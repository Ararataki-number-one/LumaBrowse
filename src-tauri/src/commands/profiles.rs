use crate::browser::{
    ai_activity::AiProfileSummary,
    cdp::{self, CdpTarget},
    engines::LaunchMode,
    env_audit::{EnvironmentAuditReport, GeoAlignReport},
    fingerprint::FingerprintConfig,
    memory::MemoryTelemetrySnapshot,
    page_automation::{
        self, ClickArgs, EvalArgs, OpenUrlArgs, PageBackend, ReadDomArgs, RecoverArgs,
        SnapshotArgs, TypeArgs, WaitArgs, WaitIdleArgs,
    },
    screencast::{self, PageScreenshot, ScreencastInput, ScreencastSessionInfo},
    webdriver, win32_layout,
};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{
    context::AppState,
    model::{
        BookmarkItem, NetworkRulesConfig, ProfileConfig, ProfileView, label, multiline_note,
        normalize_runtime, now,
    },
    state::WindowRectView,
};
use crate::network::{address::valid, proxy_bridge::NetworkLogEntry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCloneProfilePayload {
    pub source_id: u32,
    pub count: usize,
    pub name_prefix: String,
    pub start_index: u32,
    pub unique_fingerprints: bool,
    pub proxy_group: Option<String>,
    pub unique_proxy_only: bool,
    #[serde(default)]
    pub fastest_healthy_only: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeTrashReport {
    pub purged_count: usize,
    pub freed_bytes: u64,
}

fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let mut total = 0u64;
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineProfileUpdatePayload {
    pub id: u32,
    pub name: Option<String>,
    pub note: Option<String>,
    pub group: Option<String>,
    pub tags: Option<Vec<String>>,
    pub favorite: Option<bool>,
    pub pinned: Option<bool>,
    pub color: Option<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProfileEditPayload {
    pub ids: Vec<u32>,
    pub group: Option<String>,
    pub tags: Option<Vec<String>>,
    pub tag_mode: Option<String>,
    pub proxy: Option<String>,
    pub runtime: Option<String>,
    pub runtime_version: Option<String>,
    pub reroll_fingerprint: Option<bool>,
    pub os: Option<String>,
    pub browser_version: Option<String>,
}

#[tauri::command]
pub async fn list_profiles(state: State<'_, Arc<AppState>>) -> Result<Vec<ProfileView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .read()
            .or_recover()
            .profiles
            .iter()
            .map(|p| p.view())
            .collect()
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn save_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
    config: ProfileConfig,
    count: usize,
) -> Result<Vec<u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if id > 0 && state.running_ids().contains(&id) {
            return Err(
                "窗口运行中，请关闭后再修改核心指纹或内核配置（备注/标签支持行内实时修改）".into(),
            );
        }
        let ids = state
            .library
            .write()
            .or_recover()
            .save_profile(id, config, count)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_profile");
        state.log_activity(
            Some(&app),
            "success",
            if id > 0 {
                format!("已保存窗口 #{id}")
            } else {
                format!("已创建 {} 个浏览器窗口", ids.len())
            },
            "",
        );
        Ok(ids)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn inline_update_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    payload: InlineProfileUpdatePayload,
) -> Result<ProfileView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let view = {
            let mut lib = state.library.write().or_recover();
            let group_to_ensure = payload.group.clone();
            let p = lib.get_mut(payload.id).map_err(err)?;
            if let Some(name) = payload.name {
                p.config.name = label(&name, 40, true).map_err(err)?;
            }
            if let Some(note) = payload.note {
                p.config.note = multiline_note(&note, 400).map_err(err)?;
            }
            if let Some(group) = payload.group {
                let g = label(&group, 30, false).map_err(err)?;
                p.config.group = if g == "默认项目" {
                    String::new()
                } else {
                    g
                };
            }
            let mut new_tags_to_register: Vec<String> = Vec::new();
            if let Some(tags) = payload.tags {
                let mut clean = Vec::new();
                for t in tags {
                    let t = label(&t, 16, false).map_err(err)?;
                    if !t.is_empty() && !clean.contains(&t) {
                        clean.push(t);
                    }
                }
                if clean.len() > 8 {
                    return Err("最多使用 8 个标签".into());
                }
                new_tags_to_register = clean.clone();
                p.config.tags = clean;
            }
            if let Some(fav) = payload.favorite {
                p.favorite = fav;
            }
            if let Some(pin) = payload.pinned {
                p.pinned = pin;
            }
            if let Some(c) = payload.color {
                p.color = c.min(7);
            }
            p.bump_sync_revision();
            let v = p.view();
            for t in new_tags_to_register {
                if !lib.prefs.tags.contains_key(&t) {
                    let color = ((lib.prefs.tags.len() % 6) + 1) as u8;
                    lib.prefs.tags.insert(t, color);
                }
            }
            if let Some(g) = group_to_ensure {
                lib.ensure_group(&g);
            }
            v
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "inline_update");
        Ok(view)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn clone_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
) -> Result<ProfileView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let cloned = state
            .library
            .write()
            .or_recover()
            .clone_profile(id)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "clone_profile");
        state.log_activity(
            Some(&app),
            "success",
            format!("已克隆窗口「{}」", cloned.config.name),
            "",
        );
        Ok(cloned.view())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn batch_clone_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    payload: BatchCloneProfilePayload,
) -> Result<Vec<ProfileView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let align_major = state
            .detected_engines()
            .into_iter()
            .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
            .map(|e| e.version);
        let created = state
            .library
            .write()
            .or_recover()
            .batch_clone_profile(
                payload.source_id,
                payload.count,
                &payload.name_prefix,
                payload.start_index,
                payload.unique_fingerprints,
                payload.proxy_group.as_deref(),
                payload.unique_proxy_only,
                payload.fastest_healthy_only,
                align_major.as_deref(),
            )
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "batch_clone_profile");
        state.log_activity(
            Some(&app),
            "success",
            format!("已批量衍生克隆 {} 个独立隔离窗口", created.len()),
            format!(
                "源窗口 #{} · {}",
                payload.source_id,
                if payload.unique_fingerprints {
                    "独立 46 项指纹"
                } else {
                    "保留源指纹"
                }
            ),
        );
        Ok(created.iter().map(|p| p.view()).collect())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn list_profile_bookmarks(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Vec<BookmarkItem>, String> {
    let lib = state.library.read().or_recover();
    let p = lib.get(profile_id).map_err(err)?;
    Ok(p.bookmarks_list())
}

#[tauri::command]
pub async fn save_profile_bookmarks(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    items: Vec<BookmarkItem>,
) -> Result<Vec<BookmarkItem>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let updated = {
            let mut lib = state.library.write().or_recover();
            let p = lib.get_mut(profile_id).map_err(err)?;
            p.set_bookmarks(items).map_err(err)?;
            p.bookmarks_list()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_profile_bookmarks");
        Ok(updated)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn batch_apply_bookmarks(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_ids: Vec<u32>,
    items: Vec<BookmarkItem>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if profile_ids.is_empty() || items.is_empty() {
            return Err("请选择至少一个目标窗口并填写至少一条有效书签".into());
        }
        let mut updated_profiles = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            let ids: std::collections::HashSet<_> = profile_ids.iter().copied().collect();
            for p in &mut lib.profiles {
                if ids.contains(&p.id) {
                    p.merge_bookmarks(&items).map_err(err)?;
                    updated_profiles += 1;
                }
            }
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "batch_apply_bookmarks");
        state.log_activity(
            Some(&app),
            "success",
            format!(
                "已向 {updated_profiles} 个窗口批量下发 {} 条书签",
                items.len()
            ),
            "下次启动 Chromium 自动无损合并至原生书签栏",
        );
        Ok(updated_profiles)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn purge_trashed_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ids: Option<Vec<u32>>,
) -> Result<PurgeTrashReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let running = state.running_ids();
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
            let session_dir = state.data_dir.join("sessions").join(id.to_string());
            freed_bytes = freed_bytes.saturating_add(dir_size_bytes(&session_dir));
            let _ = std::fs::remove_dir_all(&session_dir);
            let cookie_file = state.data_dir.join("cookies").join(format!("{id}.json"));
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
        let running = state.running_ids();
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
                let dir = state.data_dir.join("sessions").join(id.to_string());
                let _ = std::fs::remove_dir_all(dir);
                let cookie_file = state.data_dir.join("cookies").join(format!("{id}.json"));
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

#[tauri::command]
pub async fn reorder_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ordered_ids: Vec<u32>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .reorder_profiles(&ordered_ids);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "reorder_profiles");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn batch_edit_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    payload: BatchProfileEditPayload,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let running = state.running_ids();
        let fallback_major = state
            .detected_engines()
            .into_iter()
            .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
            .map(|e| e.version);
        let mut updated = 0usize;
        {
            let mut lib = state.library.write().or_recover();
            let group_to_ensure = payload.group.clone();
            let ids: std::collections::HashSet<_> = payload.ids.iter().copied().collect();
            for p in &mut lib.profiles {
                let id = p.id;
                if !ids.contains(&id) {
                    continue;
                }
                if p.archived {
                    continue;
                }
                if let Some(ref g) = payload.group {
                    let g = label(g, 30, false).map_err(err)?;
                    p.config.group = if g == "默认项目" {
                        String::new()
                    } else {
                        g
                    };
                }
                if let Some(ref tags) = payload.tags {
                    let mode = payload.tag_mode.as_deref().unwrap_or("append");
                    match mode {
                        "replace" => p.config.tags = tags.clone(),
                        "remove" => p.config.tags.retain(|t| !tags.contains(t)),
                        _ => {
                            for t in tags {
                                if !p.config.tags.contains(t) && p.config.tags.len() < 8 {
                                    p.config.tags.push(t.clone());
                                }
                            }
                        }
                    }
                }
                // Only modify runtime/proxy/fingerprint on closed profiles
                if !running.contains(&id) {
                    if let Some(ref proxy) = payload.proxy {
                        p.config.proxy = proxy.clone();
                    }
                    if let Some(ref rt) = payload.runtime {
                        p.config.runtime = normalize_runtime(rt);
                    }
                    if let Some(ref rv) = payload.runtime_version {
                        p.config.runtime_version = label(rv, 128, false).map_err(err)?;
                    }
                    if payload.reroll_fingerprint == Some(true) || payload.os.is_some() {
                        let target_os = payload
                            .os
                            .as_deref()
                            .or(Some(p.config.fingerprint.os.as_str()));
                        p.config.fingerprint = FingerprintConfig::generate(
                            target_os,
                            Some(&p.config.fingerprint),
                            "all",
                            payload
                                .browser_version
                                .as_deref()
                                .or(fallback_major.as_deref()),
                        );
                    } else if let Some(ref bv) = payload.browser_version {
                        p.config.fingerprint.align_to_kernel_major(bv);
                    }
                    p.config.normalize().map_err(err)?;
                }
                p.modified = now();
                updated += 1;
            }
            if let Some(g) = group_to_ensure {
                lib.ensure_group(&g);
            }
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "batch_edit");
        state.log_activity(
            Some(&app),
            "success",
            format!("已批量更新 {updated} 个窗口"),
            "",
        );
        Ok(updated)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn generate_fingerprint(
    state: State<'_, Arc<AppState>>,
    os: Option<String>,
    current: Option<FingerprintConfig>,
    scope: Option<String>,
    align_kernel_major: Option<String>,
) -> Result<FingerprintConfig, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let detected_major = align_kernel_major.or_else(|| {
            state
                .detected_engines()
                .into_iter()
                .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
                .map(|e| e.version)
        });
        FingerprintConfig::generate(
            os.as_deref(),
            current.as_ref(),
            scope.as_deref().unwrap_or("all"),
            detected_major.as_deref(),
        )
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn open_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
    mode: Option<LaunchMode>,
    urls: Option<Vec<String>>,
) -> Result<crate::core::state::RunningSessionView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .open_profile_with_mode(Some(&app), id, mode.unwrap_or(LaunchMode::Visible), urls)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn switch_profile_mode(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
    mode: LaunchMode,
) -> Result<crate::core::state::RunningSessionView, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.switch_profile_mode(Some(&app), id, mode))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}

#[tauri::command]
pub async fn freeze_profile_background_tabs(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    keep_target_id: Option<String>,
) -> Result<cdp::FreezeTabsReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .freeze_inactive_profile_tabs(Some(&app), profile_id, keep_target_id.as_deref())
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn get_memory_telemetry(
    state: State<'_, Arc<AppState>>,
) -> Result<MemoryTelemetrySnapshot, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.sample_memory())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn start_profile_screencast(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: Option<String>,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: Option<u8>,
) -> Result<ScreencastSessionInfo, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || match st.resolve_page_backend(profile_id) {
        Ok(PageBackend::Cdp(port)) => st.screencasts.start(
            profile_id,
            port,
            target_id.as_deref(),
            max_width.unwrap_or(1280),
            max_height.unwrap_or(800),
            quality.unwrap_or(72),
            app,
        ),
        Ok(PageBackend::WebDriver { port, session_id }) => st.screencasts.start_webdriver(
            profile_id,
            port,
            session_id,
            target_id.as_deref(),
            max_width.unwrap_or(1280),
            max_height.unwrap_or(800),
            app,
        ),
        Err(e) => Err(e),
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub fn stop_profile_screencast(state: State<'_, Arc<AppState>>, profile_id: u32) -> bool {
    state.screencasts.stop(profile_id)
}

#[tauri::command]
pub async fn send_screencast_input(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    input: ScreencastInput,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.screencasts.send_input(profile_id, input).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn capture_profile_screenshot(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: Option<String>,
) -> Result<PageScreenshot, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || match st.resolve_page_backend(profile_id) {
        Ok(PageBackend::Cdp(port)) => {
            screencast::capture_screenshot(profile_id, port, target_id.as_deref(), 78)
        }
        Ok(PageBackend::WebDriver { port, session_id }) => {
            screencast::capture_webdriver_screenshot(
                profile_id,
                port,
                &session_id,
                target_id.as_deref(),
            )
        }
        Err(e) => Err(e),
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn audit_profile_environment(
    state: State<'_, Arc<AppState>>,
    profile_id: Option<u32>,
    config: Option<ProfileConfig>,
    run_live_check: Option<bool>,
) -> Result<EnvironmentAuditReport, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.audit_profile_environment(profile_id, config, run_live_check.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn align_profile_to_proxy_geo(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    probe_if_missing: Option<bool>,
) -> Result<GeoAlignReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .align_profile_to_proxy_geo(Some(&app), profile_id, probe_if_missing.unwrap_or(false))
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn fix_profile_environment(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<EnvironmentAuditReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .fix_profile_environment(Some(&app), profile_id)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn update_profile_network_rules(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    rules: NetworkRulesConfig,
) -> Result<NetworkRulesConfig, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .update_profile_network_rules(Some(&app), profile_id, rules)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn get_profile_network_logs(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Vec<NetworkLogEntry> {
    state.profile_network_logs(profile_id)
}

#[tauri::command]
pub fn clear_profile_network_logs(state: State<'_, Arc<AppState>>, profile_id: u32) -> bool {
    state.clear_profile_network_logs(profile_id)
}

#[tauri::command]
pub async fn get_ai_activity_overview(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<AiProfileSummary>, String> {
    Ok(state.ai_overview())
}

#[tauri::command]
pub async fn get_profile_ai_timeline(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<AiProfileSummary, String> {
    state
        .ai_activity
        .summary(profile_id, 40)
        .ok_or_else(|| "窗口未运行".into())
}

#[tauri::command]
pub async fn set_profile_human_takeover(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    active: bool,
    duration_secs: Option<u64>,
    reason: Option<String>,
) -> Result<AiProfileSummary, String> {
    state
        .ai_activity
        .set_takeover(profile_id, active, duration_secs, reason.as_deref())
        .ok_or_else(|| "窗口未运行".into())
}

#[tauri::command]
pub async fn page_snapshot(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: Option<SnapshotArgs>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        page_automation::snapshot(
            &st.resolve_page_backend(profile_id)?,
            &args.unwrap_or_default(),
        )
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn page_wait_idle(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: Option<WaitIdleArgs>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        page_automation::wait_idle(
            &st.resolve_page_backend(profile_id)?,
            &args.unwrap_or_default(),
        )
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn page_diagnostics(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.page_diagnostics(profile_id))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn recover_profile_page(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    url: Option<String>,
    target_id: Option<String>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.recover_page(profile_id, &RecoverArgs { url, target_id })
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn page_open_url(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: OpenUrlArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::open_url(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_read_dom(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: Option<ReadDomArgs>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    let parsed = args.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::read_dom(&backend, &parsed)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_click(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: ClickArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::click(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_type(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: TypeArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::type_text(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_wait(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: WaitArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::wait_for(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn page_eval_js(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    args: EvalArgs,
) -> Result<Value, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let backend = st.resolve_page_backend(profile_id)?;
        page_automation::eval_js(&backend, &args)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn close_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: u32,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.close_profile(Some(&app), id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn close_all_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.close_all_profiles(Some(&app)))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn focus_profile(state: State<'_, Arc<AppState>>, id: u32) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let pid = state.sessions.lock().or_recover().get(&id).map(|s| s.pid);
        pid.is_some_and(win32_layout::focus_process_window)
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn list_running_window_rects(
    state: State<'_, Arc<AppState>>,
    ids: Option<Vec<u32>>,
) -> Result<Vec<WindowRectView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.running_window_rects(ids.as_deref()))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn arrange_windows(
    state: State<'_, Arc<AppState>>,
    mode: String,
    ids: Option<Vec<u32>>,
    project: Option<String>,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let target_ids: Vec<u32> = if let Some(list) = ids {
            list
        } else if let Some(proj) = project {
            let lib = state.library.read().or_recover();
            lib.profiles
                .iter()
                .filter(|p| !p.archived && p.config.group == proj)
                .map(|p| p.id)
                .collect()
        } else {
            state.running_ids().into_iter().collect()
        };
        let sessions = state.sessions.lock().or_recover();
        let pids: Vec<u32> = target_ids
            .into_iter()
            .filter_map(|id| sessions.get(&id).map(|s| s.pid))
            .collect();
        drop(sessions);
        win32_layout::arrange_process_windows(&pids, &mode)
    })
    .await
    .map_err(err)
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningTabItem {
    pub profile_id: u32,
    pub profile_name: String,
    pub serial: String,
    pub target_id: String,
    pub title: String,
    pub url: String,
}

#[tauri::command]
pub async fn list_all_running_tabs(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<RunningTabItem>, String> {
    use futures_util::{StreamExt, stream};
    let sessions: Vec<_> = state
        .sessions
        .lock()
        .or_recover()
        .values()
        .filter_map(|s| Some((s.profile_id, s.cdp_port?, s.clone())))
        .collect();
    let targets: Vec<_> = {
        let lib = state.library.read().or_recover();
        let index: std::collections::HashMap<_, _> = lib
            .profiles
            .iter()
            .filter(|p| !p.archived && p.trashed == 0)
            .map(|p| (p.id, &p.config.name))
            .collect();
        sessions
            .into_iter()
            .filter_map(|(id, port, s)| Some((id, (*index.get(&id)?).clone(), port, s)))
            .collect()
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(1800);
    let all = stream::iter(targets)
        .map(|(profile_id, name, port, s)| async move {
            let pages = cdp::bounded_tabs(port, std::time::Duration::from_millis(380), deadline)
                .await
                .unwrap_or_else(|| s.tabs.lock().or_recover().clone());
            pages
                .into_iter()
                .filter(|t| cdp::is_user_visible_tab_url(&t.url))
                .map(|t| RunningTabItem {
                    profile_id,
                    profile_name: name.clone(),
                    serial: format!("LB-{profile_id:03}"),
                    target_id: t.id,
                    title: t.title,
                    url: t.url,
                })
                .collect::<Vec<_>>()
        })
        .buffered(8)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .flatten()
        .collect();
    Ok(all)
}

#[tauri::command]
pub async fn list_profile_tabs(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Vec<CdpTarget>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::list_page_targets(port).map_err(err),
            PageBackend::WebDriver { port, session_id } => {
                webdriver::list_tabs(port, &session_id, std::time::Duration::from_secs(3))
                    .map_err(err)
            }
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn create_profile_tab(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    url: String,
) -> Result<CdpTarget, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if url != "about:blank" && !valid(&url) {
            return Err("网址需以 http:// 或 https:// 开头".into());
        }
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::create_tab(port, &url).map_err(err),
            PageBackend::WebDriver { port, session_id } => {
                webdriver::new_tab(port, &session_id, &url).map_err(err)
            }
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn activate_profile_tab(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let pid = state
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .map(|s| s.pid)
            .ok_or("窗口未运行")?;
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::activate_tab(port, &target_id).map_err(err)?,
            PageBackend::WebDriver { port, session_id } => {
                webdriver::switch_window(port, &session_id, &target_id).map_err(err)?
            }
        }
        if !win32_layout::background_test_mode() {
            let _ = win32_layout::focus_process_window(pid);
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn close_profile_tab(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    target_id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        match state.resolve_page_backend(profile_id).map_err(err)? {
            PageBackend::Cdp(port) => cdp::close_tab(port, &target_id).map_err(err),
            PageBackend::WebDriver { port, session_id } => {
                webdriver::close_tab(port, &session_id, &target_id).map_err(err)
            }
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn save_template(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
    config: ProfileConfig,
) -> Result<Vec<ProfileConfig>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let tpl = config.template(&name).map_err(err)?;
        let list = {
            let mut lib = state.library.write().or_recover();
            lib.templates.retain(|t| t.name != tpl.name);
            lib.templates.push(tpl);
            lib.templates.iter().map(|t| t.masked()).collect()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_template");
        Ok(list)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_template(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<Vec<ProfileConfig>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let list = {
            let mut lib = state.library.write().or_recover();
            lib.templates.retain(|t| t.name != name);
            lib.templates.iter().map(|t| t.masked()).collect()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_template");
        Ok(list)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn save_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .save_project(&name)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn rename_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    old_name: String,
    new_name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .rename_project(&old_name, &new_name)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "rename_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.library.write().or_recover().delete_project(&name);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn toggle_favorite_project(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        {
            let mut lib = state.library.write().or_recover();
            if lib.prefs.favorite_projects.iter().any(|g| g == &name) {
                lib.prefs.favorite_projects.retain(|g| g != &name);
            } else {
                lib.prefs.favorite_projects.push(name);
            }
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "favorite_project");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn set_project_layout(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
    layout: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if !matches!(layout.as_str(), "grid" | "cascade" | "split" | "free") {
            return Err("无效的排列方式".into());
        }
        {
            let mut lib = state.library.write().or_recover();
            lib.prefs.project_layouts.insert(name, layout);
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "project_layout");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn open_project_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<Vec<u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let (ids, layout) = {
            let lib = state.library.read().or_recover();
            let ids: Vec<u32> = lib
                .profiles
                .iter()
                .filter(|p| !p.archived && p.config.group == name)
                .map(|p| p.id)
                .collect();
            let layout = lib
                .prefs
                .project_layouts
                .get(&name)
                .cloned()
                .unwrap_or_else(|| "grid".into());
            (ids, layout)
        };
        let mut opened = Vec::new();
        for id in ids {
            if state.open_profile(Some(&app), id).is_ok() {
                opened.push(id);
            }
        }
        if layout != "free" && !opened.is_empty() {
            let pids: Vec<u32> = {
                let sessions = state.sessions.lock().or_recover();
                opened
                    .iter()
                    .filter_map(|id| sessions.get(id).map(|s| s.pid))
                    .collect()
            };
            win32_layout::wait_for_process_windows(&pids, 5000);
            win32_layout::arrange_process_windows(&pids, &layout);
        }
        Ok(opened)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn close_project_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<usize, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let running = state.running_ids();
        let ids: Vec<u32> = {
            let lib = state.library.read().or_recover();
            lib.profiles
                .iter()
                .filter(|p| !p.archived && p.config.group == name && running.contains(&p.id))
                .map(|p| p.id)
                .collect()
        };
        let mut closed = 0usize;
        for id in ids {
            if state.close_profile(Some(&app), id).is_ok() {
                closed += 1;
            }
        }
        Ok(closed)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn save_tag(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    old_name: String,
    new_name: String,
    color: u8,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .update_tag(&old_name, &new_name, color)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_tag");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_tag(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state
            .library
            .write()
            .or_recover()
            .update_tag(&name, "", 0)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_tag");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn dismiss_recovery(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        *state.recovery.lock().or_recover() = None;
        state.replace_live_recovery_snapshot().map_err(err)?;
        state.emit_state_changed(Some(&app), "dismiss_recovery");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn restore_recovery_session(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<u32>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let rec = state.recovery.lock().or_recover().take();
        state.replace_live_recovery_snapshot().map_err(err)?;
        let mut opened = Vec::new();
        if let Some(session) = rec {
            for win in session.windows {
                let urls = if win.tabs.is_empty() {
                    None
                } else {
                    Some(win.tabs)
                };
                if state
                    .open_profile_with_urls(Some(&app), win.id, urls)
                    .is_ok()
                {
                    opened.push(win.id);
                }
            }
        }
        state.emit_state_changed(Some(&app), "restore_recovery");
        Ok(opened)
    })
    .await
    .map_err(err)?
}
