//! Cancel, retry, remove or reveal an existing transfer.

use super::{
    direct::spawn_direct_download_task,
    media::spawn_media_download_task,
    queue::{resolve_save_dir, update_transfer_in_place},
};
use crate::browser::win32_layout;
use crate::core::{RecoverLock, context::AppState, vault::Result};
use crate::plugins::registry::TransferRecord;
use crate::sync::emitter::SyncEventEmitter;
use std::{path::Path, sync::Arc};

pub fn cancel_transfer(emitter: Option<&SyncEventEmitter>, state: &AppState, id: &str) -> bool {
    let cancelled = state.transfers.cancel_control(id);
    if cancelled {
        let _ = update_transfer_in_place(state, emitter, id, true, |r| {
            r.status = "cancelled".into();
            r.speed_bytes_per_sec = 0;
            r.speed_text.clear();
            r.eta_text.clear();
            r.error = "已取消下载".into();
        });
    }
    cancelled
}

pub fn retry_transfer(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    id: &str,
) -> Result<TransferRecord> {
    let existing = state
        .workbench
        .read()
        .or_recover()
        .transfer_history
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .ok_or("找不到指定的传输任务")?;
    if matches!(existing.status.as_str(), "running" | "queued") {
        return Ok(existing);
    }

    if existing.url.starts_with("iroh-blob://") {
        return Err("该任务需要来源设备重新发送文件".into());
    }
    let lease = state.transfers.acquire(id)?;
    let save_dir = resolve_save_dir(&state, Some(&existing.save_dir))?;
    let reset = update_transfer_in_place(&state, emitter.as_ref(), id, true, |r| {
        r.status = "queued".into();
        r.percent = 0.0;
        r.speed_bytes_per_sec = 0;
        r.speed_text.clear();
        r.eta_text.clear();
        r.error.clear();
    })
    .ok_or("找不到指定的传输任务")?;

    if existing.source == "cloud" {
        spawn_direct_download_task(
            lease,
            emitter,
            state,
            existing.id,
            existing.url,
            existing.profile_id,
            save_dir,
            existing.file_name,
            existing.referer,
            String::new(),
        );
    } else {
        spawn_media_download_task(
            lease,
            emitter,
            state,
            existing.id,
            existing.url,
            existing.profile_id,
            if existing.format_id.is_empty() {
                "best".into()
            } else {
                existing.format_id
            },
            existing.subtitles,
            save_dir,
        );
    }
    Ok(reset)
}

pub fn remove_transfer(state: &AppState, id: &str) -> bool {
    state.transfers.cancel_control(id);
    let removed = {
        let mut wb = state.workbench.write().or_recover();
        let before = wb.transfer_history.len();
        wb.transfer_history.retain(|t| t.id != id);
        wb.transfer_history.len() != before
    };
    if removed {
        let _ = state.persist_workbench();
    }
    removed
}

pub fn clear_finished_transfers(state: &AppState) -> usize {
    let removed = {
        let mut wb = state.workbench.write().or_recover();
        let before = wb.transfer_history.len();
        wb.transfer_history
            .retain(|t| matches!(t.status.as_str(), "running" | "queued"));
        before - wb.transfer_history.len()
    };
    if removed > 0 {
        let _ = state.persist_workbench();
    }
    removed
}

pub fn open_transfer_location(state: &AppState, id: &str) -> Result<()> {
    if win32_layout::background_test_mode() {
        return Ok(());
    }
    let rec = state
        .workbench
        .read()
        .or_recover()
        .transfer_history
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .ok_or("找不到指定的传输任务")?;
    let out = Path::new(&rec.output_path);
    if !rec.output_path.is_empty() && out.is_file() {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", out.display()))
            .spawn()?;
        return Ok(());
    }
    let dir = Path::new(&rec.save_dir);
    if !rec.save_dir.is_empty() && dir.is_dir() {
        std::process::Command::new("explorer.exe")
            .arg(dir)
            .spawn()?;
        return Ok(());
    }
    Err("下载目录或目标文件不存在".into())
}
