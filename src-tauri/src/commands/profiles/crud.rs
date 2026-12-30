use crate::browser::fingerprint::FingerprintConfig;
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::{
    ProfileConfig, ProfileView, label, multiline_note, normalize_runtime, now,
};
use serde::Deserialize;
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
pub async fn parse_fingerprint_preset(
    raw_text: String,
    current: FingerprintConfig,
) -> Result<FingerprintConfig, String> {
    crate::browser::fingerprint::preset::parse(&raw_text, &current).map_err(err)
}

#[tauri::command]
pub async fn generate_fingerprint(
    state: State<'_, Arc<AppState>>,
    os: Option<String>,
    current: Option<FingerprintConfig>,
    scope: Option<String>,
    align_kernel_major: Option<String>,
) -> Result<FingerprintConfig, String> {
    // The editor previews repairs on a copy without reseeding, writing, or probing engines.
    if scope.as_deref() == Some("coherence") {
        let mut fp = current.ok_or("请提供当前指纹配置")?;
        for issue in crate::browser::fingerprint::validate_fingerprint_coherence(&fp) {
            fp.repair(issue);
        }
        return Ok(fp);
    }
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
