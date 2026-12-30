use super::types::{WORKBENCH_SYNC_STATE_FILE, WorkbenchSyncState};
use crate::core::storage::atomic_write;
use crate::sync::node::SyncResult;
use std::path::Path;

const LIMIT: usize = 32 * 1024 * 1024;
pub(super) fn load_sync_state(data_dir: &Path) -> SyncResult<WorkbenchSyncState> {
    let path = crate::core::paths::managed(data_dir, Path::new(WORKBENCH_SYNC_STATE_FILE))?;
    let Some(bytes) = crate::core::paths::read_optional(&path, LIMIT)? else {
        return Ok(WorkbenchSyncState {
            version: 1,
            ..Default::default()
        });
    };
    let raw = std::str::from_utf8(&bytes)?;
    let mut state: WorkbenchSyncState = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    if state.version == 0 {
        state.version = 1;
    }
    Ok(state)
}

pub(super) fn save_sync_state(data_dir: &Path, sync_state: &WorkbenchSyncState) -> SyncResult<()> {
    let path = crate::core::paths::managed(data_dir, Path::new(WORKBENCH_SYNC_STATE_FILE))?;
    let bytes = serde_json::to_vec_pretty(sync_state)?;
    if bytes.len() > LIMIT {
        return Err("工作台同步元数据过大".into());
    }
    atomic_write(&path, &bytes)?;
    Ok(())
}
