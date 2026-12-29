use super::{AppState, DpapiStatus};
use crate::core::RecoverLock;
use crate::core::model::{ActivityEntry, now};
use crate::core::storage::Storage;
use crate::core::vault::Result;
use crate::plugins::registry;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

impl AppState {
    pub fn persist_workbench(&self) -> Result<()> {
        let _writer = self.board_writer.reserve();
        let wb = self.workbench.read().or_recover().clone();
        registry::save_workbench_state(&self.data_dir, &wb)?;
        self.sync.auto_cloud.board_changed(&wb);
        Ok(())
    }

    pub fn persist(&self) -> Result<()> {
        self.persist_revision(None)
    }

    fn persist_revision(&self, ticket: Option<u64>) -> Result<()> {
        let _writer = self.writer.reserve();
        if ticket.is_some_and(|t| self.saved_preferences.load(Ordering::Acquire) >= t) {
            return Ok(());
        }
        let generation = self.preference_revision.load(Ordering::Acquire);
        let snapshot = self
            .library
            .read()
            .map_err(|_| "library unavailable")?
            .clone();
        let prepared = Storage::prepare(&snapshot)?;
        self.storage.with(|db| db.commit(prepared))?;
        #[cfg(test)]
        self.commits.fetch_add(1, Ordering::Relaxed);
        self.saved_preferences.store(generation, Ordering::Release);
        self.sync.auto_cloud.library_changed(&snapshot);
        Ok(())
    }

    // Each waiter acknowledges only after a snapshot covering its revision.
    pub async fn persist_preferences(self: &Arc<Self>) -> Result<()> {
        let ticket = self.preference_revision.fetch_add(1, Ordering::AcqRel) + 1;
        tokio::time::sleep(Duration::from_millis(120)).await;
        if self.saved_preferences.load(Ordering::Acquire) < ticket {
            let state = self.clone();
            tokio::task::spawn_blocking(move || state.persist_revision(Some(ticket))).await??;
        }
        Ok(())
    }

    pub fn log_activity(
        &self,
        app: Option<&AppHandle>,
        level: &str,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) {
        let entry = self.record_activity(level, message, detail);
        if let Some(handle) = app {
            let _ = handle.emit("activity-logged", &entry);
        }
    }

    pub fn log_activity_with_emitter(
        &self,
        emitter: Option<&crate::sync::emitter::SyncEventEmitter>,
        level: &str,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) {
        let entry = self.record_activity(level, message, detail);
        if let Some(emit) = emitter
            && let Ok(val) = serde_json::to_value(&entry)
        {
            emit("activity-logged", val);
        }
    }

    fn record_activity(
        &self,
        level: &str,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) -> ActivityEntry {
        let message = zeroize::Zeroizing::new(message.into());
        let detail = zeroize::Zeroizing::new(detail.into());
        let entry = ActivityEntry {
            id: self.next_activity_id.fetch_add(1, Ordering::Relaxed),
            at: now(),
            level: level.into(),
            message: crate::core::validation::activity_text(&message).into(),
            detail: crate::core::validation::activity_text(&detail).into(),
        };
        {
            let mut list = self.activities.lock().or_recover();
            list.insert(0, entry.clone());
            if list.len() > 200 {
                list.truncate(200);
            }
        }
        self.unread_activities.fetch_add(1, Ordering::Relaxed);
        entry
    }

    pub fn emit_state_changed(&self, app: Option<&AppHandle>, reason: &str) {
        if let Some(handle) = app {
            let _ = handle.emit("state-changed", json!({ "reason": reason }));
        }
    }

    pub fn dpapi_status(&self) -> DpapiStatus {
        let lib = self.library.read().or_recover();
        DpapiStatus {
            enabled: true,
            encrypted_proxies: lib.encrypted_proxy_count(),
            encrypted_accounts: lib.encrypted_account_count(),
            encrypted_api_token: !lib.prefs.api_token.is_empty(),
        }
    }

    pub fn flush_all(&self) -> Result<()> {
        let recovery = self.flush_live_recovery_snapshot();
        self.sync.ai.flush(&self.data_dir)?;
        if self.saved_preferences.load(Ordering::Acquire)
            < self.preference_revision.load(Ordering::Acquire)
        {
            self.persist()?
        }
        recovery
    }

    pub fn stop_and_flush(&self) {
        self.sync.ai.stop();
        self.sync.ai.begin_shutdown();
        if self.flush_all().is_err() {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "Manager state flush failed");
        }
    }
}
