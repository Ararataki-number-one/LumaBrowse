//! Queue media tasks and relay progress from the external tool.

use super::queue::{
    finish_download, next_transfer_id, resolve_save_dir, spawn_transfer_task,
    update_transfer_in_place, upsert_and_emit,
};
use crate::core::{RecoverLock, context::AppState, model::now, vault::Result};
use crate::network::address::valid;
use crate::plugins::{
    media_engine::{self, MediaDownloadInput},
    registry::TransferRecord,
};
use crate::sync::emitter::SyncEventEmitter;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

pub fn enqueue_media_download(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: MediaDownloadInput,
) -> Result<TransferRecord> {
    enqueue_media_for_peer(emitter, state, input, None)
}
pub(crate) fn enqueue_media_for_peer(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: MediaDownloadInput,
    peer: Option<(iroh::EndpointId, bool)>,
) -> Result<TransferRecord> {
    let url = input.url.trim().to_owned();
    if !valid(&url) {
        return Err("无效的媒体下载链接（仅支持 http:// 或 https://）".into());
    }
    if media_engine::locate_yt_dlp(&state.data_dir).is_none() {
        return Err("尚未安装 yt-dlp 解析引擎，请先点击上方「一键安装 yt-dlp」".into());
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

    let format_id = if input.format_id.trim().is_empty() {
        "best".to_owned()
    } else {
        input.format_id.trim().to_owned()
    };
    let subtitles = input.subtitles.unwrap_or(format_id == "best_sub");
    let quality = input
        .quality_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match format_id.as_str() {
            "1080p" => "1080P MP4".into(),
            "720p" => "720P MP4".into(),
            "audio_mp3" => "仅音频 MP3".into(),
            "best_sub" => "最佳画质 + 字幕".into(),
            _ => "最佳画质".into(),
        });
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| url.clone());

    let id = next_transfer_id("tr-video");
    let rec = TransferRecord {
        submitted_by: peer.map(|(id, _)| id.to_string()).unwrap_or_default(),
        auto_pull_back: peer.is_some_and(|(_, auto)| auto),
        id: id.clone(),
        source: "video".into(),
        title,
        url: url.clone(),
        profile_id: input.profile_id,
        profile_name,
        sync_uuid: resolved_sync_uuid,
        quality,
        format_id: format_id.clone(),
        subtitles,
        file_name: String::new(),
        referer: String::new(),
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
    spawn_media_download_task(
        lease,
        emitter,
        state,
        id,
        url,
        input.profile_id,
        format_id,
        subtitles,
        save_dir,
    );
    Ok(saved)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_media_download_task(
    lease: crate::plugins::transfer_control::TransferLease,
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    id: String,
    url: String,
    profile_id: u32,
    format_id: String,
    subtitles: bool,
    save_dir: PathBuf,
) {
    spawn_transfer_task(async move {
        let cancel = lease.cancel.clone();
        let _lease = lease;
        let child_pid = Arc::new(std::sync::atomic::AtomicU32::new(0));
        update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
            r.status = "running".into();
            r.error.clear();
        });

        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let state_ref = state.clone();
        let emitter_ref = emitter.clone();
        let id_ref = id.clone();

        let res = media_engine::run_yt_dlp_download(
            &state,
            &url,
            profile_id,
            &format_id,
            subtitles,
            &save_dir,
            cancel.clone(),
            child_pid,
            |sample| {
                if last_emit.elapsed() < Duration::from_millis(160) {
                    return;
                }
                last_emit = Instant::now();
                update_transfer_in_place(&state_ref, emitter_ref.as_ref(), &id_ref, false, |r| {
                    if let Some(p) = sample.percent {
                        r.percent = p;
                    }
                    if let Some(dl) = sample.downloaded_bytes {
                        r.downloaded_bytes = dl;
                    }
                    if let Some(tot) = sample.total_bytes {
                        r.total_bytes = Some(tot);
                    }
                    if !sample.speed_text.is_empty() {
                        r.speed_text = sample.speed_text;
                    }
                    if !sample.eta_text.is_empty() {
                        r.eta_text = sample.eta_text;
                    }
                });
            },
        )
        .await;

        match res {
            Ok(out_path) => {
                let final_size = (!out_path.is_empty())
                    .then(|| fs::metadata(&out_path).ok().map(|m| m.len()))
                    .flatten();
                finish_download(&state, emitter.as_ref(), &id, |r| {
                    r.status = "completed".into();
                    r.percent = 100.0;
                    if let Some(sz) = final_size {
                        r.downloaded_bytes = sz;
                        r.total_bytes = Some(sz);
                    }
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    if !out_path.is_empty() {
                        r.output_path = out_path.clone();
                        if r.file_name.is_empty()
                            && let Some(name) =
                                Path::new(&out_path).file_name().and_then(|n| n.to_str())
                        {
                            r.file_name = name.to_owned();
                        }
                    }
                    r.error.clear();
                })
                .await;
                state.log_activity_with_emitter(
                    emitter.as_ref(),
                    "success",
                    "视频下载任务已完成",
                    out_path,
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
                state.log_activity_with_emitter(emitter.as_ref(), "warn", "视频下载任务失败", msg);
            }
        }
    });
}
