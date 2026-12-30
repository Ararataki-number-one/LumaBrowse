//! Share a small budget for additional threads across simultaneous batches.
//! The caller always participates, including when the OS declines a thread.
use crate::core::{RecoverLock, Result};
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const EXTRA_WORKERS: usize = 7;
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(EXTRA_WORKERS);

pub(super) fn run<T: Send, R: Send>(items: Vec<T>, task: impl Fn(usize, T) -> R + Sync) -> Vec<R> {
    let count = items.len();
    let queue = Mutex::new(items.into_iter().enumerate());
    let outcomes = Mutex::new(Vec::with_capacity(count));
    let work = || loop {
        let next = queue.lock().or_recover().next();
        let Some((index, item)) = next else { break };
        let result = task(index, item);
        outcomes.lock().or_recover().push(result);
    };
    thread::scope(|scope| {
        for _ in 1..count {
            let Ok(permit) = SLOTS.try_acquire() else {
                break;
            };
            if thread::Builder::new()
                .name("batch-worker".into())
                .spawn_scoped(scope, move || {
                    let _slot = permit;
                    work();
                })
                .is_err()
            {
                break;
            }
        }
        work();
    });
    outcomes.into_inner().or_recover()
}

/// Check for shutdown, timeout and human takeover while waiting. A queued
/// item waits until its original deadline, never the full delay a second time.
pub(super) fn pause(
    start: Instant,
    ms: u64,
    id: u32,
    check: &impl Fn(u32) -> Result<()>,
) -> Result<()> {
    let delay = Duration::from_millis(ms);
    loop {
        check(id)?;
        let left = delay.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(());
        }
        thread::sleep(left.min(Duration::from_millis(100)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[test]
    fn batch_concurrency_is_bounded_and_target_indices_survive() {
        let current = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let mut outcomes = run((0..100).collect(), |index, value| {
            peak.fetch_max(current.fetch_add(1, SeqCst) + 1, SeqCst);
            thread::sleep(Duration::from_millis(2));
            current.fetch_sub(1, SeqCst);
            assert_eq!(index, value);
            value
        });
        outcomes.sort_unstable();
        assert_eq!(outcomes, (0..100).collect::<Vec<_>>());
        assert!(peak.load(SeqCst) <= EXTRA_WORKERS + 1);
        assert_eq!(current.load(SeqCst), 0);
    }

    #[test]
    fn cancellation_interrupts_long_stagger() {
        let calls = AtomicUsize::new(0);
        let start = Instant::now();
        let result = pause(start, 5000, 7, &|_| {
            if calls.fetch_add(1, SeqCst) == 0 {
                Ok(())
            } else {
                Err("cancelled".into())
            }
        });
        assert!(result.is_err());
        assert_eq!(calls.load(SeqCst), 2);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
