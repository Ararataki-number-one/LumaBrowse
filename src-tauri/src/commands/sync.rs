//! Tauri IPC commands for LumaPocket Sync v2.0 ("手机互联") & standard `age` `.lpenv` bundles.

use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use iroh::EndpointId;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::commands::err;
use crate::core::model::{ProfileView, now_ms};
use crate::core::state::AppState;
use crate::core::storage::atomic_write;
use crate::sync::manager::{ActivePairingView, SyncManager, SyncStatusView};
use crate::sync::node::{RpcRequest, client_rpc_call};
use crate::sync::payload::{
    BUNDLE_SCHEMA_V2, EnvMergeSummary, LpenvBundle, LpenvImportReport, LpenvPreviewReport,
    PullModules, SyncedEnvPayload, apply_env_payload_to_existing_profile, build_env_payload,
    commit_lpenv_bundle, decrypt_lpenv_bundle, encrypt_lpenv_bundle, preview_lpenv_bundle,
};
use crate::sync::rpc::{apply_cookies_to_profile, harvest_profile_cookies_and_tabs};

const PEER_RPC_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LpenvExportReport {
    pub output_path: String,
    pub environment_count: usize,
    pub total_cookies: usize,
    pub total_vault_entries: usize,
    pub bytes_written: usize,
    pub armored: bool,
}

fn emit_sync_changed(app: &AppHandle, reason: &str) {
    let _ = app.emit("sync-state-changed", json!({ "reason": reason }));
}

/// Creates a `SyncEventEmitter` forwarding sync engine events to the Tauri `AppHandle`.
pub fn tauri_sync_emitter(app: AppHandle) -> crate::sync::SyncEventEmitter {
    Arc::new(move |event: &str, payload: Value| {
        let _ = app.emit(event, payload);
    })
}

#[tauri::command]
pub async fn sync_get_status(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<SyncStatusView, String> {
    if state.sync.current_node().is_none() {
        let state_arc = state.inner().clone();
        let emitter = tauri_sync_emitter(app);
        tauri::async_runtime::spawn(async move {
            let _ = state_arc
                .sync
                .ensure_started(state_arc.clone(), Some(emitter), None)
                .await;
        });
    }
    Ok(state.sync.status_view(&state))
}

#[tauri::command]
pub async fn sync_start_pairing(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ActivePairingView, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let session = node.start_pairing_session().map_err(err)?;
    let view = SyncManager::build_active_pairing_view(&node, &session).map_err(err)?;
    emit_sync_changed(&app, "pairing_started");
    state.log_activity(
        Some(&app),
        "info",
        "已生成手机互联配对二维码（5 分钟有效）",
        "仅允许一次性 CSPRNG 配对码与人工确认",
    );
    Ok(view)
}

#[tauri::command]
pub async fn sync_cancel_pairing(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    if let Some(node) = state.sync.current_node() {
        node.cancel_pairing_session();
    }
    emit_sync_changed(&app, "pairing_cancelled");
    Ok(())
}

#[tauri::command]
pub async fn sync_respond_pair_request(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request_id: String,
    approve: bool,
) -> Result<(), String> {
    let view = state
        .sync
        .respond_pair_request(&request_id, approve)
        .map_err(err)?;
    state.log_activity(
        Some(&app),
        if approve { "success" } else { "warn" },
        if approve {
            format!("已批准手机「{}」加入信任设备", view.device_name)
        } else {
            format!("已拒绝手机「{}」的配对请求", view.device_name)
        },
        view.platform,
    );
    emit_sync_changed(
        &app,
        if approve {
            "pair_approved"
        } else {
            "pair_rejected"
        },
    );
    Ok(())
}

#[tauri::command]
pub async fn sync_remove_trusted_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    node_id: String,
) -> Result<bool, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let id = EndpointId::from_str(node_id.trim()).map_err(|_| "无效的节点 ID")?;
    let removed = node.remove_trusted_peer(&id).map_err(err)?;
    if removed {
        state.log_activity(
            Some(&app),
            "info",
            "已解除信任的互联设备",
            format!("{}…", node_id.chars().take(12).collect::<String>()),
        );
        emit_sync_changed(&app, "peer_removed");
    }
    Ok(removed)
}

#[tauri::command]
pub fn sync_set_profile_enabled(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    enabled: bool,
) -> Result<ProfileView, String> {
    let view = {
        let mut lib = state.library.write().unwrap();
        let p = lib.get_mut(profile_id).map_err(err)?;
        p.ensure_sync_uuid();
        p.sync_to_phone = enabled;
        p.bump_sync_revision();
        p.view()
    };
    state.persist().map_err(err)?;
    state.emit_state_changed(Some(&app), "sync_set_profile_enabled");
    emit_sync_changed(&app, "profile_sync_toggled");
    state.log_activity(
        Some(&app),
        "info",
        if enabled {
            format!("窗口「{}」已开启手机互通同步", view.config.name)
        } else {
            format!("窗口「{}」已关闭手机互通同步", view.config.name)
        },
        "",
    );
    Ok(view)
}

