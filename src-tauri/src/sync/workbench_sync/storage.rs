use super::types::{WORKBENCH_SYNC_STATE_FILE, WorkbenchSyncState};
use crate::core::storage::atomic_write;
use crate::sync::node::SyncResult;
use std::fs;
use std::path::Path;

pub(super) fn load_sync_state(data_dir: &Path) -> SyncResult<WorkbenchSyncState> {
    let path = data_dir.join(WORKBENCH_SYNC_STATE_FILE);
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(WorkbenchSyncState {
                version: 1,
                ..Default::default()
            });
        }
        Err(e) => return Err(e.into()),
    };
    let mut state: WorkbenchSyncState = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    if state.version == 0 {
        state.version = 1;
    }
    Ok(state)
}

pub(super) fn save_sync_state(data_dir: &Path, sync_state: &WorkbenchSyncState) -> SyncResult<()> {
    let path = data_dir.join(WORKBENCH_SYNC_STATE_FILE);
    let bytes = serde_json::to_vec_pretty(sync_state)?;
    atomic_write(&path, &bytes)?;
    Ok(())
}
