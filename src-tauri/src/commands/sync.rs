//! Tauri IPC commands for LumaPocket Sync v2.0 ("手机互联") & standard `age` `.lpenv` bundles.

use crate::core::RecoverLock;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use iroh::EndpointId;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::commands::err;
use crate::core::context::AppState;
use crate::core::model::{ProfileView, now_ms};
use crate::core::storage::atomic_write;
use crate::sync::manager::{ActivePairingView, InboxItem, SyncManager, SyncStatusView};
use crate::sync::node::RpcRequest;
use crate::sync::payload::{
    BUNDLE_SCHEMA_V2, EnvMergeSummary, LpenvBundle, LpenvImportReport, LpenvPreviewReport,
    PullModules, SyncedEnvPayload, apply_env_payload_to_existing_profile, build_env_payload,
    commit_lpenv_bundle, decrypt_lpenv_bundle, encrypt_lpenv_bundle, preview_lpenv_bundle,
};
use crate::sync::rpc::{
    RemotePeerTab, apply_cookies_to_profile, fetch_remote_tabs_from_peers,
    harvest_profile_cookies_and_tabs,
};
use crate::sync::workbench_sync::{
    WorkbenchSyncPayload, WorkbenchSyncResponse, build_local_workbench_sync_payload,
    merge_workbench_sync,
};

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
pub fn tauri_sync_emitter(app: AppHandle) -> crate::sync::emitter::SyncEventEmitter {
    Arc::new(move |event: &str, payload: Value| {
        let _ = app.emit(event, payload);
    })
}

