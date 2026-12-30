//! Shared queue state, progress formatting, persistence and peer notifications.

use crate::core::{RecoverLock, context::AppState, model::now, vault::Result};
use crate::plugins::registry::TransferRecord;
use crate::sync::emitter::SyncEventEmitter;
use std::{
    fs,
    future::Future,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

static TRANSFER_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn format_speed(bps: u64) -> String {
    if bps == 0 {
        return String::new();
    }
    if bps >= 1024 * 1024 {
        format!("{:.2} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{:.1} KB/s", bps as f64 / 1024.0)
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_eta(secs: u64) -> String {
    if secs >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            secs / 3600,
            (secs % 3600) / 60,
            secs % 60
        )
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

pub fn next_transfer_id(prefix: &str) -> String {
    let seq = TRANSFER_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now())
}

pub(super) fn spawn_transfer_task<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(fut);
    } else {
        tauri::async_runtime::spawn(fut);
    }
}

pub(super) fn resolve_save_dir(state: &AppState, override_dir: Option<&str>) -> Result<PathBuf> {
    let raw = override_dir.map(str::trim).filter(|s| !s.is_empty());
    let dir = match raw {
        Some(p) => {
            if p.chars().any(char::is_control) {
                return Err("保存目录路径包含非法控制字符".into());
            }
            PathBuf::from(p)
        }
        None => state
            .workbench
            .read()
            .or_recover()
            .effective_download_dir(&state.data_dir),
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub(super) fn emit_transfer(emitter: Option<&SyncEventEmitter>, rec: &TransferRecord) {
    if let Some(emit) = emitter
        && let Ok(val) = serde_json::to_value(rec)
    {
        emit("workbench-transfer-updated", val);
    }
}

pub(super) fn upsert_and_emit(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    rec: TransferRecord,
    persist: bool,
) -> TransferRecord {
    {
        let mut wb = state.workbench.write().or_recover();
        wb.push_transfer_history(rec.clone());
    }
    if persist {
        let _ = state.persist_workbench();
    }
    emit_transfer(emitter, &rec);
    rec
}

pub(super) fn update_transfer_state<F>(
    state: &AppState,
    id: &str,
    persist: bool,
    f: F,
) -> Option<TransferRecord>
where
    F: FnOnce(&mut TransferRecord),
{
    let updated = {
        let mut wb = state.workbench.write().or_recover();
        let rec = wb.transfer_history.iter_mut().find(|t| t.id == id)?;
        f(rec);
        rec.updated_at = now();
        rec.clone()
    };
    if persist {
        let _ = state.persist_workbench();
    }
    Some(updated)
}

pub(crate) fn scope_enabled(state: &AppState, record: &TransferRecord) -> bool {
    if record.profile_id == 0 {
        return record.sync_uuid.is_empty();
    }
    let Ok(lib) = state.library.read() else {
        return false;
    };
    lib.get(record.profile_id).is_ok_and(|p| {
        p.sync_to_phone
            && !p.archived
            && p.trashed == 0
            && p.sync_uuid.eq_ignore_ascii_case(&record.sync_uuid)
    })
}

pub(super) fn update_transfer_in_place<F>(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: &str,
    persist: bool,
    f: F,
) -> Option<TransferRecord>
where
    F: FnOnce(&mut TransferRecord),
{
    let updated = update_transfer_state(state, id, persist, f)?;
    emit_transfer(emitter, &updated);
    if updated.status != "completed"
        && let Ok(peer) = updated.submitted_by.parse::<iroh::EndpointId>()
        && updated.owned_download(&updated.submitted_by)
        && scope_enabled(state, &updated)
        && state
            .sync
            .current_node()
            .is_some_and(|n| n.is_trusted(&peer))
    {
        state.sync.events.publish(Some(peer),"transfer","transfer_progress",serde_json::json!({"taskId":updated.id,"status":updated.status,"percent":updated.percent}));
    }
    Some(updated)
}

pub(super) async fn finish_download<F>(
    state: &Arc<AppState>,
    emitter: Option<&SyncEventEmitter>,
    id: &str,
    f: F,
) where
    F: FnOnce(&mut TransferRecord),
{
    let Some(rec) = update_transfer_in_place(state, emitter, id, true, f) else {
        return;
    };
    let Ok(peer) = rec.submitted_by.parse::<iroh::EndpointId>() else {
        return;
    };
    if !rec.owned_download(&rec.submitted_by) || !rec.has_scoped_output() {
        return;
    }
    let app = Arc::downgrade(state);
    let task = rec.id.clone();
    let output = rec.output_path.clone();
    let finished = rec.updated_at;
    let allowed = Arc::new(move || {
        let Some(state) = app.upgrade() else {
            return false;
        };
        if !state
            .sync
            .current_node()
            .is_some_and(|node| node.is_trusted(&peer))
        {
            return false;
        }
        let row = state.workbench.read().ok().and_then(|wb| {
            wb.transfer_history
                .iter()
                .find(|row| row.id == task)
                .cloned()
        });
        row.is_some_and(|row| {
            row.status == "completed"
                && row.output_path == output
                && row.updated_at == finished
                && row.owned_download(&peer.to_string())
                && scope_enabled(&state, &row)
                && row.has_scoped_output()
        })
    });
    let store = state.sync.blob_tickets();
    let path = std::path::Path::new(&rec.output_path);
    if store
        .bind_download(
            &rec.id,
            &rec.submitted_by,
            path,
            rec.downloaded_bytes,
            allowed,
        )
        .await
        .is_err()
    {
        return;
    }
    if let Ok(t) = store.download_ticket(&rec.id, &rec.submitted_by, path) {
        state.sync.events.publish(
            Some(peer),
            "transfer",
            "download_completed",
            serde_json::json!({
                "taskId":rec.id,"title":crate::core::validation::public_label(&rec.title),
                "fileName":t.file_name,"sizeBytes":t.size_bytes,"blobTicketId":t.ticket_id,
                "sha256":t.sha256,"syncUuid":rec.sync_uuid,"autoPullBack":rec.auto_pull_back
            }),
        );
    }
}

/// Registers an externally-driven transfer (e.g. Iroh `/lumapocket/blob/1` AirDrop pull)
/// inside the unified Transfer Queue with cancellation control and live UI events.
pub fn register_external_transfer(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    rec: TransferRecord,
) -> (TransferRecord, Arc<AtomicBool>) {
    let cancel = match state.transfers.register_control(&rec.id) {
        Ok(flag) => flag,
        Err(error) => {
            let mut failed = rec;
            failed.status = "failed".into();
            failed.error = error.to_string();
            return (failed, Arc::new(AtomicBool::new(true)));
        }
    };
    let saved = upsert_and_emit(state, emitter, rec, true);
    (saved, cancel)
}

/// Updates an externally-driven transfer record and emits `workbench-transfer-updated`.
pub fn update_external_transfer<F>(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: &str,
    persist: bool,
    f: F,
) -> Option<TransferRecord>
where
    F: FnOnce(&mut TransferRecord),
{
    update_transfer_in_place(state, emitter, id, persist, f)
}

/// Releases cancellation tracking for a completed/failed/cancelled external transfer.
pub fn finish_external_transfer(state: &AppState, id: &str) {
    state.transfers.unregister_control(id);
}

pub fn list_transfers(state: &AppState) -> Vec<TransferRecord> {
    state.workbench.read().or_recover().transfer_history.clone()
}

pub(crate) fn acquire_external_transfer(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    rec: TransferRecord,
) -> Result<crate::plugins::transfer_control::TransferLease> {
    let guard = state.transfers.acquire(&rec.id)?;
    upsert_and_emit(state, emitter, rec, true);
    Ok(guard)
}
