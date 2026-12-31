//! Visibility-aware telemetry and independent background maintenance deadlines.
use super::{AppState, LiveBrowser, idle_tabs::IdleScheduler};
use crate::browser::{
    cdp,
    engines::LaunchMode,
    memory::{self, MemoryTelemetrySnapshot},
    win32_layout,
};
use crate::core::{RecoverLock, model::now};
use crate::network::proxy_bridge::BridgeSnapshot;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

const GC_INTERVAL: Duration = Duration::from_secs(180);
const HIBERNATE_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Sample {
    profile_id: u32,
    snapshot: BridgeSnapshot,
    tick: u64,
}

type Counters = (u64, u64, u64, u64);

#[derive(Default)]
struct TrafficCache(HashMap<u32, Counters>);

impl TrafficCache {
    fn changed(&self, id: u32, counters: Counters) -> bool {
        self.0.get(&id) != Some(&counters)
    }

    fn record(&mut self, id: u32, snapshot: &BridgeSnapshot) {
        self.0.insert(
            id,
            (
                snapshot.bytes_up,
                snapshot.bytes_down,
                snapshot.active,
                snapshot.connections,
            ),
        );
    }

    fn prune(&mut self, sessions: &BTreeMap<u32, Arc<LiveBrowser>>) {
        self.0
            .retain(|id, _| sessions.get(id).is_some_and(|s| s.bridge.is_some()));
    }
}

fn memory_changed(
    previous: &mut Option<MemoryTelemetrySnapshot>,
    sample: &MemoryTelemetrySnapshot,
) -> bool {
    // The sample time is metadata. Compare all counters, including the per-profile rows.
    if let Some(old) = previous {
        old.sampled_at = sample.sampled_at;
        old != sample
    } else {
        true
    }
}

impl AppState {
    pub(super) fn memory_roots(&self) -> Vec<(u32, u32)> {
        self.sessions
            .lock()
            .or_recover()
            .values()
            .map(|s| (s.profile_id, s.pid))
            .collect()
    }

    pub(crate) fn memory_snapshot(&self, force_refresh: bool) -> MemoryTelemetrySnapshot {
        self.memory_cache
            .snapshot(&self.memory_roots(), force_refresh)
    }

    pub fn sample_memory(&self) -> MemoryTelemetrySnapshot {
        self.memory_snapshot(false)
    }

    pub(crate) fn set_manager_hidden(&self, hidden: bool) {
        self.manager_hidden.store(hidden, Ordering::Release);
        self.visibility_epoch.fetch_add(1, Ordering::AcqRel);
        self.wake_browser_workers();
    }

    pub(crate) fn wake_telemetry(&self) {
        self.telemetry_wake.notify_one();
    }

    fn emit_traffic(&self, app: &AppHandle, cache: &mut TrafficCache, tick: u64) -> bool {
        let hidden = self.manager_hidden.load(Ordering::Acquire);
        let mut changed = Vec::new();
        {
            let sessions = self.sessions.lock().or_recover();
            cache.prune(&sessions);
            if sessions.is_empty() {
                return false;
            }
            if hidden {
                return true;
            }
            for (&id, session) in sessions.iter() {
                if let Some(bridge) = &session.bridge
                    && cache.changed(id, bridge.traffic_counters())
                {
                    changed.push((id, bridge.clone()));
                }
            }
        }
        if !changed.is_empty() {
            let batch: Vec<_> = changed
                .into_iter()
                .map(|(profile_id, bridge)| Sample {
                    profile_id,
                    snapshot: bridge.snapshot(),
                    tick,
                })
                .collect();
            if !self.manager_hidden.load(Ordering::Acquire)
                && app.emit("proxy-traffic-batch", &batch).is_ok()
            {
                for sample in batch {
                    cache.record(sample.profile_id, &sample.snapshot);
                }
            }
        }
        true
    }

