//! LumaBrowse v4.0.0 Flagship Commands:
//! - Smart Memory Hibernation (toggle-guarded auto-hibernate + manual hibernate/wake)
//! - Environment Time-Machine Snapshots (create / list / SHA-256 restore / delete)
//! - Single-Profile Windows Desktop Shortcuts (`.lnk` -> `--open-profile <id>`)
//! - Multi-Window AI Grid Wall parallel snapshot capture
//! - Multi-Window Synchronizer broadcast (with anti-detect humanization jitter)
//! - Lightweight RPA Macro store & staggered multi-profile runner
use crate::browser::{
    cookies,
    desktop_shortcut::{self, DesktopShortcutResult},
    engines::LaunchMode,
    hibernation::{self, HibernatedProfile},
    memory,
    page_automation::PageBackend,
    rpa::{self, RpaMacro, RpaRunReport, SyncBroadcastAction, SyncBroadcastReport},
    screencast,
    snapshots::{self, ProfileSnapshotMeta},
};
use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    model::{ProfileView, now},
    state::RunningSessionView,
};
use serde::Serialize;
use std::{path::PathBuf, sync::Arc, thread};
use tauri::{AppHandle, Emitter, State};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GridWallTile {
    pub profile_id: u32,
    pub profile_name: String,
    pub engine_family: String,
    pub launch_mode: LaunchMode,
    pub pid: u32,
    pub url: String,
    pub title: String,
    pub format: String,
    pub image_base64: Option<String>,
    pub private_bytes: u64,
    pub process_count: u32,
    pub error: String,
}

#[tauri::command]
pub async fn list_hibernated_profiles(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<HibernatedProfile>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || hibernation::load_hibernated(&state.data_dir))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn hibernate_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    reason: Option<String>,
) -> Result<HibernatedProfile, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.hibernate_profile(
            Some(&app),
            profile_id,
            reason.as_deref().unwrap_or("manual"),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn wake_hibernated_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    mode: Option<LaunchMode>,
) -> Result<RunningSessionView, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || st.wake_hibernated_profile(Some(&app), profile_id, mode))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}

