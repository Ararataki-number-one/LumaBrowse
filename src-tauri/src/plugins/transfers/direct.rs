//! Validate and enqueue direct downloads and finalize their queue entries.

use super::http::execute_direct_download;
use super::queue::{
    emit_transfer, finish_download, next_transfer_id, resolve_save_dir, spawn_transfer_task,
    update_transfer_in_place, upsert_and_emit,
};
use crate::core::{RecoverLock, context::AppState, model::now, vault::Result};
use crate::network::address::valid;
use crate::plugins::{
    cloud_drive::{filename_from_url, sanitize_filename},
    registry::TransferRecord,
};
use crate::sync::emitter::SyncEventEmitter;
use serde::Deserialize;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectDownloadInput {
    pub url: String,
    pub title: Option<String>,
    pub file_name: Option<String>,
    pub profile_id: u32,
    #[serde(default)]
    pub sync_uuid: Option<String>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub save_dir: Option<String>,
}

pub fn enqueue_direct_download(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: DirectDownloadInput,
) -> Result<TransferRecord> {
    enqueue_direct_for_peer(emitter, state, input, None)
}
pub(crate) fn enqueue_direct_for_peer(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: DirectDownloadInput,
    peer: Option<(iroh::EndpointId, bool)>,
) -> Result<TransferRecord> {
    let url = input.url.trim().to_owned();
    if !valid(&url) {
        return Err("无效的直链下载地址（仅支持 http:// 或 https://）".into());
    }
    let referer = input.referer.unwrap_or_default().trim().to_owned();
    if !referer.is_empty() && !valid(&referer) {
        return Err("Referer 必须为合法的 http:// 或 https:// 地址".into());
    }
    let save_dir = resolve_save_dir(&state, input.save_dir.as_deref())?;
    let (profile_name, resolved_sync_uuid) = if input.profile_id == 0 {
        (
            "本机网络（系统代理）".to_owned(),
            input.sync_uuid.unwrap_or_default(),
        )
    } else {
        state
            .library
            .read()
            .or_recover()
            .get(input.profile_id)
            .map(|p| {
                let uuid = input
                    .sync_uuid
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| p.sync_uuid.clone());
                (p.config.name.clone(), uuid)
            })
            .map_err(|_| "所选隔离环境不存在")?
    };

    let custom_name = input
        .file_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sanitize_filename)
        .unwrap_or_default();
    let display_title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| (!custom_name.is_empty()).then(|| custom_name.clone()))
        .unwrap_or_else(|| filename_from_url(&url));

    let id = next_transfer_id("tr-cloud");
    let rec = TransferRecord {
        submitted_by: peer.map(|(id, _)| id.to_string()).unwrap_or_default(),
        auto_pull_back: peer.is_some_and(|(_, auto)| auto),
        id: id.clone(),
        source: "cloud".into(),
        title: display_title,
        url: url.clone(),
        profile_id: input.profile_id,
        profile_name,
        sync_uuid: resolved_sync_uuid,
        quality: "原生直链".into(),
        format_id: String::new(),
        subtitles: false,
        file_name: custom_name.clone(),
        referer: referer.clone(),
        save_dir: save_dir.display().to_string(),
        output_path: String::new(),
        status: "queued".into(),
        percent: 0.0,
        downloaded_bytes: 0,
        total_bytes: None,
        speed_bytes_per_sec: 0,
        speed_text: String::new(),
        eta_text: String::new(),
        error: String::new(),
        created_at: now(),
        updated_at: now(),
    };

    let lease = state.transfers.acquire(&id)?;
    let saved = upsert_and_emit(&state, emitter.as_ref(), rec, true);
    spawn_direct_download_task(
        lease,
        emitter,
        state,
        id,
        url,
        input.profile_id,
        save_dir,
        custom_name,
        referer,
        input.user_agent.unwrap_or_default(),
    );
    Ok(saved)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_direct_download_task(
    lease: crate::plugins::transfer_control::TransferLease,
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    id: String,
    url: String,
    profile_id: u32,
    save_dir: PathBuf,
    custom_name: String,
    referer: String,
    user_agent: String,
) {
    spawn_transfer_task(async move {
        let cancel = lease.cancel.clone();
        let _lease = lease;
        let emitter_for_emit = emitter.clone();
        let res = execute_direct_download(
            &state,
            &id,
            &url,
            profile_id,
            &save_dir,
            &custom_name,
            &referer,
            &user_agent,
            cancel.clone(),
            |rec| emit_transfer(emitter_for_emit.as_ref(), rec),
        )
        .await;

        match res {
            Ok((output_path, final_bytes)) => {
                finish_download(&state, emitter.as_ref(), &id, |r| {
                    r.status = "completed".into();
                    r.percent = 100.0;
                    r.downloaded_bytes = final_bytes;
                    r.total_bytes = Some(final_bytes);
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.output_path = output_path.display().to_string();
                    if r.file_name.is_empty()
                        && let Some(name) = output_path.file_name().and_then(|n| n.to_str())
                    {
                        r.file_name = name.to_owned();
                    }
                    r.error.clear();
                })
                .await;
                state.log_activity_with_emitter(
                    emitter.as_ref(),
                    "success",
                    format!(
                        "网盘直链下载完成：{}",
                        output_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("文件")
                    ),
                    output_path.display().to_string(),
                );
            }
            Err(e) if e.to_string() == "CANCELLED" || cancel.load(Ordering::Acquire) => {
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "cancelled".into();
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.error = "已取消下载".into();
                });
            }
            Err(e) => {
                let msg = e.to_string();
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "failed".into();
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.error = msg.clone();
                });
                state.log_activity_with_emitter(emitter.as_ref(), "warn", "网盘直链下载失败", msg);
            }
        }
    });
}
