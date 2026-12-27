use super::account::account;
use super::types::INVALID;
use super::types::Result;
use crate::core::context::AppState;
use serde_json::json;

#[cfg(test)]
pub(super) fn record_attempt(
    state: &AppState,
    id: &str,
    failover: bool,
    start: std::time::Instant,
) {
    let ms = start.elapsed().as_millis().clamp(1, u32::MAX as u128) as u64;
    let _ = state.sync.ai.metrics(state, "quota_updated", |p| {
        let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
        a.usage.requests = a.usage.requests.saturating_add(1);
        a.usage.latency_sum = a.usage.latency_sum.saturating_add(ms);
        if failover {
            p.usage.failovers = p.usage.failovers.saturating_add(1);
            a.usage.failovers = a.usage.failovers.saturating_add(1)
        } else {
            p.usage.requests = p.usage.requests.saturating_add(1)
        }
        Ok(())
    });
}
#[cfg(test)]
pub(super) fn record_tokens(state: &AppState, id: &str, n: u64) {
    if n == 0 {
        return;
    }
    let _ = state.sync.ai.metrics(state, "quota_updated", |p| {
        let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
        a.usage.tokens = a.usage.tokens.saturating_add(n);
        p.usage.tokens = p.usage.tokens.saturating_add(n);
        Ok(())
    });
}

#[cfg(test)]
pub(in crate::sync) fn seed_for_tests(state: &AppState, key: &str, token: &str) -> Result<String> {
    let a = account(
        state,
        &json!({"name":"QA","apiKey":key,"mode":"api_key","provider":"openai","modelFilter":"gpt-"}),
    )?;
    let id = a.id.clone();
    state.sync.ai.change(state, "quota_updated", |p| {
        p.accounts.push(a);
        p.token = token.to_owned();
        Ok(id)
    })
}
