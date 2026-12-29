use super::AppState;
use crate::browser::dashboard;
use crate::core::RecoverLock;
use crate::core::model::{LiveSession, LiveWindow, now};
use crate::core::vault::Result;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

impl AppState {
    pub(super) fn start_recovery_writer(
        self: &Arc<Self>,
        mut events: tokio::sync::mpsc::Receiver<()>,
    ) {
        let owner = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            while events.recv().await.is_some() {
                // Bound the loss window even when tabs keep changing continuously.
                tokio::time::sleep(Duration::from_millis(400)).await;
                let Some(state) = owner.upgrade() else { break };
                let saved =
                    tokio::task::spawn_blocking(move || state.flush_live_recovery_snapshot()).await;
                if !matches!(saved, Ok(Ok(()))) {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        });
    }

    pub(super) fn save_live_recovery_snapshot(&self) {
        if !self.recovery_dirty.swap(true, Ordering::AcqRel) {
            // A full channel already has a wakeup pending. Never block the CDP reader.
            let _ = self.recovery_wake.try_send(());
        }
    }

    /// Replace the previous run's recovery record without losing any new live windows.
    pub(crate) fn replace_live_recovery_snapshot(&self) -> Result<()> {
        self.recovery_dirty.store(true, Ordering::Release);
        self.flush_live_recovery_snapshot()
    }

    pub fn flush_live_recovery_snapshot(&self) -> Result<()> {
        // Serialize capture as well as commit, so an older snapshot cannot win a shutdown race.
        let _writer = self.recovery_writer.lock().or_recover();
        if !self.recovery_dirty.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let snapshot = self.live_recovery_snapshot();
        let result = self
            .storage
            .lock()
            .or_recover()
            .save_live_session(&snapshot);
        if result.is_err() {
            self.save_live_recovery_snapshot();
        }
        #[cfg(test)]
        if result.is_ok() {
            self.recovery_commits.fetch_add(1, Ordering::Relaxed);
        }
        result
    }

    fn live_recovery_snapshot(&self) -> LiveSession {
        let lib = self.library.read().or_recover();
        let sessions = self.sessions.lock().or_recover();
        let windows: Vec<LiveWindow> = sessions
            .values()
            .filter_map(|s| {
                let name = lib.get(s.profile_id).ok()?.config.name.clone();
                let tabs: Vec<String> = s
                    .tabs
                    .lock()
                    .or_recover()
                    .iter()
                    .map(|t| t.url.clone())
                    .filter(|u| {
                        !u.is_empty() && u != "about:blank" && !dashboard::is_dashboard_url(u)
                    })
                    .collect();
                Some(LiveWindow {
                    id: s.profile_id,
                    name,
                    tabs,
                    active: 0,
                })
            })
            .collect();
        LiveSession { at: now(), windows }
    }
}
