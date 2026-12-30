use super::dto::FileOfferParams;
use super::profile_access::resolve_synced_profile_for_rpc;
use crate::core::context::AppState;
use crate::core::model::now;
use crate::extensions::hub::safe_component;
use crate::plugins::registry::TransferRecord;
use crate::plugins::transfers;
use crate::sync::blob::pull_blob_task;
use crate::sync::blob::sanitize_received_filename;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use iroh::EndpointId;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(super) async fn handle_file_offer(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: FileOfferParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let ticket_id = parsed.ticket_id.trim().to_owned();
    if ticket_id.is_empty() || ticket_id.len() > 1024 || ticket_id.chars().any(char::is_control) {
        return RpcResponse::err(id, "invalid_params", "Invalid ticketId");
    }
    let expected_sha256 = parsed.sha256.trim().to_ascii_lowercase();
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return RpcResponse::err(
            id,
            "invalid_params",
            "sha256 must be a valid 64-character hex digest",
        );
    }

    let saved_name = sanitize_received_filename(&parsed.file_name);
    let raw_scope = parsed.target_scope.trim();
    let (dest_dir, profile_id, profile_name, sync_uuid, scope_label) =
        if raw_scope.is_empty() || raw_scope.eq_ignore_ascii_case("workbench") {
            let dir = match state.workbench.read() {
                Ok(wb) => wb.effective_download_dir(&state.data_dir),
                Err(_) => return RpcResponse::err(id, "internal_error", "workbench lock poisoned"),
            };
            (
                dir,
                0u32,
                "手机隔空快传 · 工作台".to_owned(),
                String::new(),
                "workbench".to_owned(),
            )
        } else {
            let (pid, pname, suuid) = match resolve_synced_profile_for_rpc(state, raw_scope) {
                Ok(v) => v,
                Err((code, msg)) => return RpcResponse::err(id, code, msg),
            };
            if !safe_component(&suuid) {
                return RpcResponse::err(id, "invalid_params", "Invalid targetScope syncUuid");
            }
            let relative = std::path::Path::new("transfers").join(&suuid);
            let dir = match crate::core::paths::managed(&state.data_dir, &relative) {
                Ok(dir) => dir,
                Err(_) => return RpcResponse::err(id, "io_error", "Unavailable target directory"),
            };
            (
                dir,
                pid,
                format!("手机隔空快传 · {pname}"),
                suuid.clone(),
                suuid,
            )
        };

    if tokio::fs::create_dir_all(&dest_dir).await.is_err() {
        return RpcResponse::err(id, "io_error", "Failed to prepare dest dir");
    }

    let Some(node) = state.sync.current_node() else {
        return RpcResponse::err(id, "node_not_ready", "Desktop sync node is not running");
    };
    if !node.is_trusted(&remote_id) {
        return RpcResponse::err(id, "untrusted", "Device is no longer paired");
    }

    let task_id = transfers::next_transfer_id("tr-airdrop");
    let rec = TransferRecord {
        submitted_by: remote_id.to_string(),
        auto_pull_back: false,
        id: task_id.clone(),
        source: "cloud".into(),
        title: saved_name.clone(),
        url: format!("iroh-blob://{remote_id}/{ticket_id}"),
        profile_id,
        profile_name,
        sync_uuid: sync_uuid.clone(),
        quality: "隔空快传".into(),
        format_id: String::new(),
        subtitles: false,
        file_name: saved_name.clone(),
        referer: String::new(),
        save_dir: dest_dir.display().to_string(),
        output_path: String::new(),
        status: "running".into(),
        percent: 0.0,
        downloaded_bytes: 0,
        total_bytes: Some(parsed.size_bytes),
        speed_bytes_per_sec: 0,
        speed_text: String::new(),
        eta_text: String::new(),
        error: String::new(),
        created_at: now(),
        updated_at: now(),
    };
    let lease = match transfers::acquire_external_transfer(state, emitter, rec) {
        Ok(lease) => lease,
        Err(_) => return RpcResponse::err(id, "busy", "Transfer limit reached"),
    };

    let state_bg = state.clone();
    let emitter_bg = emitter.cloned();
    let saved_name_bg = saved_name.clone();
    let task_id_bg = task_id.clone();

    tokio::spawn(async move {
        let cancel = lease.cancel.clone();
        let _lease = lease;
        let peer_addr = node.resolve_peer_addr(remote_id).await;
        let state_prog = state_bg.clone();
        let emitter_prog = emitter_bg.clone();
        let task_id_prog = task_id_bg.clone();

        let pull = pull_blob_task(
            node.endpoint(),
            peer_addr,
            &ticket_id,
            &dest_dir,
            &saved_name_bg,
            Some(&expected_sha256),
            Some(parsed.size_bytes),
            Some(cancel.clone()),
            &task_id_bg,
            |prog| {
                let speed_text = transfers::format_speed(prog.speed_bytes_per_sec);
                let eta_text =
                    if prog.total_bytes > prog.downloaded_bytes && prog.speed_bytes_per_sec > 0 {
                        transfers::format_eta(
                            (prog.total_bytes - prog.downloaded_bytes) / prog.speed_bytes_per_sec,
                        )
                    } else {
                        String::new()
                    };
                transfers::update_external_transfer(
                    &state_prog,
                    emitter_prog.as_ref(),
                    &task_id_prog,
                    false,
                    |r| {
                        r.downloaded_bytes = prog.downloaded_bytes;
                        r.total_bytes = Some(prog.total_bytes);
                        r.percent = prog.percent;
                        r.speed_bytes_per_sec = prog.speed_bytes_per_sec;
                        r.speed_text = speed_text;
                        r.eta_text = eta_text;
                    },
                );
            },
        );
        tokio::pin!(pull);
        let res = tokio::select! {
            biased;
            _ = node.wait_for_revocation(remote_id) => {
                cancel.store(true, Ordering::Release);
                pull.await
            },
            result = &mut pull => result,
        };

        match res {
            Ok(pull_res) => {
                let saved_path_str = pull_res.saved_path.display().to_string();
                transfers::update_external_transfer(
                    &state_bg,
                    emitter_bg.as_ref(),
                    &task_id_bg,
                    true,
                    |r| {
                        r.status = "completed".into();
                        r.percent = 100.0;
                        r.downloaded_bytes = pull_res.size_bytes;
                        r.total_bytes = Some(pull_res.size_bytes);
                        r.file_name = pull_res.file_name.clone();
                        r.output_path = saved_path_str.clone();
                        r.speed_bytes_per_sec = 0;
                        r.speed_text.clear();
                        r.eta_text.clear();
                        r.error.clear();
                    },
                );
                if let Some(ref emit) = emitter_bg {
                    emit(
                        "sync-file-received",
                        json!({
                            "taskId": task_id_bg,
                            "fileName": pull_res.file_name,
                            "savedPath": saved_path_str,
                            "sizeBytes": pull_res.size_bytes,
                            "sha256": pull_res.sha256,
                            "mime": pull_res.mime,
                            "targetScope": scope_label,
                            "syncUuid": sync_uuid,
                            "fromNodeId": remote_id.to_string(),
                            "resumed": pull_res.resumed_from_offset > 0,
                        }),
                    );
                }
                state_bg.log_activity_with_emitter(
                    emitter_bg.as_ref(),
                    "success",
                    format!("已接收手机隔空快传：{}", pull_res.file_name),
                    saved_path_str,
                );
            }
            Err(e) if e.to_string() == "CANCELLED" || cancel.load(Ordering::Acquire) => {
                transfers::update_external_transfer(
                    &state_bg,
                    emitter_bg.as_ref(),
                    &task_id_bg,
                    true,
                    |r| {
                        r.status = "cancelled".into();
                        r.speed_bytes_per_sec = 0;
                        r.speed_text.clear();
                        r.eta_text.clear();
                        r.error = "已取消接收".into();
                    },
                );
            }
            Err(e) => {
                let msg = e.to_string();
                transfers::update_external_transfer(
                    &state_bg,
                    emitter_bg.as_ref(),
                    &task_id_bg,
                    true,
                    |r| {
                        r.status = "failed".into();
                        r.speed_bytes_per_sec = 0;
                        r.speed_text.clear();
                        r.eta_text.clear();
                        r.error = msg.clone();
                    },
                );
                state_bg.log_activity_with_emitter(
                    emitter_bg.as_ref(),
                    "warn",
                    format!("手机隔空快传失败：{saved_name_bg}"),
                    msg,
                );
            }
        }
    });

    RpcResponse::ok(
        id,
        json!({
            "accepted": true,
            "autoPullStarted": true,
            "savedName": saved_name,
        }),
    )
}
