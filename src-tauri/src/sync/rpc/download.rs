use super::dto::DownloadStatusParams;
use super::dto::DownloadStatusTask;
use super::dto::DownloadSubmitParams;
use super::profile_access::resolve_synced_profile_for_rpc;
use crate::core::context::AppState;
use crate::network::address::valid;
use crate::plugins::cloud_drive;
use crate::plugins::media_engine::MediaDownloadInput;
use crate::plugins::registry::TransferRecord;
use crate::plugins::transfers;
use crate::plugins::transfers::DirectDownloadInput;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use iroh::EndpointId;
use serde_json::Value;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

pub(super) fn handle_download_submit(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: DownloadSubmitParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let raw_text = parsed.raw_text.trim();
    if raw_text.is_empty() {
        return RpcResponse::err(id, "invalid_params", "rawText must not be empty");
    }

    let (profile_id, _profile_name, resolved_sync_uuid) =
        match resolve_synced_profile_for_rpc(state, &parsed.sync_uuid) {
            Ok(v) => v,
            Err((code, msg)) => return RpcResponse::err(id, code, msg),
        };

    let kind = parsed.kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "video" => {
            let video_url = if valid(raw_text) {
                raw_text.to_owned()
            } else {
                let links = cloud_drive::parse_cloud_share_text(raw_text);
                match links
                    .into_iter()
                    .find(|l| valid(&l.clean_url))
                    .map(|l| l.clean_url)
                {
                    Some(u) => u,
                    None => {
                        return RpcResponse::err(
                            id,
                            "invalid_params",
                            "未识别到合法的视频页面链接（需要 http:// 或 https://）",
                        );
                    }
                }
            };
            let format_id = if parsed.quality.trim().is_empty() {
                "best".to_owned()
            } else {
                parsed.quality.trim().to_owned()
            };
            let input = MediaDownloadInput {
                url: video_url,
                title: None,
                profile_id,
                sync_uuid: Some(resolved_sync_uuid),
                format_id,
                quality_label: None,
                subtitles: None,
                save_dir: None,
            };
            match transfers::enqueue_media_for_peer(
                emitter.cloned(),
                state.clone(),
                input,
                Some((remote_id, parsed.auto_pull_back)),
            ) {
                Ok(rec) => RpcResponse::ok(
                    id,
                    json!({
                        "taskId": rec.id,
                        "status": rec.status,
                        "title": rec.title,
                    }),
                ),
                Err(e) => RpcResponse::err(id, "enqueue_failed", e.to_string()),
            }
        }
        "cloud" => {
            let links = cloud_drive::parse_cloud_share_text(raw_text);
            let direct_url = links
                .iter()
                .find(|l| l.supports_direct_download && valid(&l.clean_url))
                .map(|l| l.clean_url.clone())
                .or_else(|| {
                    if links.is_empty() && valid(raw_text) {
                        Some(raw_text.to_owned())
                    } else {
                        None
                    }
                });

            let Some(url) = direct_url else {
                if links.iter().any(|l| l.link_kind == "cloud_share") {
                    return RpcResponse::err(
                        id,
                        "direct_url_required",
                        "检测到网盘分享页面链接（非直链），远程代下仅支持 HTTP/HTTPS 直链或视频链接",
                    );
                }
                return RpcResponse::err(
                    id,
                    "invalid_params",
                    "未识别到可直链下载的 HTTP/HTTPS 地址，请提供直链或视频链接",
                );
            };

            let input = DirectDownloadInput {
                url,
                title: None,
                file_name: None,
                profile_id,
                sync_uuid: Some(resolved_sync_uuid),
                referer: None,
                user_agent: None,
                save_dir: None,
            };
            match transfers::enqueue_direct_for_peer(
                emitter.cloned(),
                state.clone(),
                input,
                Some((remote_id, parsed.auto_pull_back)),
            ) {
                Ok(rec) => RpcResponse::ok(
                    id,
                    json!({
                        "taskId": rec.id,
                        "status": rec.status,
                        "title": rec.title,
                    }),
                ),
                Err(e) => RpcResponse::err(id, "enqueue_failed", e.to_string()),
            }
        }
        _ => RpcResponse::err(
            id,
            "invalid_params",
            format!("Unsupported download kind: {}", parsed.kind),
        ),
    }
}

pub(super) fn handle_download_status(
    state: &AppState,
    remote_id: EndpointId,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: DownloadStatusParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let task_filter = parsed.task_id.trim().to_owned();
    let limit = parsed.limit.unwrap_or(20).clamp(1, 100);

    let records: Vec<TransferRecord> = {
        let Ok(wb) = state.workbench.read() else {
            return RpcResponse::err(id, "internal_error", "workbench lock poisoned");
        };
        if !task_filter.is_empty() {
            wb.transfer_history
                .iter()
                .filter(|r| r.id == task_filter)
                .cloned()
                .collect()
        } else {
            wb.transfer_history.iter().take(limit).cloned().collect()
        }
    };

    let missing: std::collections::HashSet<_> = records
        .iter()
        .filter(|r| r.sync_uuid.trim().is_empty() && r.profile_id > 0)
        .map(|r| r.profile_id)
        .collect();
    let profile_uuid_map: std::collections::HashMap<u32, String> = state
        .library
        .read()
        .map(|lib| {
            lib.profiles
                .iter()
                .filter(|p| missing.contains(&p.id))
                .map(|p| (p.id, p.sync_uuid.clone()))
                .collect()
        })
        .unwrap_or_default();

    let remote_id_str = remote_id.to_string();
    let ticket_store = state.sync.blob_tickets();
    let mut tasks = Vec::with_capacity(records.len());

    for rec in records {
        if !rec.submitted_by.is_empty() && rec.submitted_by != remote_id_str {
            continue;
        }
        let file_name = if !rec.file_name.trim().is_empty() {
            rec.file_name.clone()
        } else if !rec.output_path.trim().is_empty() {
            Path::new(&rec.output_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_owned()
        } else {
            String::new()
        };

        let sync_uuid = if !rec.sync_uuid.trim().is_empty() {
            rec.sync_uuid.clone()
        } else if rec.profile_id > 0 {
            profile_uuid_map
                .get(&rec.profile_id)
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };

        let (blob_ticket_id, sha256) = if rec.status == "completed"
            && !rec.output_path.trim().is_empty()
            && Path::new(&rec.output_path).is_file()
        {
            match ticket_store.mint_ticket(&remote_id_str, Path::new(&rec.output_path)) {
                Ok(ticket) => (ticket.ticket_id, ticket.sha256),
                Err(_) => (String::new(), String::new()),
            }
        } else {
            (String::new(), String::new())
        };

        let source = if rec.source == "video" {
            "video".to_owned()
        } else {
            "cloud".to_owned()
        };

        tasks.push(DownloadStatusTask {
            task_id: rec.id,
            source,
            title: rec.title,
            status: rec.status,
            percent: rec.percent,
            downloaded_bytes: rec.downloaded_bytes,
            total_bytes: rec.total_bytes.unwrap_or(0),
            speed_text: rec.speed_text,
            eta_text: rec.eta_text,
            file_name,
            error: rec.error,
            blob_ticket_id,
            sha256,
            sync_uuid,
        });
    }

    RpcResponse::ok(id, json!({ "tasks": tasks }))
}
