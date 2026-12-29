use super::types::AiAccountEntry;
use super::types::Radar;
use crate::core::RecoverLock;
use crate::core::model::now_ms;

pub(super) const NETWORK_SWITCH: &str = "网络超时/连接中断自动切换";
pub(super) const OVERLOADED: &str = "上游过载/5xx 自动切换";

impl AiAccountEntry {
    pub(super) fn transient(&mut self, reason: &str, retry_after: Option<i64>) {
        self.checked = now_ms();
        let delay = 15_000_i64 << self.consecutive_errors.min(3);
        self.consecutive_errors = self.consecutive_errors.saturating_add(1);
        let until = retry_after.filter(|&t| t > self.checked);
        if let Some(t) = until {
            self.retry_until = self.retry_until.max(t);
        }
        self.cool(until.unwrap_or(self.checked + delay));
        self.error = reason.into();
    }
}

/// Only health fields cross the asynchronous boundary. Never replace usage,
/// credentials, filters, or manual configuration with a stale request copy.
pub(super) struct AccountOutcome<'a> {
    pub(super) observed: &'a AiAccountEntry,
    pub(super) probe: bool,
}
impl AccountOutcome<'_> {
    pub(super) fn merge(self, current: &mut AiAccountEntry) {
        let a = self.observed;
        let stale = current.generation != a.generation;
        current.retry_until = current.retry_until.max(a.retry_until);
        current.recovery |= a.recovery;
        let auth =
            |a: &AiAccountEntry| a.error.starts_with("HTTP 401") || a.error.starts_with("HTTP 403");
        if !auth(a)
            && (stale || !self.probe || !a.ready())
            && (auth(current) || current.status == "exhausted" && a.status != "exhausted")
        {
            return;
        }
        if stale && !auth(a) && a.status != "exhausted" && a.status != "cooldown" {
            return;
        }
        if current.cooldown > now_ms()
            && !matches!(a.status.as_str(), "cooldown" | "exhausted")
            && !auth(a)
        {
            return;
        }
        current.generation = current.generation.saturating_add(1);
        current.consecutive_errors = current.consecutive_errors.max(a.consecutive_errors);
        current.checked = current.checked.max(a.checked);
        current.status.clone_from(&a.status);
        current.error.clone_from(&a.error);
        current.remaining = a.remaining;
        current.balance.clone_from(&a.balance);
        current.cooldown = if a.status == "cooldown" {
            current.cooldown.max(a.cooldown).max(current.retry_until)
        } else {
            0
        };
        current.reset = a.reset.max(current.cooldown).max(current.retry_until);
        if self.probe && a.ready() {
            current.retry_until = 0;
            current.recovery = false;
            current.consecutive_errors = 0;
        }
    }
}
pub(super) struct RecoveryLease<'a> {
    pub(super) radar: &'a Radar,
    pub(super) id: String,
}
impl Drop for RecoveryLease<'_> {
    fn drop(&mut self) {
        self.radar.recovering.lock().or_recover().remove(&self.id);
    }
}
impl Radar {
    pub(super) fn claim(&self, id: &str) -> Option<RecoveryLease<'_>> {
        self.recovering
            .lock()
            .or_recover()
            .insert(id.to_owned())
            .then(|| RecoveryLease {
                radar: self,
                id: id.into(),
            })
    }
}
