//! Debounce automatic uploads and perform a bounded final upload on exit.

use super::{
    config::{endpoint, read},
    contract::Action,
    operations::execute,
    progress::AutoCloud,
};
use crate::core::{RecoverLock, context::AppState, model::now_ms};
use std::sync::{Arc, Weak, atomic::Ordering::SeqCst};

impl AutoCloud {
    pub fn on_exit(&self) {
        if self.exiting.swap(true, SeqCst) || self.pending() == 0 {
            return;
        }
        if let Some(state) = self.owner.get().and_then(Weak::upgrade) {
            let _ = std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(async {
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_secs(15),
                            auto_upload(state, true),
                        )
                        .await;
                    });
                }
            })
            .join();
        }
    }
}
pub async fn watch_changes(owner: Weak<AppState>) {
    while let Some(state) = owner.upgrade() {
        if state.sync.auto_cloud.exiting.load(SeqCst) {
            break;
        }
        let auto = &state.sync.auto_cloud;
        let wake = auto.wake.clone();
        let at = auto.pending();
        if !auto.enabled.load(SeqCst) || at == 0 {
            drop(state);
            wake.notified().await;
            continue;
        }
        let wait = if now_ms().saturating_sub(at) < 15000 {
            at.saturating_add(15000)
                .saturating_sub(now_ms())
                .clamp(1, 15000) as u64
        } else if auto_upload(state.clone(), false).await {
            60000
        } else {
            1000
        };
        drop(state);
        let _ = tokio::time::timeout(std::time::Duration::from_millis(wait), wake.notified()).await;
    }
}
pub(super) async fn auto_upload(state: Arc<AppState>, exit: bool) -> bool {
    let auto = &state.sync.auto_cloud;
    let start = auto.progress.lock().or_recover().clone();
    if !start.due(now_ms(), exit) {
        return false;
    }
    let Ok(_operation) = state.sync.cloud_operations.acquire().await else {
        return true;
    };
    let mut preview = state.sync.cloud.lock().await.clone();
    let Ok(mut c) = read(&state.data_dir) else {
        return true;
    };
    if auto.progress.lock().or_recover().local_generation != start.local_generation
        || auto.pending() == 0
        || !c.settings.enabled
        || !c.settings.auto_sync_enabled
        || c.pass.is_empty()
        || !endpoint(&c.settings).is_ok_and(|u| u.scheme() == "https")
    {
        return false;
    }
    let result = execute(state.clone(), &c, Action::Push, &mut preview).await;
    *state.sync.cloud.lock().await = preview;
    c.last_error = result.as_ref().err().copied().unwrap_or_default().into();
    if let Ok(v) = &result {
        c.last_sync_at_ms = now_ms();
        c.last_direction = "push".into();
        c.last_snapshot_sha256 = v["manifest"]["snapshotSha256"]
            .as_str()
            .unwrap_or_default()
            .into();
        auto.update(|p| p.confirmed(Some(start.local_generation), c.last_snapshot_sha256.clone()));
    }
    let _ = c.persist(&state.data_dir);
    result.is_err()
}
