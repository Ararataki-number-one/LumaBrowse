use super::types::INVALID;
use super::types::Usage;
use super::usage::TokenCounter;
use super::usage::day;
use crate::core::context::AppState;
use std::sync::Arc;

#[derive(PartialEq)]
pub(super) enum Phase {
    Started,
    HeadersReceived,
    Streaming,
    Completed,
    Interrupted,
}
pub(super) struct RequestMeter {
    pub(super) state: Arc<AppState>,
    pub(super) account: String,
    pub(super) phase: Phase,
    pub(super) usage: TokenCounter,
    pub(super) started_day: i32,
    pub(super) header_ms: Option<u64>,
    pub(super) start: std::time::Instant,
    pub(super) failover: bool,
}
impl RequestMeter {
    pub(super) fn new(state: Arc<AppState>, account: String, failover: bool) -> Self {
        Self {
            state,
            account,
            phase: Phase::Started,
            usage: TokenCounter::default(),
            started_day: day(),
            header_ms: None,
            start: std::time::Instant::now(),
            failover,
        }
    }
    pub(super) fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis().clamp(1, u32::MAX as u128) as u64
    }
    pub(super) fn headers_received(&mut self) {
        use crate::core::RecoverLock;
        let ms = self.elapsed_ms();
        self.header_ms = Some(ms);
        self.phase = Phase::HeadersReceived;
        // Record headers immediately, even for streams that stay open for minutes.
        let mut pool = self.state.sync.ai.pool.write().or_recover();
        if let Some(a) = pool.accounts.iter_mut().find(|a| a.id == self.account) {
            a.avg_latency_ms = match a.avg_latency_ms {
                0 => ms as u32,
                old => ((3 * u64::from(old) + ms + 2) / 4) as u32,
            };
        }
    }
    pub(super) fn finish(&mut self, complete: bool) {
        if matches!(self.phase, Phase::Completed | Phase::Interrupted) {
            return;
        }
        self.phase = if complete {
            Phase::Completed
        } else {
            Phase::Interrupted
        };
        let _ = self
            .state
            .sync
            .ai
            .metrics(&self.state, "quota_updated", |p| {
                let a = p
                    .accounts
                    .iter_mut()
                    .find(|a| a.id == self.account)
                    .ok_or(INVALID)?;
                for (u, global) in [(&mut p.usage, true), (&mut a.usage, false)] {
                    u.record(self, global);
                }
                Ok(())
            });
    }
}
impl Drop for RequestMeter {
    fn drop(&mut self) {
        self.finish(false)
    }
}
impl Usage {
    // Late completions are attributed to the request start date, never
    // incrementing today's counters with yesterday's tokens.
    pub(super) fn record(&mut self, m: &RequestMeter, global: bool) {
        if self.day != m.started_day {
            let old = self.previous.get_or_insert_with(|| {
                Box::new(Usage {
                    day: m.started_day,
                    ..Default::default()
                })
            });
            if old.day != m.started_day {
                **old = Usage {
                    day: m.started_day,
                    ..Default::default()
                };
            }
            old.record(m, global);
            return;
        }
        if !global || !m.failover {
            self.requests = self.requests.saturating_add(1);
        }
        if m.failover {
            self.failovers = self.failovers.saturating_add(1);
        }
        self.latency_sum = self.latency_sum.saturating_add(m.header_ms.unwrap_or(0));
        self.tokens = self.tokens.saturating_add(m.usage.tokens());
        if m.phase == Phase::Completed {
            self.completed = self.completed.saturating_add(1)
        } else {
            self.interrupted = self.interrupted.saturating_add(1)
        }
        if !m.usage.reported {
            self.unreported = self.unreported.saturating_add(1)
        }
    }
}
