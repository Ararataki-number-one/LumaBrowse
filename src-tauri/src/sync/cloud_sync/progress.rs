//! Persist backup generations and observe meaningful library and workbench changes.

use super::{config::read, signing::sha};
use crate::core::{RecoverLock, context::AppState, model::now_ms, storage::atomic_write};
use crate::sync::runtime::{BackupProgress, CloudState};
use serde::Serialize;
use serde_json::json;
use std::{
    path::Path,
    sync::{Arc, Mutex, Weak, atomic::Ordering::SeqCst},
};
use zeroize::Zeroizing;

thread_local! { pub(super) static APPLYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub type AutoCloud = CloudState<AppState>;

impl BackupProgress {
    pub(super) fn changed(&mut self, now: i64) {
        self.local_generation = self.local_generation.saturating_add(1);
        self.last_change_at_ms = now;
    }
    pub(super) fn confirmed(&mut self, generation: Option<u64>, revision: String) {
        if let Some(g) = generation {
            self.uploaded_generation = self.uploaded_generation.max(g.min(self.local_generation));
        }
        self.remote_revision = Some(revision);
    }
    pub(super) fn due(&self, now: i64, exit: bool) -> bool {
        self.local_generation > self.uploaded_generation
            && (exit || now.saturating_sub(self.last_change_at_ms) >= 15000)
    }
}
const PROGRESS: &str = "backup_progress.json";
impl AutoCloud {
    pub(super) fn update(&self, change: impl FnOnce(&mut BackupProgress)) {
        let _writer = self.progress_writer.reserve();
        let p = {
            let mut p = self.progress.lock().or_recover();
            change(&mut p);
            p.clone()
        };
        self.wake.notify_one();
        if let Some(state) = self.owner.get().and_then(Weak::upgrade)
            && let Ok(bytes) = serde_json::to_vec(&p)
        {
            let _ = atomic_write(&state.data_dir.join(PROGRESS), &bytes);
        }
    }
    pub(super) fn pending(&self) -> i64 {
        let p = self.progress.lock().or_recover();
        if p.due(now_ms(), true) {
            p.last_change_at_ms
        } else {
            0
        }
    }

    pub fn init(&self, state: &Arc<AppState>) {
        let _ = self.owner.set(Arc::downgrade(state));
        if let Ok(path) = crate::core::paths::managed(&state.data_dir, Path::new(PROGRESS))
            && let Ok(Some(raw)) = crate::core::paths::read_optional(&path, 1024 * 1024)
            && let Ok(saved) = serde_json::from_slice(&raw)
        {
            *self.progress.lock().or_recover() = saved;
        }
        self.enabled.store(
            read(&state.data_dir).is_ok_and(|c| c.settings.auto_sync_enabled),
            SeqCst,
        );
        self.library_changed(&state.library.read().or_recover());
        self.board_changed(&state.workbench.read().or_recover());
    }
    pub fn pool_changed(&self, root: &Path) {
        if self.enabled.load(SeqCst)
            && !APPLYING.get()
            && read(root).is_ok_and(|c| c.settings.include_ai_pool)
        {
            self.update(|p| p.changed(now_ms()));
        }
    }
    pub fn library_changed(&self, lib: &crate::core::model::Library) {
        let synced = lib
            .profiles
            .iter()
            .filter(|p| p.sync_to_phone)
            .collect::<Vec<_>>();
        self.observe(
            &self.library,
            (&synced, &lib.accounts, &lib.deleted_accounts),
            "env",
            "env_updated",
        );
    }
    pub fn board_changed(&self, wb: &crate::plugins::registry::WorkbenchState) {
        self.observe(
            &self.board,
            (&wb.canvas_layout, &wb.cloud_bookmarks, &wb.custom_plugins),
            "workbench",
            "workbench_updated",
        );
    }
    fn observe(&self, slot: &Mutex<Option<String>>, data: impl Serialize, topic: &str, kind: &str) {
        let Ok(bytes) = serde_json::to_vec(&data) else {
            return;
        };
        let digest = sha(Zeroizing::new(bytes));
        let mut lock = slot.lock().or_recover();
        if lock.as_ref() == Some(&digest) {
            return;
        }
        if lock.replace(digest).is_none() {
            return;
        }
        drop(lock);
        if let Some(state) = self.owner.get().and_then(Weak::upgrade) {
            state.sync.events.publish(None, topic, kind, json!({}));
        }
        if self.enabled.load(SeqCst) && !APPLYING.get() {
            self.update(|p| p.changed(now_ms()));
        }
    }
}
