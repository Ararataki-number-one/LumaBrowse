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

const ACTIVITY_LIMIT: usize = 200;
const MESSAGE_BYTES: usize = 1024;
const DETAIL_BYTES: usize = 4096;

fn activity_field(value: impl Into<String>, limit: usize) -> String {
    let raw = zeroize::Zeroizing::new(value.into());
    // Never redact just a prefix: a credential marker may follow the cut.
    // Avoid allocating another oversized lowercase buffer for unbounded errors.
    if raw.len() > 16 * 1024 {
        return "（字段过长，已省略）".into();
    }
    let clean = crate::core::validation::activity_text(&raw);
    if clean.len() <= limit {
        return clean.to_owned();
    }
    let mut clipped = String::with_capacity(limit);
    clipped.push_str(&clean[..clean.floor_char_boundary(limit - '…'.len_utf8())]);
    clipped.push('…');
    clipped
}

fn prepend_activity(entries: &mut Vec<ActivityEntry>, entry: ActivityEntry) {
    entries.truncate(ACTIVITY_LIMIT - 1);
    if entries.len() == entries.capacity() && entries.len() > ACTIVITY_LIMIT / 2 {
        entries.reserve_exact(ACTIVITY_LIMIT - entries.len());
    }
    entries.insert(0, entry);
}

impl AppState {
    /// Publish a restored library only after the redb row and public snapshot
    /// have both committed. Keep reads available while validating and writing.
    pub(crate) fn commit_library_import<T>(
        &self,
        edit: impl FnOnce(&mut crate::core::model::Library) -> Result<T>,
    ) -> Result<T> {
        let _writer = self.writer.reserve();
        let transaction = self.library.reserve();
        let mut next = self.library.read().or_recover().clone();
        let result = edit(&mut next)?;
        let plan = crate::core::storage::RestorePlan {
            id: uuid::Uuid::new_v4().to_string(),
            files: Vec::new(),
        };
        match self
            .storage
            .with(|db| db.commit_offline_restore(&next, plan, None))?
        {
            "Committed" => {}
            "RetryRequired" => return Err("写入中断，请重启后重试".into()),
            _ => return Err("无法保存，已回滚本次更改".into()),
        }
        *transaction.write() = next;
        drop(transaction);
        let saved = self.library.read().or_recover().clone();
        self.sync.auto_cloud.library_changed(&saved);
        Ok(result)
    }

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
        let entry = self.record_activity(level, message, detail, app.is_some());
        if let (Some(handle), Some(entry)) = (app, entry) {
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
        let entry = self.record_activity(level, message, detail, emitter.is_some());
        if let (Some(emit), Some(entry)) = (emitter, entry)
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
        notify: bool,
    ) -> Option<ActivityEntry> {
        let entry = ActivityEntry {
            id: self.next_activity_id.fetch_add(1, Ordering::Relaxed),
            at: now(),
            level: level[..level.floor_char_boundary(32)].into(),
            message: activity_field(message, MESSAGE_BYTES),
            detail: activity_field(detail, DETAIL_BYTES),
        };
        let outgoing = notify.then(|| entry.clone());
        prepend_activity(&mut self.activities.lock().or_recover(), entry);
        self.unread_activities.fetch_add(1, Ordering::Relaxed);
        outgoing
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_burst_is_byte_bounded_and_newest_first() {
        let mut list = Vec::new();
        let text = "测".repeat(1500);
        for id in 1..=256 {
            prepend_activity(
                &mut list,
                ActivityEntry {
                    id,
                    at: id,
                    level: "info".into(),
                    message: activity_field(&text, MESSAGE_BYTES),
                    detail: activity_field(&text, DETAIL_BYTES),
                },
            );
        }
        assert_eq!(list.len(), ACTIVITY_LIMIT);
        assert_eq!(list.capacity(), ACTIVITY_LIMIT);
        assert_eq!(list[0].id, 256);
        assert_eq!(list[199].id, 57);
        assert!(list.iter().all(|e| e.message.len() <= MESSAGE_BYTES
            && e.detail.len() <= DETAIL_BYTES
            && e.detail.ends_with('…')));
        assert_eq!(
            activity_field(format!("{text} token=secret"), MESSAGE_BYTES),
            "•••"
        );
        assert!(!activity_field("x".repeat(65536), DETAIL_BYTES).contains('x'));
    }
}
