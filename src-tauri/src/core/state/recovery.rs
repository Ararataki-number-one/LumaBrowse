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

    /// Explicit dismissal keeps current windows. Implicit saves never erase
    /// pending windows, including after an interrupted partial restore.
    pub(crate) fn replace_live_recovery_snapshot(&self) -> Result<()> {
        let _action = self.recovery_action.try_reserve().ok_or("正在恢复会话")?;
        self.set_pending_recovery(None)
    }

    fn set_pending_recovery(&self, remaining: Option<LiveSession>) -> Result<()> {
        let previous = std::mem::replace(&mut *self.recovery.lock().or_recover(), remaining);
        self.recovery_dirty.store(true, Ordering::Release);
        if let Err(error) = self.flush_live_recovery_snapshot() {
            *self.recovery.lock().or_recover() = previous;
            self.save_live_recovery_snapshot();
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn restore_pending(self: &Arc<Self>, app: &tauri::AppHandle) -> Result<Vec<u32>> {
        self.resume_windows(|win| {
            let urls = (!win.tabs.is_empty()).then(|| win.tabs.clone());
            self.launch_profile(Some(app), win.id, super::LaunchMode::Visible, urls, true)
                .is_ok()
        })
    }

    fn resume_windows(&self, mut open: impl FnMut(&LiveWindow) -> bool) -> Result<Vec<u32>> {
        let _action = self.recovery_action.try_reserve().ok_or("正在恢复会话")?;
        let Some(mut record) = self.recovery.lock().or_recover().clone() else {
            return Ok(vec![]);
        };
        let mut opened = Vec::new();
        record.windows.retain(|window| {
            if self.force_quit.load(Ordering::Acquire)
                || !window.tabs.iter().all(|url| {
                    crate::network::address::valid(url) && !dashboard::is_dashboard_url(url)
                })
                || !open(window)
            {
                return true;
            }
            opened.push(window.id);
            false
        });
        self.set_pending_recovery((!record.windows.is_empty()).then_some(record))?;
        Ok(opened)
    }

    pub fn flush_live_recovery_snapshot(&self) -> Result<()> {
        // Serialize capture as well as commit, so an older snapshot cannot win a shutdown race.
        let _writer = self.recovery_writer.reserve();
        if !self.recovery_dirty.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let snapshot = self.live_recovery_snapshot();
        let result = self.storage.with(|db| db.save_live_session(&snapshot));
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
        let sessions = self.session_snapshot();
        let lib = self.library.read().or_recover();
        let mut windows: Vec<LiveWindow> = sessions
            .iter()
            .filter_map(|s| {
                let name = lib.get(s.profile_id).ok()?.config.name.clone();
                let tabs: Vec<String> = s
                    .tabs
                    .lock()
                    .or_recover()
                    .iter()
                    .map(|t| &t.url)
                    .filter(|u| {
                        crate::network::address::valid(u) && !dashboard::is_dashboard_url(u)
                    })
                    .cloned()
                    .collect();
                Some(LiveWindow {
                    id: s.profile_id,
                    name,
                    tabs,
                    active: 0,
                })
            })
            .collect();
        drop(lib);
        if let Some(pending) = self.recovery.lock().or_recover().as_ref() {
            let ids: std::collections::HashSet<_> = pending.windows.iter().map(|w| w.id).collect();
            windows.retain(|w| !ids.contains(&w.id));
            windows.extend(pending.windows.iter().cloned());
        }
        LiveSession { at: now(), windows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_restore_keeps_failed_windows_and_survives_another_save() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let windows: Vec<_> = (1..=2)
            .map(|id| LiveWindow {
                id,
                name: format!("case{id}"),
                active: 0,
                tabs: vec![format!("https://fixture.invalid/{id}")],
            })
            .collect();
        state.set_pending_recovery(Some(LiveSession {
            at: now(),
            windows: windows.clone(),
        }))?;
        let opened = state.resume_windows(|win| {
            assert!(state.replace_live_recovery_snapshot().is_err());
            win.id == 1
        })?;
        assert_eq!(opened, vec![1]);
        assert_eq!(state.live_recovery_snapshot().windows, windows[1..]);
        state.save_live_recovery_snapshot();
        state.flush_live_recovery_snapshot()?;
        assert_eq!(
            state
                .storage
                .with(|db| db.load_live_session())
                .unwrap()
                .windows,
            windows[1..]
        );
        state.replace_live_recovery_snapshot()?;
        assert!(state.storage.with(|db| db.load_live_session()).is_none());
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}
