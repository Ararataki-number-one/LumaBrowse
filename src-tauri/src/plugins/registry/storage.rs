use super::model::{MAX_TRANSFER_HISTORY, WorkbenchState};
use crate::core::storage::atomic_write;
use crate::core::vault::Result;
use std::path::{Path, PathBuf};

const WORKBENCH_STATE_FILE: &str = "workbench_state.json";
const WORKBENCH_LIMIT: usize = 32 * 1024 * 1024;

pub fn load_workbench_state(data_dir: &Path) -> WorkbenchState {
    load_checked(data_dir).unwrap_or_else(|_| WorkbenchState {
        storage_unavailable: true,
        ..Default::default()
    })
}
fn load_checked(data_dir: &Path) -> Result<WorkbenchState> {
    let path = crate::core::paths::managed(data_dir, Path::new(WORKBENCH_STATE_FILE))?;
    let Some(bytes) = crate::core::paths::read_optional(&path, WORKBENCH_LIMIT)? else {
        return Ok(WorkbenchState::default());
    };
    let raw = std::str::from_utf8(&bytes)?;
    let mut wb: WorkbenchState = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    // Normalize any legacy "media" source label and clear stale "running"/"queued" from previous process exit
    for rec in &mut wb.transfer_history {
        if rec.source == "media" {
            rec.source = "video".into();
        }
        if matches!(rec.status.as_str(), "running" | "queued") {
            rec.status = "cancelled".into();
            if rec.error.is_empty() {
                rec.error = "上次进程退出时已中止，可点击重试继续下载".into();
            }
            rec.speed_bytes_per_sec = 0;
            rec.speed_text.clear();
            rec.eta_text.clear();
        }
    }
    if wb.transfer_history.len() > MAX_TRANSFER_HISTORY {
        wb.transfer_history.truncate(MAX_TRANSFER_HISTORY);
    }
    Ok(wb)
}

pub fn save_workbench_state(data_dir: &Path, wb: &WorkbenchState) -> Result<()> {
    let path = crate::core::paths::managed(data_dir, Path::new(WORKBENCH_STATE_FILE))?;
    atomic_write(&path, &wb.storage_bytes()?)
}

pub fn default_download_dir(data_dir: &Path) -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        let dl = PathBuf::from(profile).join("Downloads").join("LumaBrowse");
        return dl;
    }
    data_dir.join("downloads")
}

impl WorkbenchState {
    pub(crate) fn storage_bytes(&self) -> Result<Vec<u8>> {
        if self.storage_unavailable {
            return Err("工作台原始数据读取失败，为防止覆盖请先修复文件并重启".into());
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() > WORKBENCH_LIMIT {
            return Err("工作台数据超过 32 MiB".into());
        }
        Ok(bytes)
    }

    pub fn effective_download_dir(&self, data_dir: &Path) -> PathBuf {
        let trimmed = self.download_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
        default_download_dir(data_dir)
    }
}
