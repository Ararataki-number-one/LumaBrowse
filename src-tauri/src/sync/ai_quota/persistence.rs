use super::types::IO;
use super::types::Pool;
use super::types::Radar;
use super::types::Result;
use super::types::STORE;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::core::storage::atomic_write;
use crate::core::vault;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

pub(super) const METRIC_BATCH: u32 = 128;
pub(super) const FLUSH_DELAY: Duration = Duration::from_secs(2);

impl Pool {
    pub(in crate::sync) fn encoded(&self) -> Result<Vec<u8>> {
        if self.storage_unavailable {
            return Err(IO);
        }
        let data = Zeroizing::new(serde_json::to_string(self).map_err(|_| IO)?);
        if data.len() > super::types::STORE_LIMIT {
            return Err(IO);
        }
        let secret = vault::protect_string(&data).map_err(|_| IO)?;
        if secret.len() > super::types::STORE_LIMIT {
            return Err(IO);
        }
        Ok(secret.into_bytes())
    }
    pub(super) fn save(&mut self, root: &std::path::Path) -> Result<()> {
        let path =
            crate::core::paths::managed(root, std::path::Path::new(STORE)).map_err(|_| IO)?;
        atomic_write(&path, &self.encoded()?).map_err(|_| IO)?;
        self.pending = 0;
        Ok(())
    }
    pub(super) fn flush(&mut self, root: &std::path::Path) -> Result<()> {
        if self.pending != 0 {
            self.save(root)?;
        }
        Ok(())
    }
}

fn flush_snapshot(
    pool: &crate::core::transaction::Staged<Pool>,
    root: &std::path::Path,
    scheduled: bool,
) -> Result<()> {
    let transaction = pool.reserve();
    let mut snapshot = pool.read().or_recover().clone();
    let result = snapshot.flush(root);
    let mut current = transaction.write();
    if result.is_ok() {
        current.pending = 0;
    }
    if scheduled && (result.is_ok() || current.exiting) {
        current.scheduled = false;
        return Ok(());
    }
    result
}

impl Radar {
    pub(crate) fn begin_shutdown(&self) {
        self.pool.write().or_recover().exiting = true;
    }
    pub(crate) fn flush(&self, root: &std::path::Path) -> Result<()> {
        flush_snapshot(&self.pool, root, false)
    }

    // The pool lock serializes snapshots, flushes and immediate configuration
    // commits. A failed write leaves the dirty count intact for retry.
    pub(super) fn metrics(
        &self,
        state: &AppState,
        kind: &str,
        apply: impl FnOnce(&mut Pool) -> Result<()>,
    ) -> Result<()> {
        let mut p = self.pool.write().or_recover();
        p.rollover();
        apply(&mut p)?;
        p.updated = now_ms();
        p.pending = p.pending.saturating_add(1);
        let flush = p.exiting || p.pending >= METRIC_BATCH;
        let schedule = !flush && !p.scheduled;
        p.scheduled |= schedule;
        let event = if kind == "account_switched" {
            p.recent.first().cloned().unwrap_or_default()
        } else {
            json!({"updatedAtMs":p.updated})
        };
        drop(p);
        if flush {
            self.flush(&state.data_dir)?;
        } else if schedule {
            let pool = Arc::downgrade(&self.pool);
            let root = state.data_dir.clone();
            if std::thread::Builder::new()
                .name("quota-flush".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(FLUSH_DELAY);
                        let Some(pool) = pool.upgrade() else { break };
                        if flush_snapshot(&pool, &root, true).is_ok() {
                            break;
                        }
                    }
                })
                .is_err()
            {
                self.pool.write().or_recover().scheduled = false;
                self.flush(&state.data_dir)?;
            }
        }
        self.notify(state, kind, event);
        Ok(())
    }
}
