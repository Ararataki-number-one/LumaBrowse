//! Compute one deadline from the current Beijing wall clock. Re-evaluate on
//! every wake so a late timer can use the original ten-minute catch-up window.

use super::model::{RollCallConfig, RollCallRuntimeState};
use super::protocol::{matched_vacation, parse_clock_hm};
use chrono::{NaiveDateTime, Timelike};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Paused,
    Sleep(Duration),
    Run(String),
}

fn minute(text: &str) -> Option<u32> {
    parse_clock_hm(text).map(|(h, m)| h * 60 + m)
}

pub(super) fn next_step(
    cfg: &RollCallConfig,
    state: &RollCallRuntimeState,
    now: NaiveDateTime,
) -> Step {
    let schedule = &cfg.schedule;
    let start = minute(&schedule.window_start).unwrap_or(21 * 60 + 30);
    let end = minute(&schedule.window_end)
        .unwrap_or(23 * 60 + 59)
        .min(1439);
    if start > end || !schedule.times.iter().any(|slot| minute(slot).is_some()) {
        return Step::Paused;
    }

    let today = now.date().to_string();
    let current = now.num_seconds_from_midnight() / 60;
    let elapsed = Duration::new(u64::from(now.num_seconds_from_midnight()), now.nanosecond());
    let sleep_until = |target: u32| {
        Step::Sleep(Duration::from_secs(u64::from(target) * 60).saturating_sub(elapsed))
    };
    let tomorrow = start + 24 * 60;
    if current > end
        || state.last_success_date == today
        || matched_vacation(cfg, now.date()).is_some()
    {
        return sleep_until(tomorrow);
    }

    let jitter = schedule.time_jitter_minutes.clamp(0.0, 20.0) as u32;
    let mut next = tomorrow;
    let mut earliest = start;
    for slot in &schedule.times {
        let Some(base) = minute(slot) else {
            continue;
        };
        let target = (base + deterministic_jitter(&today, slot, jitter)).min(end);
        let last = (target + 10).min(end);
        let first = target.max(earliest);
        if first > last || current > last {
            continue;
        }
        if current < first {
            next = next.min(first);
            continue;
        }
        let key = format!("{today}|{slot}");
        if state.last_slot_key != key {
            return Step::Run(key);
        }
        // Configured order breaks ties. A later overlapping slot can run only
        // after this one expires, preventing retries alternating between keys.
        earliest = last + 1;
    }
    sleep_until(next)
}

fn deterministic_jitter(date: &str, slot: &str, max_min: u32) -> u32 {
    if max_min == 0 {
        return 0;
    }
    let mut hash = 2166136261u32;
    for b in date
        .bytes()
        .chain(std::iter::once(b'|'))
        .chain(slot.bytes())
    {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash % (max_min + 1)
}