#[tauri::command]
pub fn sync_dismiss_handoff_notice(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<ProfileView, String> {
    let view = {
        let mut lib = state.library.write().unwrap();
        let p = lib.get_mut(profile_id).map_err(err)?;
        p.phone_handoff_pending = false;
        p.view()
    };
    state.persist().map_err(err)?;
    state.emit_state_changed(Some(&app), "sync_dismiss_handoff_notice");
    emit_sync_changed(&app, "handoff_dismissed");
    Ok(view)
}

#[tauri::command]
pub async fn sync_pull_profile_from_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    node_id: String,
) -> Result<EnvMergeSummary, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let peer_addr = state.sync.resolve_peer_addr(&node_id).await.map_err(err)?;
    if !node.is_trusted(&peer_addr.id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let sync_uuid = {
        let lib = state.library.read().unwrap();
        let p = lib.get(profile_id).map_err(err)?;
        if !p.sync_to_phone {
            return Err("该窗口尚未开启手机互通同步".into());
        }
        p.sync_uuid.clone()
    };

    let req = RpcRequest {
        id: format!("pc-pull-{}", uuid::Uuid::new_v4()),
        method: "env.pull".to_owned(),
        params: json!({
            "syncUuid": sync_uuid,
            "modules": ["cookies", "vault", "bookmarks", "tabs"]
        }),
    };
    let resp = tokio::time::timeout(
        PEER_RPC_TIMEOUT,
        client_rpc_call(node.endpoint(), peer_addr, &req),
    )
    .await
    .map_err(|_| "连接手机超时，请确认手机端处于在线状态")?
    .map_err(err)?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端返回拉取失败".to_owned());
        return Err(msg);
    }

    let result = resp.result.ok_or("手机端未返回环境载荷")?;
    let payload_val = result.get("payload").cloned().unwrap_or(result);
    let payload: SyncedEnvPayload =
        serde_json::from_value(payload_val).map_err(|e| format!("解析手机端环境载荷失败：{e}"))?;

    let (summary, cookie_items) = {
        let mut lib = state.library.write().unwrap();
        let res =
            apply_env_payload_to_existing_profile(&mut lib, profile_id, &payload, true, false)
                .map_err(err)?;
        if let Ok(p) = lib.get_mut(profile_id) {
            // Desktop just pulled the freshest state from phone -> handoff notice fulfilled!
            p.phone_handoff_pending = false;
        }
        res
    };

    apply_cookies_to_profile(&state, profile_id, &cookie_items)?;
    state.persist().map_err(err)?;
    state.emit_state_changed(Some(&app), "sync_pull_from_peer");
    emit_sync_changed(&app, "profile_pulled");
    state.log_activity(
        Some(&app),
        "success",
        format!("已从手机拉取窗口 #{profile_id} 最新 Cookie 与标签"),
        format!("Cookie {} 条 · 桌面 46 项指纹零改动", summary.total_cookies),
    );
    Ok(summary)
}

#[tauri::command]
pub async fn sync_push_profile_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    node_id: String,
    handoff: bool,
) -> Result<Value, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let peer_addr = state.sync.resolve_peer_addr(&node_id).await.map_err(err)?;
    if !node.is_trusted(&peer_addr.id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let state_clone = state.inner().clone();
    let (was_running, payload) =
        tokio::task::spawn_blocking(move || -> Result<(bool, SyncedEnvPayload), String> {
            {
                let mut lib = state_clone.library.write().unwrap();
                let p = lib.get_mut(profile_id).map_err(err)?;
                p.ensure_sync_uuid();
                if !p.sync_to_phone {
                    p.sync_to_phone = true;
                    p.bump_sync_revision();
                }
            }
            let (running, cookies, tabs) =
                harvest_profile_cookies_and_tabs(&state_clone, profile_id);
            let lib = state_clone.library.read().unwrap();
            let p = lib.get(profile_id).map_err(err)?;
            let payload = build_env_payload(&lib, p, &cookies, &tabs, PullModules::all());
            Ok((running, payload))
        })
        .await
        .map_err(|e| e.to_string())??;

    let req = RpcRequest {
        id: format!("pc-push-{}", uuid::Uuid::new_v4()),
        method: "env.push".to_owned(),
        params: json!({
            "payload": payload,
            "handoff": handoff,
        }),
    };
    let resp = tokio::time::timeout(
        PEER_RPC_TIMEOUT,
        client_rpc_call(node.endpoint(), peer_addr, &req),
    )
    .await
    .map_err(|_| "推送到手机超时，请确认手机端在线")?
    .map_err(err)?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端拒收同步数据".to_owned());
        return Err(msg);
    }

    if handoff && was_running {
        let _ = state.close_profile(Some(&app), profile_id);
    }
    if handoff {
        if let Ok(mut lib) = state.library.write()
            && let Ok(p) = lib.get_mut(profile_id)
        {
            p.phone_handoff_pending = true;
        }
        let _ = state.persist();
    }

    state.emit_state_changed(Some(&app), "sync_push_to_peer");
    emit_sync_changed(&app, "profile_pushed");
    state.log_activity(
        Some(&app),
        "success",
        if handoff {
            format!("已将窗口 #{profile_id} 接力推送至手机")
        } else {
            format!("已将窗口 #{profile_id} 同步推送至手机")
        },
        if handoff && was_running {
            "已自动关闭电脑窗口防撞号"
        } else {
            "端到端加密传输完成"
        },
    );

    Ok(resp.result.unwrap_or_else(|| json!({ "ok": true })))
}