    pub(crate) fn start_telemetry(self: &Arc<Self>, app: AppHandle) {
        let owner = Arc::downgrade(self);
        let wake = self.telemetry_wake.clone();
        tauri::async_runtime::spawn(async move {
            let mut traffic = TrafficCache::default();
            let mut previous = None;
            let mut epoch = 0;
            let mut tick = 0u64;
            let mut last_gc = Instant::now();
            let mut last_check = last_gc;
            let mut notified = true;
            let mut settle = None;
            let maintenance = !win32_layout::background_test_mode();
            let mut idle_tabs = IdleScheduler::new(!maintenance);
            while let Some(state) = owner.upgrade() {
                tick = tick.wrapping_add(1);
                if !state.emit_traffic(&app, &mut traffic, tick) {
                    previous = None;
                    settle = None;
                    drop(state);
                    wake.notified().await;
                    notified = true;
                    continue;
                }
                let visibility = state.visibility_epoch.load(Ordering::Acquire);
                if visibility != epoch {
                    previous = None;
                    epoch = visibility;
                }
                let hidden = state.manager_hidden.load(Ordering::Acquire);
                let (hibernate, gc, idle_minutes) = {
                    let lib = state.library.read().or_recover();
                    (
                        maintenance && lib.prefs.auto_hibernate_enabled,
                        maintenance && lib.prefs.browser_performance_mode != "balanced",
                        lib.prefs
                            .auto_freeze_idle_tabs
                            .then_some(lib.prefs.auto_freeze_idle_mins),
                    )
                };
                // Idle traffic ticks are cheap atomic reads, never a reason to scan
                // the process table. Coalesce launch bursts into one settled sample.
                // The open memory monitor independently requests live readings.
                let sample = if hidden {
                    settle = None;
                    false
                } else if notified {
                    settle = Some(Instant::now() + Duration::from_secs(2));
                    previous.is_none()
                } else if settle.is_some_and(|at| Instant::now() >= at) {
                    settle = None;
                    true
                } else {
                    false
                };
                let check = hibernate && last_check.elapsed() >= HIBERNATE_INTERVAL;
                if sample || check {
                    if check {
                        last_check = Instant::now();
                    }
                    let sampler = state.clone();
                    if let Ok(mem) =
                        tokio::task::spawn_blocking(move || sampler.memory_snapshot(check)).await
                    {
                        if check && let Some(id) = state.hibernate_candidate(&mem) {
                            let owner = state.clone();
                            let handle = app.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                owner.hibernate_profile(Some(&handle), id, "auto-ram-guard")
                            })
                            .await;
                        }
                        if sample
                            && !state.manager_hidden.load(Ordering::Acquire)
                            && state.visibility_epoch.load(Ordering::Acquire) == visibility
                            && memory_changed(&mut previous, &mem)
                            && app.emit("memory-telemetry", &mem).is_ok()
                        {
                            previous = Some(mem);
                        }
                    }
                }
                if gc && last_gc.elapsed() >= GC_INTERVAL {
                    last_gc = Instant::now();
                    let owner = state.clone();
                    let _ =
                        tokio::task::spawn_blocking(move || owner.purge_background_tabs()).await;
                }
                // Notify retains a permit across the scan/await boundary. Hidden balanced
                // sessions without opt-in maintenance have no recurring timer at all.
                let mut delay = settle.map(|at| at.saturating_duration_since(Instant::now()));
                if !hidden && !traffic.0.is_empty() {
                    let active = traffic.0.values().any(|counters| counters.2 > 0);
                    let left = Duration::from_secs(if active { 1 } else { 5 });
                    delay = Some(delay.map_or(left, |d| d.min(left)));
                }
                if let Some(left) = idle_tabs.tick(&state, idle_minutes) {
                    delay = Some(delay.map_or(left, |d| d.min(left)));
                }
                if hibernate {
                    let left = HIBERNATE_INTERVAL.saturating_sub(last_check.elapsed());
                    delay = Some(delay.map_or(left, |d| d.min(left)));
                }
                if gc {
                    let left = GC_INTERVAL.saturating_sub(last_gc.elapsed());
                    delay = Some(delay.map_or(left, |d| d.min(left)));
                }
                drop(state);
                notified = if let Some(delay) = delay {
                    tokio::time::timeout(delay, wake.notified()).await.is_ok()
                } else {
                    wake.notified().await;
                    true
                };
            }
        });
    }

    fn hibernate_candidate(&self, mem: &MemoryTelemetrySnapshot) -> Option<u32> {
        let cutoff = {
            let lib = self.library.read().or_recover();
            let prefs = &lib.prefs;
            if !prefs.auto_hibernate_enabled
                || mem.system_used_percent < prefs.auto_hibernate_ram_percent
            {
                return None;
            }
            now().saturating_sub(u64::from(prefs.auto_hibernate_idle_mins) * 60)
        };
        let sessions = self.sessions.lock().or_recover();
        mem.profiles
            .iter()
            .filter(|p| {
                sessions
                    .get(&p.profile_id)
                    .is_some_and(|s| s.pid == p.root_pid && s.started_at <= cutoff)
            })
            .max_by_key(|p| p.private_bytes)
            .map(|p| p.profile_id)
    }

    // Only ask non-foreground browsers to purge V8/Blink caches. Working-set
    // trimming stays an explicit user action, never a periodic maintenance task.
    fn purge_background_tabs(&self) {
        // Headless-only sweeps need no process table. On missing foreground
        // information leave visible sessions alone.
        let foreground = std::cell::LazyCell::new(|| {
            memory::process_ancestry(win32_layout::foreground_window_pid())
        });
        let sessions: Vec<_> = self
            .sessions
            .lock()
            .or_recover()
            .values()
            .cloned()
            .collect();
        thread::scope(|scope| {
            for session in sessions {
                if let Some(port) = session.cdp_port
                    && (*session.launch_mode.lock().or_recover() != LaunchMode::Visible
                        || foreground
                            .as_ref()
                            .is_some_and(|tree| !tree.contains(&session.pid)))
                {
                    scope.spawn(move || {
                        if session.alive.load(Ordering::Acquire) {
                            let _ = cdp::purge_browser_memory(port, None);
                        }
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traffic_emits_only_deltas_and_prunes_closed_profiles() {
        let mut cache = TrafficCache::default();
        let mut snap = BridgeSnapshot::default();
        assert!(cache.changed(7, (0, 0, 0, 0)));
        cache.record(7, &snap);
        assert!(!cache.changed(7, (0, 0, 0, 0)));
        for change in [(1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)] {
            assert!(cache.changed(7, change));
        }
        snap.bytes_down = 35;
        cache.record(7, &snap);
        assert!(!cache.changed(7, (0, 35, 0, 0)));
        cache.prune(&BTreeMap::new());
        assert!(cache.0.is_empty());
        assert!(cache.changed(7, (0, 35, 0, 0)));
    }

    #[test]
    fn memory_dedup_ignores_only_the_clock() {
        let mut sample = MemoryTelemetrySnapshot::default();
        sample.profiles.push(memory::ProfileMemoryStats::default());
        let mut previous = None;
        assert!(memory_changed(&mut previous, &sample));
        previous = Some(sample.clone());
        sample.sampled_at += 10;
        assert!(!memory_changed(&mut previous, &sample));
        sample.profiles[0].private_working_set_bytes += 1;
        assert!(memory_changed(&mut previous, &sample));
        previous = Some(sample.clone());
        sample.system_avail_bytes += 1;
        assert!(memory_changed(&mut previous, &sample));
    }
}
