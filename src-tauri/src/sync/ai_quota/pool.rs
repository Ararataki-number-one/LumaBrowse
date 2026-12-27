use super::types::Pool;
use super::types::Radar;
use super::types::Result;
use super::types::STORE;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::core::vault;
use crate::sync::emitter::SyncEventEmitter;
use serde_json::Value;
use serde_json::json;
use zeroize::Zeroizing;

impl Radar {
    pub(super) fn notify(&self, state: &AppState, kind: &str, event: Value) {
        state
            .sync
            .events
            .publish(None, "ai_quota", kind, event.clone());
        let emit = self.emit.lock().or_recover().clone();
        if let Some(e) = emit {
            e("ai-quota-changed", json!({"kind":kind,"payload":event}))
        }
    }

    pub fn init(&self, state: &AppState) {
        if let Ok(raw) = std::fs::read_to_string(state.data_dir.join(STORE))
            && vault::is_protected(&raw)
            && let Ok(data) = vault::unprotect_string(&raw).map(Zeroizing::new)
            && let Ok(pool) = serde_json::from_str(&data)
        {
            *self.pool.lock().or_recover() = pool
        }
    }
    pub fn set_emitter(&self, e: SyncEventEmitter) {
        *self.emit.lock().or_recover() = Some(e)
    }
    pub(super) fn change<T>(
        &self,
        state: &AppState,
        kind: &str,
        apply: impl FnOnce(&mut Pool) -> Result<T>,
    ) -> Result<T> {
        let mut guard = self.pool.lock().or_recover();
        let mut p = guard.clone();
        p.rollover();
        let result = apply(&mut p)?;
        let config_changed = guard.accounts.len() != p.accounts.len()
            || guard
                .accounts
                .iter()
                .zip(&p.accounts)
                .any(|(a, b)| a.id != b.id || a.model_filter != b.model_filter);
        p.updated = now_ms();
        p.save(&state.data_dir)?;
        let event = if kind == "account_switched" {
            p.recent.first().cloned().unwrap_or_default()
        } else {
            json!({"updatedAtMs":p.updated})
        };
        *guard = p;
        drop(guard);
        if config_changed {
            state.sync.auto_cloud.pool_changed(&state.data_dir)
        }
        self.notify(state, kind, event);
        Ok(result)
    }
    pub fn view(&self, state: &AppState, local: bool) -> Value {
        let running = self
            .listener
            .lock()
            .or_recover()
            .as_ref()
            .is_some_and(|t| !t.is_finished());
        let mut p = self.pool.lock().or_recover();
        p.rollover();
        for a in &mut p.accounts {
            a.revive();
        }
        json!({"todayRequests":p.usage.requests,"todayFailovers":p.usage.failovers,"todayTokens":p.usage.tokens,"gatewayRunning":running,"gatewayPort":p.port,"strategy":p.strategy,"activeAccountId":p.active,"updatedAtMs":p.updated,"accounts":p.accounts.iter().map(|a|a.view(local,state)).collect::<Vec<_>>(),"recentSwitches":p.recent})
    }
    pub fn stop(&self) {
        if let Some(t) = self.listener.lock().or_recover().take() {
            t.abort()
        }
    }
}
pub(super) fn switched(p: &mut Pool, from: &str, to: &str, reason: &str) {
    let label = |id: &str| {
        p.accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.as_str())
            .unwrap_or_default()
    };
    let row = json!({"fromName":label(from),"toName":label(to),"reason":reason,"atMs":now_ms()});
    p.active = to.into();
    p.recent.insert(0, row);
    p.recent.truncate(12);
}