#[tauri::command]
pub async fn sync_export_lpenv(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_ids: Vec<u32>,
    output_path: String,
    passphrase: Option<String>,
    recipient_x25519: Option<String>,
    armored: Option<bool>,
) -> Result<LpenvExportReport, String> {
    if profile_ids.is_empty() {
        return Err("请至少选择一个要导出的浏览器环境".into());
    }
    let clean_path = output_path.trim().to_owned();
    if clean_path.is_empty() {
        return Err("导出文件路径不能为空".into());
    }
    let use_armor = armored.unwrap_or(false);
    let state_arc = state.inner().clone();

    let report = tokio::task::spawn_blocking(move || -> Result<LpenvExportReport, String> {
        let mut envs = Vec::with_capacity(profile_ids.len());
        let mut total_cookies = 0usize;
        let mut total_vault = 0usize;

        for &pid in &profile_ids {
            let (_, cookies, tabs) = harvest_profile_cookies_and_tabs(&state_arc, pid);
            let lib = state_arc.library.read().unwrap();
            let p = lib.get(pid).map_err(err)?;
            let payload = build_env_payload(&lib, p, &cookies, &tabs, PullModules::all());
            total_cookies += payload.cookies.len();
            total_vault += payload.vault.len();
            envs.push(payload);
        }

        let bundle = LpenvBundle {
            schema: BUNDLE_SCHEMA_V2.to_owned(),
            exported_at_ms: now_ms(),
            environments: envs,
        };
        let encrypted = encrypt_lpenv_bundle(
            &bundle,
            passphrase.as_deref(),
            recipient_x25519.as_deref(),
            use_armor,
        )
        .map_err(err)?;
        atomic_write(Path::new(&clean_path), &encrypted).map_err(err)?;

        Ok(LpenvExportReport {
            output_path: clean_path,
            environment_count: bundle.environments.len(),
            total_cookies,
            total_vault_entries: total_vault,
            bytes_written: encrypted.len(),
            armored: use_armor,
        })
    })
    .await
    .map_err(|e| e.to_string())??;

    state.log_activity(
        Some(&app),
        "success",
        format!(
            "已导出 {} 个环境至 .lpenv 加密包（age v1）",
            report.environment_count
        ),
        format!(
            "Cookie {} 条 · 账号 {} 条 · {} KB",
            report.total_cookies,
            report.total_vault_entries,
            (report.bytes_written / 1024).max(1)
        ),
    );
    Ok(report)
}

#[tauri::command]
pub async fn sync_preview_lpenv(
    state: State<'_, Arc<AppState>>,
    input_path: String,
    passphrase: Option<String>,
    identity_x25519: Option<String>,
) -> Result<LpenvPreviewReport, String> {
    let state_arc = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<LpenvPreviewReport, String> {
        let raw = fs::read(input_path.trim()).map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;
        let lib = state_arc.library.read().unwrap();
        Ok(preview_lpenv_bundle(&lib, &bundle))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sync_import_lpenv(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input_path: String,
    passphrase: Option<String>,
    identity_x25519: Option<String>,
    selected_uuids: Vec<String>,
) -> Result<LpenvImportReport, String> {
    let state_arc = state.inner().clone();
    let report = tokio::task::spawn_blocking(move || -> Result<LpenvImportReport, String> {
        let raw = fs::read(input_path.trim()).map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;

        let (report, cookies_per_profile) = {
            let mut lib = state_arc.library.write().unwrap();
            commit_lpenv_bundle(&mut lib, &bundle, &selected_uuids).map_err(err)?
        };

        for (pid, cookie_items) in cookies_per_profile {
            let _ = apply_cookies_to_profile(&state_arc, pid, &cookie_items);
        }

        state_arc.persist().map_err(err)?;
        Ok(report)
    })
    .await
    .map_err(|e| e.to_string())??;

    state.emit_state_changed(Some(&app), "sync_import_lpenv");
    emit_sync_changed(&app, "lpenv_imported");
    state.log_activity(
        Some(&app),
        "success",
        format!(
            "已从 .lpenv 导入：新增 {} / 更新 {} 个环境",
            report.created_profiles, report.updated_profiles
        ),
        format!(
            "Cookie {} 条 · 账号 +{}/~{}/冲突 {}",
            report.cookies_staged, report.vault.added, report.vault.updated, report.vault.conflicts
        ),
    );
    Ok(report)
}