#[tauri::command]
pub async fn discard_hibernated_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let removed = hibernation::remove_hibernated(&state.data_dir, profile_id).map_err(err)?;
        let _ = app.emit(
            "hibernated-updated",
            hibernation::load_hibernated(&state.data_dir),
        );
        Ok(removed)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn list_profile_snapshots(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<Vec<ProfileSnapshotMeta>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || snapshots::list_snapshots(&state.data_dir, profile_id))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn create_profile_snapshot(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    label: String,
) -> Result<ProfileSnapshotMeta, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.create_profile_snapshot_blocking(Some(&app), profile_id, &label)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
pub async fn restore_profile_snapshot(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    snap_id: String,
) -> Result<ProfileView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        if state.running_ids().contains(&profile_id) {
            return Err("请先关闭该运行中窗口再执行时间机器快照回滚".into());
        }
        let restored = snapshots::load_snapshot_for_restore(&state.data_dir, profile_id, &snap_id)
            .map_err(err)?;
        let view = {
            let mut lib = state.library.write().or_recover();
            let p = lib.get_mut(profile_id).map_err(err)?;
            // Auto-save pre-rollback safety snapshot so every rollback is itself 100% reversible
            let _ = snapshots::create_snapshot(
                &state.data_dir,
                profile_id,
                "回滚前自动保护",
                &p.config,
                cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default(),
                p.config.pages.clone(),
            );
            p.config = restored.config;
            p.modified = now();
            p.bump_sync_revision();
            p.view()
        };
        if !restored.cookies.is_empty() {
            let _ = cookies::stage_pending(&state.data_dir, profile_id, &restored.cookies);
        }
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "restore_profile_snapshot");
        state.log_activity(
            Some(&app),
            "success",
            format!(
                "已将窗口 #{profile_id} 回滚至快照「{}」",
                restored.meta.label
            ),
            format!("Seed {} · 已恢复配置与 Cookie 队列", restored.meta.seed),
        );
        Ok(view)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_profile_snapshot(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    snap_id: String,
) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        snapshots::delete_snapshot(&state.data_dir, profile_id, &snap_id).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn create_profile_desktop_shortcut(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    dest_dir: Option<String>,
) -> Result<DesktopShortcutResult, String> {
    let profile_name = {
        let lib = state.library.read().or_recover();
        lib.get(profile_id).map_err(err)?.config.name.clone()
    };
    let exe = std::env::current_exe().map_err(err)?;
    let custom_dir = dest_dir.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let res = tokio::task::spawn_blocking(move || {
        desktop_shortcut::create_profile_desktop_shortcut(
            &exe,
            profile_id,
            &profile_name,
            custom_dir.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;
    state.log_activity(
        Some(&app),
        "success",
        format!("已创建窗口 #{profile_id} 独立桌面快捷方式"),
        res.shortcut_path.clone(),
    );
    Ok(res)
}

#[tauri::command]
pub async fn capture_grid_wall_snapshots(
    state: State<'_, Arc<AppState>>,
    profile_ids: Option<Vec<u32>>,
) -> Result<Vec<GridWallTile>, String> {
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let sessions: Vec<_> = {
            let guard = st.sessions.lock().or_recover();
            guard
                .values()
                .filter(|s| {
                    profile_ids
                        .as_ref()
                        .is_none_or(|ids| ids.is_empty() || ids.contains(&s.profile_id))
                })
                .cloned()
                .collect()
        };
        let names: std::collections::BTreeMap<u32, String> = {
            let lib = st.library.read().or_recover();
            lib.profiles
                .iter()
                .map(|p| (p.id, p.config.name.clone()))
                .collect()
        };
        let roots: Vec<(u32, u32)> = sessions.iter().map(|s| (s.profile_id, s.pid)).collect();
        let mem = memory::sample_memory_telemetry(&roots);
        let mem_map: std::collections::BTreeMap<u32, (u64, u32)> = mem
            .profiles
            .into_iter()
            .map(|m| (m.profile_id, (m.private_bytes, m.process_count)))
            .collect();

        let mut tiles: Vec<GridWallTile> = thread::scope(|scope| {
            let mut handles = Vec::with_capacity(sessions.len());
            for sess in sessions.into_iter().take(12) {
                let st_ref = &st;
                let pname = names
                    .get(&sess.profile_id)
                    .cloned()
                    .unwrap_or_else(|| format!("窗口 #{}", sess.profile_id));
                let (p_bytes, p_cnt) = mem_map.get(&sess.profile_id).copied().unwrap_or((0, 1));
                let mode = *sess.launch_mode.lock().or_recover();
                handles.push(scope.spawn(move || {
                    let _active = st_ref.ai_activity.engage(sess.profile_id);
                    let shot_res = match st_ref.resolve_page_backend(sess.profile_id) {
                        Ok(PageBackend::Cdp(port)) => {
                            screencast::capture_screenshot(sess.profile_id, port, None, 58)
                        }
                        Ok(PageBackend::WebDriver { port, session_id }) => {
                            screencast::capture_webdriver_screenshot(
                                sess.profile_id,
                                port,
                                &session_id,
                                None,
                            )
                        }
                        Err(e) => Err(e),
                    };
                    match shot_res {
                        Ok(shot) => GridWallTile {
                            profile_id: sess.profile_id,
                            profile_name: pname,
                            engine_family: sess.engine_family.clone(),
                            launch_mode: mode,
                            pid: sess.pid,
                            url: shot.url,
                            title: shot.title,
                            format: shot.format,
                            image_base64: Some(shot.data_base64),
                            private_bytes: p_bytes,
                            process_count: p_cnt,
                            error: String::new(),
                        },
                        Err(e) => GridWallTile {
                            profile_id: sess.profile_id,
                            profile_name: pname,
                            engine_family: sess.engine_family.clone(),
                            launch_mode: mode,
                            pid: sess.pid,
                            url: String::new(),
                            title: String::new(),
                            format: "jpeg".into(),
                            image_base64: None,
                            private_bytes: p_bytes,
                            process_count: p_cnt,
                            error: e.to_string(),
                        },
                    }
                }));
            }
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        tiles.sort_by_key(|t| t.profile_id);
        tiles
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sync_broadcast_action(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_ids: Vec<u32>,
    action: SyncBroadcastAction,
    humanize: Option<bool>,
) -> Result<SyncBroadcastReport, String> {
    if !crate::core::limits::valid_target_batch(&profile_ids) {
        return Err("群控目标须为 1～100 个不同的运行中窗口".into());
    }
    let st = state.inner().clone();
    let use_humanize = humanize.unwrap_or(true);
    let report = tokio::task::spawn_blocking(move || {
        let _active = st.ai_activity.engage_all(&profile_ids);
        let mut targets = Vec::new();
        for pid in profile_ids {
            if let Ok(backend) = st.resolve_page_backend(pid) {
                targets.push((pid, backend));
            }
        }
        if targets.is_empty() {
            return Err("所选窗口均未运行或不支持群控协议".to_owned());
        }
        Ok(rpa::run_sync_broadcast(targets, action, use_humanize))
    })
    .await
    .map_err(|e| e.to_string())??;
    state.log_activity(
        Some(&app),
        "info",
        format!(
            "多窗群控执行完成：{}/{} 成功",
            report.succeeded, report.total
        ),
        format!(
            "耗时 {}ms{}",
            report.elapsed_ms,
            if use_humanize {
                " · 已开启防风控拟人抖动"
            } else {
                ""
            }
        ),
    );
    Ok(report)
}

#[tauri::command]
pub async fn list_rpa_macros(state: State<'_, Arc<AppState>>) -> Result<Vec<RpaMacro>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || rpa::load_macros(&state.data_dir))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn save_rpa_macro(
    state: State<'_, Arc<AppState>>,
    macro_item: RpaMacro,
) -> Result<RpaMacro, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || rpa::save_macro(&state.data_dir, macro_item).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn delete_rpa_macro(
    state: State<'_, Arc<AppState>>,
    macro_id: String,
) -> Result<bool, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || rpa::delete_macro(&state.data_dir, &macro_id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn run_rpa_macro(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    macro_id: String,
    profile_ids: Vec<u32>,
    stagger_ms: Option<u64>,
) -> Result<RpaRunReport, String> {
    if !crate::core::limits::valid_target_batch(&profile_ids) {
        return Err("请为宏选择 1～100 个不同的运行中窗口".into());
    }
    let st = state.inner().clone();
    let report = tokio::task::spawn_blocking(move || {
        let found = rpa::load_macros(&st.data_dir)
            .map_err(err)?
            .into_iter()
            .find(|m| m.id == macro_id)
            .ok_or("找不到指定的 RPA 宏脚本")?;
        let _active = st.ai_activity.engage_all(&profile_ids);
        let mut targets = Vec::new();
        for pid in profile_ids {
            if let Ok(backend) = st.resolve_page_backend(pid) {
                targets.push((pid, backend));
            }
        }
        if targets.is_empty() {
            return Err("所选窗口均未运行或不支持自动化回放".to_owned());
        }
        Ok(rpa::run_macro_on_targets(
            targets,
            &found,
            stagger_ms.unwrap_or(200),
        ))
    })
    .await
    .map_err(|e| e.to_string())??;
    state.log_activity(
        Some(&app),
        if report.failed == 0 {
            "success"
        } else {
            "warn"
        },
        format!(
            "RPA 宏「{}」回放完成：{}/{} 成功",
            report.macro_name, report.succeeded, report.total
        ),
        format!("耗时 {}ms", report.elapsed_ms),
    );
    Ok(report)
}

#[tauri::command]
pub async fn audit_all_profiles_summary(
    state: State<'_, Arc<AppState>>,
) -> Result<crate::browser::env_audit::FleetAuditSummary, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.audit_all_profiles_summary())
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn fix_all_profiles_environment(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<crate::browser::env_audit::FleetAutoFixReport, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.fix_all_profiles_environment(Some(&app)).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn hibernate_all_running_profiles(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    reason: Option<String>,
) -> Result<Vec<HibernatedProfile>, String> {
    let st = state.inner().clone();
    let why = reason.unwrap_or_else(|| "manual-all".into());
    tokio::task::spawn_blocking(move || st.hibernate_all_running_profiles(Some(&app), &why))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}

#[tauri::command]
pub async fn optimize_browser_memory(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: Option<u32>,
    include_manager: Option<bool>,
) -> Result<memory::MemoryTrimReport, String> {
    let st = state.inner().clone();
    let inc_mgr = include_manager.unwrap_or(true);
    tokio::task::spawn_blocking(move || st.optimize_browser_memory(Some(&app), profile_id, inc_mgr))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}
