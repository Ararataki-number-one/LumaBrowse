use super::selector::ranked;
use super::types::Pool;
use super::types::Result;
use super::types::STORE;
use super::types::{Radar, RadarView};
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::core::vault;
use crate::sync::emitter::SyncEventEmitter;
use serde_json::Value;
use serde_json::json;
use zeroize::Zeroizing;

impl Pool {
    pub(super) fn refresh_status(&mut self) {
        self.rollover();
        for a in &mut self.accounts {
            a.revive();
        }
    }
}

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
        let load = || -> crate::core::Result<Option<Pool>> {
            let path = crate::core::paths::managed(&state.data_dir, std::path::Path::new(STORE))?;
            let Some(bytes) = crate::core::paths::read_optional(&path, super::types::STORE_LIMIT)?
            else {
                return Ok(None);
            };
            let raw = std::str::from_utf8(&bytes)?;
            if !vault::is_protected(raw) {
                return Err("账号池格式无效".into());
            }
            let data = Zeroizing::new(vault::unprotect_string(raw)?);
            Ok(Some(serde_json::from_str(&data)?))
        };
        match load() {
            Ok(Some(pool)) => *self.pool.write().or_recover() = pool,
            Ok(None) => {}
            Err(_) => {
                self.pool.write().or_recover().storage_unavailable = true;
                state.log_activity(
                    None,
                    "warn",
                    "配额账号池无法读取，已保护原文件",
                    "请检查 quota_pool.dpapi 和当前 Windows 用户后重启",
                );
            }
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
        let transaction = self.pool.reserve();
        let guard = self.pool.read().or_recover();
        let mut p = guard.clone();
        p.rollover();
        let result = apply(&mut p)?;
        let config_changed = guard.accounts.len() != p.accounts.len()
            || guard
                .accounts
                .iter()
                .zip(&p.accounts)
                .any(|(a, b)| a.id != b.id || a.model_filter != b.model_filter);
        drop(guard);
        p.updated = now_ms();
        p.save(&state.data_dir)?;
        let event = if kind == "account_switched" {
            p.recent.first().cloned().unwrap_or_default()
        } else {
            json!({"updatedAtMs":p.updated})
        };
        *transaction.write() = p;
        drop(transaction);
        if config_changed {
            state.sync.auto_cloud.pool_changed(&state.data_dir)
        }
        self.notify(state, kind, event);
        Ok(result)
    }
    pub(super) fn running(&self) -> bool {
        self.listener
            .lock()
            .or_recover()
            .as_ref()
            .is_some_and(|t| !t.is_finished())
    }
    pub(crate) fn health(&self) -> Value {
        let port = self.pool.read().or_recover().port;
        // Check only the local listening socket. No credentials, model requests or quota probes.
        let running = self.running()
            && std::net::TcpStream::connect_timeout(
                &(std::net::Ipv4Addr::LOCALHOST, port).into(),
                std::time::Duration::from_millis(250),
            )
            .is_ok();
        let mut p = self.pool.write().or_recover();
        p.refresh_status();
        let selected = |path| ranked(&p, path, None).first().map(|a| a.id.as_str());
        let mut ready = 0;
        let mut cooldown = 0;
        let mut errors = 0;
        let mut exhausted = 0;
        let mut accounts = Vec::new();
        for a in p.accounts.iter().filter(|a| !a.web()) {
            if a.enabled {
                match a.status.as_str() {
                    "error" => errors += 1,
                    "exhausted" => exhausted += 1,
                    _ if a.ready() => ready += 1,
                    _ => cooldown += 1,
                }
            }
            accounts.push(json!({
                "id":a.id, "provider":a.provider, "enabled":a.enabled, "status":a.status,
                "healthScore":a.health_score(), "avgLatencyMs":a.latency_ms(),
                "consecutiveErrors":a.consecutive_errors, "nextResetSecs":a.next_reset_secs()
            }));
        }
        json!({
            "ok":running && ready > 0, "gatewayRunning":running, "gatewayPort":port,
            "strategy":p.strategy, "readyCount":ready, "cooldownCount":cooldown,
            "errorCount":errors, "exhaustedCount":exhausted,
            "selected":{"openai":selected("/v1/responses"),"anthropic":selected("/v1/messages")},
            "accounts":accounts
        })
    }
    pub fn view(&self, state: &AppState, local: bool) -> Value {
        let running = self.running();
        // Capture window state before taking the pool lock. Project only
        // public fields, without cloning a second pool of account keys.
        let live = local.then(|| state.running_ids());
        let mut p = self.pool.write().or_recover();
        p.refresh_status();
        let snapshot = RadarView {
            today_requests: p.usage.requests,
            today_failovers: p.usage.failovers,
            today_tokens: p.usage.tokens,
            gateway_running: running,
            gateway_port: p.port,
            strategy: p.strategy.clone(),
            active_account_id: p.active.clone(),
            updated_at_ms: p.updated,
            accounts: p.accounts.iter().map(|a| a.view(live.as_ref())).collect(),
            recent_switches: p.recent.clone(),
        };
        drop(p);
        json!(snapshot)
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
