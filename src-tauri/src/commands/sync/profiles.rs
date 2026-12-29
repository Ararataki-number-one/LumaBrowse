//! Profile sync opt-in, peer handoff, push, pull and remote tab discovery.

use super::{
    events::{emit_sync_changed, tauri_sync_emitter},
    limits::PEER_RPC_TIMEOUT,
};
use crate::commands::err;
use crate::core::{RecoverLock, context::AppState, model::ProfileView};
use crate::sync::{
    node::RpcRequest,
    payload::{
        EnvMergeSummary, PullModules, SyncedEnvPayload, apply_env_payload_to_existing_profile,
        build_env_payload,
    },
    rpc::{
        RemotePeerTab, apply_cookies_to_profile, fetch_remote_tabs_from_peers,
        harvest_profile_cookies_and_tabs,
    },
};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, State};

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
