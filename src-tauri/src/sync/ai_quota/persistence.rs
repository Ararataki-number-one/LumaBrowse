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
        let data = Zeroizing::new(serde_json::to_string(self).map_err(|_| IO)?);
        let secret = vault::protect_string(&data).map_err(|_| IO)?;
        Ok(secret.into_bytes())
    }
    pub(super) fn save(&mut self, root: &std::path::Path) -> Result<()> {
        atomic_write(&root.join(STORE), &self.encoded()?).map_err(|_| IO)?;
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

impl Radar {
    pub(crate) fn begin_shutdown(&self) {
        self.pool.lock().or_recover().exiting = true;
    }
    pub(crate) fn flush(&self, root: &std::path::Path) -> Result<()> {
        self.pool.lock().or_recover().flush(root)
    }

    // The pool lock serializes snapshots, flushes and immediate configuration
    // commits. A failed write leaves the dirty count intact for retry.
    pub(super) fn metrics(
        &self,
        state: &AppState,
        kind: &str,
        apply: impl FnOnce(&mut Pool) -> Result<()>,
    ) -> Result<()> {
        let mut p = self.pool.lock().or_recover();
        p.rollover();
        apply(&mut p)?;
        p.updated = now_ms();
        p.pending = p.pending.saturating_add(1);
        if p.exiting || p.pending >= METRIC_BATCH {
            p.save(&state.data_dir)?;
        } else if !p.scheduled {
            let pool = Arc::downgrade(&self.pool);
            let root = state.data_dir.clone();
            p.scheduled = true;
            if std::thread::Builder::new()
                .name("quota-flush".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(FLUSH_DELAY);
                        let Some(pool) = pool.upgrade() else { break };
                        let mut p = pool.lock().or_recover();
                        if p.flush(&root).is_ok() || p.exiting {
                            p.scheduled = false;
                            break;
                        }
                    }
                })
                .is_err()
            {
                p.scheduled = false;
                p.save(&state.data_dir)?;
            }
        }
        let event = if kind == "account_switched" {
            p.recent.first().cloned().unwrap_or_default()
        } else {
            json!({"updatedAtMs":p.updated})
        };
        drop(p);
        self.notify(state, kind, event);
        Ok(())
    }
}