#[tauri::command]
pub async fn sync_get_status(
    passive: Option<bool>,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<SyncStatusView, String> {
    if passive == Some(true) {
        // Reuse the shell's post-paint status query as the readiness signal.
        state.first_paint.notify_one();
    } else if state.sync.current_node().is_none() {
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
pub async fn sync_set_profile_enabled(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    enabled: bool,
) -> Result<ProfileView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let view = {
            let mut lib = state.library.write().or_recover();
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
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn sync_dismiss_handoff_notice(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<ProfileView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let view = {
            let mut lib = state.library.write().or_recover();
            let p = lib.get_mut(profile_id).map_err(err)?;
            p.phone_handoff_pending = false;
            p.view()
        };
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "sync_dismiss_handoff_notice");
        emit_sync_changed(&app, "handoff_dismissed");
        Ok(view)
    })
    .await
    .map_err(err)?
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
    let peer_id: iroh::EndpointId = node_id.trim().parse().map_err(|_| "无效的对端节点 ID")?;
    if !node.is_trusted(&peer_id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let sync_uuid = {
        let lib = state.library.read().or_recover();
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
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "连接手机超时，请确认手机端处于在线状态".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端返回拉取失败".to_owned());
        return Err(msg);
    }

    let result = resp.result.ok_or("手机端未返回环境载荷")?;
    let payload: SyncedEnvPayload = crate::sync::rpc::unpack_env_pull_result(result)
        .map_err(|e| format!("解析手机端环境载荷失败：{e}"))?;

    let (mut summary, cookie_items) = {
        let mut lib = state.library.write().or_recover();
        let res =
            apply_env_payload_to_existing_profile(&mut lib, profile_id, &payload, true, false)
                .map_err(err)?;
        if let Ok(p) = lib.get_mut(profile_id) {
            // Desktop just pulled the freshest state from phone -> handoff notice fulfilled!
            p.phone_handoff_pending = false;
        }
        res
    };

    summary.total_cookies = apply_cookies_to_profile(&state, profile_id, &cookie_items)?;
    let writer = state.inner().clone();
    tokio::task::spawn_blocking(move || writer.persist())
        .await
        .map_err(err)?
        .map_err(err)?;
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
    let peer_id: iroh::EndpointId = node_id.trim().parse().map_err(|_| "无效的对端节点 ID")?;
    if !node.is_trusted(&peer_id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let state_clone = state.inner().clone();
    let (was_running, payload) =
        tokio::task::spawn_blocking(move || -> Result<(bool, SyncedEnvPayload), String> {
            {
                let mut lib = state_clone.library.write().or_recover();
                let p = lib.get_mut(profile_id).map_err(err)?;
                p.ensure_sync_uuid();
                if !p.sync_to_phone {
                    p.sync_to_phone = true;
                    p.bump_sync_revision();
                }
            }
            let (running, cookies, tabs) =
                harvest_profile_cookies_and_tabs(&state_clone, profile_id);
            let lib = state_clone.library.read().or_recover();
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
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "推送到手机超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端拒收同步数据".to_owned());
        return Err(msg);
    }

    if handoff {
        let state = state.inner().clone();
        let app = app.clone();
        tokio::task::spawn_blocking(move || {
            if was_running {
                let _ = state.close_profile(Some(&app), profile_id);
            }
            if let Ok(p) = state.library.write().or_recover().get_mut(profile_id) {
                p.phone_handoff_pending = true;
            }
            state.persist().map_err(err)
        })
        .await
        .map_err(err)??;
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
    let passphrase = zeroize::Zeroizing::new(passphrase);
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
            let lib = state_arc.library.read().or_recover();
            let p = lib.get(pid).map_err(err)?;
            let payload = build_env_payload(&lib, p, &cookies, &tabs, PullModules::all());
            total_cookies += payload.cookies.len();
            total_vault += payload.vault.len();
            envs.push(payload);
        }

        let bundle = LpenvBundle {
            ai_quota_pool: None,
            vault: vec![],
            workbench: None,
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
    let passphrase = zeroize::Zeroizing::new(passphrase);
    let identity_x25519 = zeroize::Zeroizing::new(identity_x25519);
    let state_arc = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<LpenvPreviewReport, String> {
        let raw = crate::sync::payload::read_bundle(input_path.trim())
            .map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;
        let lib = state_arc.library.read().or_recover();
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
    let passphrase = zeroize::Zeroizing::new(passphrase);
    let identity_x25519 = zeroize::Zeroizing::new(identity_x25519);
    let state_arc = state.inner().clone();
    let report = tokio::task::spawn_blocking(move || -> Result<LpenvImportReport, String> {
        let raw = crate::sync::payload::read_bundle(input_path.trim())
            .map_err(|e| format!("读取 .lpenv 文件失败：{e}"))?;
        let bundle = decrypt_lpenv_bundle(&raw, passphrase.as_deref(), identity_x25519.as_deref())
            .map_err(err)?;

        let (report, cookies_per_profile) = {
            let mut lib = state_arc.library.write().or_recover();
            commit_lpenv_bundle(&mut lib, &bundle, &selected_uuids).map_err(err)?
        };

        for (pid, cookie_items) in cookies_per_profile {
            if apply_cookies_to_profile(&state_arc, pid, &cookie_items)? != cookie_items.len() {
                return Err("Cookie 暂存容量不足，部分未导入".into());
            }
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

#[tauri::command]
pub async fn sync_send_file_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    file_path: String,
    node_id: String,
    target_scope: Option<String>,
) -> Result<Value, String> {
    let clean_path = file_path.trim().to_owned();
    if clean_path.is_empty() {
        return Err("请选择要发送的本地文件".into());
    }
    let scope = target_scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("workbench")
        .to_owned();

    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let peer_id: iroh::EndpointId = node_id.trim().parse().map_err(|_| "无效的对端节点 ID")?;
    if !node.is_trusted(&peer_id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let peer_id_str = peer_id.to_string();
    let ticket_store = state.sync.blob_tickets();
    let path_for_hash = clean_path.clone();
    let ticket = tokio::task::spawn_blocking(move || {
        ticket_store.mint_ticket(&peer_id_str, Path::new(&path_for_hash))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;

    let req = RpcRequest {
        id: format!("pc-offer-{}", uuid::Uuid::new_v4()),
        method: "file.offer".to_owned(),
        params: json!({
            "ticketId": ticket.ticket_id,
            "fileName": ticket.file_name,
            "sizeBytes": ticket.size_bytes,
            "sha256": ticket.sha256,
            "mime": ticket.mime,
            "targetScope": scope,
        }),
    };
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "连接手机超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端拒收隔空快传文件".to_owned());
        return Err(msg);
    }

    let peer_res = resp.result.unwrap_or_else(|| json!({ "accepted": true }));
    state.log_activity(
        Some(&app),
        "success",
        format!("已向手机发送隔空快传：{}", ticket.file_name),
        format!("{} 字节 · 范围 {}", ticket.size_bytes, scope),
    );
    Ok(json!({
        "ok": true,
        "accepted": peer_res.get("accepted").and_then(Value::as_bool).unwrap_or(true),
        "autoPullStarted": peer_res.get("autoPullStarted").and_then(Value::as_bool).unwrap_or(false),
        "savedName": peer_res.get("savedName").and_then(Value::as_str).unwrap_or(&ticket.file_name),
        "ticketId": ticket.ticket_id,
        "fileName": ticket.file_name,
        "sizeBytes": ticket.size_bytes,
        "sha256": ticket.sha256,
        "mime": ticket.mime,
        "targetScope": scope,
    }))
}

#[tauri::command]
pub async fn sync_workbench_with_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    node_id: String,
) -> Result<WorkbenchSyncResponse, String> {
    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let peer_id: iroh::EndpointId = node_id.trim().parse().map_err(|_| "无效的对端节点 ID")?;
    if !node.is_trusted(&peer_id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let state_snap = state.inner().clone();
    let local_payload =
        tokio::task::spawn_blocking(move || build_local_workbench_sync_payload(&state_snap))
            .await
            .map_err(|e| e.to_string())?
            .map_err(err)?;

    let req = RpcRequest {
        id: format!("pc-wb-sync-{}", uuid::Uuid::new_v4()),
        method: "workbench.sync".to_owned(),
        params: serde_json::to_value(&local_payload).map_err(err)?,
    };
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "同步工作台超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端工作台同步失败".to_owned());
        return Err(msg);
    }

    let result = resp.result.ok_or("手机端未返回工作台同步数据")?;
    let peer_wb: WorkbenchSyncResponse =
        serde_json::from_value(result).map_err(|e| format!("解析手机端工作台数据失败：{e}"))?;

    let state_merge = state.inner().clone();
    let merged = tokio::task::spawn_blocking(move || {
        merge_workbench_sync(
            &state_merge,
            WorkbenchSyncPayload {
                memos: peer_wb.memos,
                cloud_bookmarks: peer_wb.cloud_bookmarks,
                web_tools: peer_wb.web_tools,
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;

    let _ = app.emit(
        "sync-workbench-updated",
        json!({
            "serverNowMs": merged.server_now_ms,
            "stats": merged.stats,
        }),
    );
    state.emit_state_changed(Some(&app), "sync_workbench");
    emit_sync_changed(&app, "workbench_synced");
    state.log_activity(
        Some(&app),
        "success",
        "已与手机完成 Bento 工作台双向同步",
        format!(
            "便签 {} · 网盘收藏 {} · 工具卡 {}",
            merged.stats.memos_merged, merged.stats.bookmarks_merged, merged.stats.tools_merged
        ),
    );
    Ok(merged)
}

#[tauri::command]
pub async fn sync_send_inbox_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    node_id: String,
    scope: String,
    kind: String,
    content: String,
    title: Option<String>,
) -> Result<Value, String> {
    if content.is_empty() {
        return Err("投送内容不能为空".into());
    }
    if content.len() > 64 * 1024 {
        return Err("投送内容超过 64 KiB 限制".into());
    }
    let clean_kind = kind.trim().to_ascii_lowercase();
    if !matches!(clean_kind.as_str(), "url" | "text" | "totp") {
        return Err("不支持的投送类型（仅支持 url / text / totp）".into());
    }
    let clean_scope = {
        let s = scope.trim();
        if s.is_empty() {
            "clipboard".to_owned()
        } else {
            s.to_owned()
        }
    };
    let clean_title = title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match clean_kind.as_str() {
            "url" => "来自电脑的链接".to_owned(),
            "totp" => "来自电脑的验证码".to_owned(),
            _ => "来自电脑的文本".to_owned(),
        });

    let node = state
        .sync
        .ensure_started(
            state.inner().clone(),
            Some(tauri_sync_emitter(app.clone())),
            None,
        )
        .await
        .map_err(err)?;
    let peer_id: iroh::EndpointId = node_id.trim().parse().map_err(|_| "无效的对端节点 ID")?;
    if !node.is_trusted(&peer_id) {
        return Err("目标设备不在信任白名单中".into());
    }

    let item_id = uuid::Uuid::new_v4().to_string();
    let req = RpcRequest {
        id: format!("pc-inbox-{}", uuid::Uuid::new_v4()),
        method: "inbox.send".to_owned(),
        params: json!({
            "id": item_id,
            "scope": clean_scope,
            "kind": clean_kind,
            "content": content,
            "title": clean_title,
            "createdAtMs": now_ms(),
        }),
    };
    let resp = node
        .rpc_call(peer_id, &req, PEER_RPC_TIMEOUT)
        .await
        .map_err(|e| {
            if e.is::<tokio::time::error::Elapsed>() {
                "投送到手机超时，请确认手机端在线".to_owned()
            } else {
                err(e)
            }
        })?;

    if !resp.ok {
        let msg = resp
            .error
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| "手机端拒收投送内容".to_owned());
        return Err(msg);
    }

    // Never log raw `content` so secrets/TOTP stay out of activity logs
    state.log_activity(
        Some(&app),
        "info",
        format!("已向手机投送：{clean_title}"),
        format!("类型：{clean_kind} · 范围：{clean_scope}"),
    );
    let peer_res = resp
        .result
        .unwrap_or_else(|| json!({ "delivered": true, "scope": clean_scope }));
    Ok(json!({
        "id": item_id,
        "delivered": peer_res.get("delivered").and_then(Value::as_bool).unwrap_or(true),
        "scope": peer_res.get("scope").and_then(Value::as_str).unwrap_or(&clean_scope),
    }))
}

#[tauri::command]
pub fn sync_list_inbox(state: State<'_, Arc<AppState>>) -> Vec<InboxItem> {
    state.sync.list_inbox()
}

#[tauri::command]
pub fn sync_dismiss_inbox_item(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> bool {
    let removed = state.sync.dismiss_inbox_item(&id);
    if removed {
        let _ = app.emit("sync-inbox-updated", json!({ "dismissedId": id }));
    }
    removed
}

#[tauri::command]
pub async fn sync_fetch_remote_tabs(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<RemotePeerTab>, String> {
    let Some(node) = state.sync.current_node() else {
        let state_arc = state.inner().clone();
        let emitter = tauri_sync_emitter(app);
        tauri::async_runtime::spawn(async move {
            let _ = state_arc
                .sync
                .ensure_started(state_arc.clone(), Some(emitter), None)
                .await;
        });
        return Ok(Vec::new());
    };
    Ok(fetch_remote_tabs_from_peers(&node).await)
}

use crate::sync::{
    cloud_sync::{self, Action, CloudInput},
    companions::{self, LaunchInput},
};
#[tauri::command]
pub async fn sync_get_companion_status(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let a = state.inner().clone();
    let (apollo, scrcpy) = tokio::join!(
        tokio::task::spawn_blocking(move || a.sync.companions.apollo()),
        companions::status(&state.data_dir)
    );
    Ok(
        json!({"apollo":apollo.map_err(|_|"检测失败")?,"scrcpy":scrcpy,"recentRemoteControls":*state.sync.companions.recent.lock().or_recover()}),
    )
}
#[tauri::command]
pub async fn sync_install_scrcpy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let slot = &state.sync.companions.install;
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut lock = slot.lock().or_recover();
        if lock.is_some() {
            return Err("正在安装".into());
        }
        *lock = Some(tx);
    }
    let result = companions::install(&state.data_dir, tauri_sync_emitter(app), rx).await;
    let cancelled = slot.lock().or_recover().take().is_none();
    result.map_err(|_| {
        if cancelled {
            "已取消安装"
        } else {
            "安装失败，请检查网络与官方发行包校验信息"
        }
        .into()
    })
}
#[tauri::command]
pub fn sync_cancel_scrcpy_install(state: State<'_, Arc<AppState>>) {
    if let Some(tx) = state.sync.companions.install.lock().or_recover().take() {
        let _ = tx.send(());
    }
}
#[tauri::command]
pub async fn sync_list_adb_devices(state: State<'_, Arc<AppState>>) -> Result<Vec<Value>, String> {
    companions::list(&state.data_dir)
        .await
        .map_err(|_| "读取设备失败，请检查 adb 与 USB 授权".into())
}
#[tauri::command]
pub async fn sync_connect_adb_wireless(
    state: State<'_, Arc<AppState>>,
    host_port: String,
) -> Result<(), String> {
    companions::connect(&state.data_dir, &host_port)
        .await
        .map_err(|_| "连接失败，请检查无线调试地址与端口".into())
}
#[tauri::command]
pub async fn sync_launch_scrcpy(
    state: State<'_, Arc<AppState>>,
    input: LaunchInput,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        companions::launch(&state.data_dir, input)
            .map_err(|_| "未启动投屏，请检查设备、工具与运行模式".into())
    })
    .await
    .map_err(err)?
}
#[tauri::command]
pub async fn sync_open_external_url(url: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        companions::open_url(&url).map_err(|_| "未打开外部地址".into())
    })
    .await
    .map_err(err)?
}
#[tauri::command]
pub async fn sync_run_diagnostics(
    state: State<'_, Arc<AppState>>,
    node_id: Option<String>,
    reset: Option<bool>,
) -> Result<Value, String> {
    crate::sync::diagnostics::run(state.inner(), node_id.as_deref(), reset.unwrap_or(false))
        .await
        .map_err(|_| "诊断失败，请先启动并配对互联节点".to_owned())
}
#[tauri::command]
pub async fn ai_copy_guide(state: State<'_, Arc<AppState>>, kind: String) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        crate::sync::ai_quota::copy_guide(&state, &kind).map_err(str::to_owned)
    })
    .await
    .map_err(err)?
}
#[tauri::command]
pub async fn ai_quota_command(
    state: State<'_, Arc<AppState>>,
    input: Value,
) -> Result<Value, String> {
    crate::sync::ai_quota::command(state.inner().clone(), input, true)
        .await
        .map_err(str::to_owned)
}
#[tauri::command]
pub async fn cloud_sync_get_config(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || cloud_sync::get(&state).map_err(err))
        .await
        .map_err(err)?
}
#[tauri::command]
pub async fn cloud_sync_save_config(
    state: State<'_, Arc<AppState>>,
    input: CloudInput,
) -> Result<Value, String> {
    cloud_sync::save(&state, input).await.map_err(err)
}
#[tauri::command]
pub async fn cloud_sync_test_connection(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    cloud_sync::run(state.inner().clone(), Action::Test)
        .await
        .map_err(err)
}
#[tauri::command]
pub async fn cloud_sync_push_now(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    cloud_sync::run(state.inner().clone(), Action::Push)
        .await
        .map_err(err)
}
#[tauri::command]
pub async fn cloud_sync_preview_pull(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    cloud_sync::run(state.inner().clone(), Action::Preview)
        .await
        .map_err(err)
}
#[tauri::command]
pub async fn cloud_sync_pull_commit(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    selected_uuids: Vec<String>,
    include_workbench: bool,
) -> Result<Value, String> {
    let v = cloud_sync::run(
        state.inner().clone(),
        Action::Restore(selected_uuids, include_workbench),
    )
    .await
    .map_err(err)?;
    if v["status"] != "Committed" && v["status"] != "Partial" {
        return Ok(v);
    }
    state.emit_state_changed(Some(&app), "cloud_restore");
    emit_sync_changed(&app, "cloud_restore");
    let _ = app.emit("sync-workbench-updated", json!({"stats":v["workbench"]}));
    Ok(v)
}
