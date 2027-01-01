//! Deadline-based collection for unattended CDP sessions. The telemetry loop
//! owns one worker, independent of the opt-in tab freeze and manual trimming.
#[cfg(test)]
mod tests;
use super::{AppState, LiveBrowser};
use crate::browser::{
    ai_activity::AiActivityTracker,
    cdp::{
        CdpTarget,
        idle::page::{self, Page},
    },
    engines::LaunchMode,
    memory, win32_layout,
};
use crate::core::{RecoverLock, model::Preferences};
use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

pub(super) fn cooldown(prefs: &Preferences) -> Option<Duration> {
    (prefs.browser_performance_mode != "balanced")
        .then(|| Duration::from_secs(u64::from(prefs.auto_freeze_idle_mins.clamp(1, 120)) * 60))
}

#[derive(Default)]
pub(super) struct Reclaimer {
    next: Option<Instant>,
    worker: Option<tokio::task::JoinHandle<()>>,
}

fn plan(
    activity: &AiActivityTracker,
    sessions: impl Iterator<Item = Arc<LiveBrowser>>,
    now: Instant,
    interval: Duration,
) -> (Option<Duration>, Vec<Arc<LiveBrowser>>) {
    let mut due = Vec::new();
    let delay = sessions
        .filter(|s| s.cdp_port.is_some() && s.alive.load(Ordering::Acquire))
        .filter_map(|session| {
            let left = activity.remaining(session.profile_id, now, interval)?;
            if left.is_zero() {
                due.push(session);
                Some(interval)
            } else {
                Some(left)
            }
        })
        .min();
    (delay, due)
}

impl Reclaimer {
    // A second window may come due while the first is waiting on CDP.
    // Recalculate its deadline on completion without an extra polling timer
    // or a telemetry notification that would also trigger a memory sample.
    pub(super) async fn finished(&mut self) {
        let Some(worker) = &mut self.worker else {
            return std::future::pending().await;
        };
        let _ = worker.await;
        self.worker = None;
        self.next = None;
    }

    pub(super) fn tick(
        &mut self,
        state: &Arc<AppState>,
        interval: Option<Duration>,
        changed: bool,
    ) -> Option<Duration> {
        if self.worker.is_some() {
            return None;
        }
        let Some(interval) = interval else {
            self.next = None;
            return None;
        };
        let now = Instant::now();
        if !changed
            && let Some(next) = self.next
            && next > now
        {
            return Some(next - now);
        }
        let (delay, due) = plan(
            &state.ai_activity,
            state.session_snapshot().into_iter(),
            now,
            interval,
        );
        self.next = delay.map(|d| now + d);
        if !due.is_empty() {
            let owner = Arc::downgrade(state);
            self.worker = Some(tokio::task::spawn_blocking(move || {
                let mut foreground = None;
                for session in due {
                    let Some(state) = owner.upgrade() else { break };
                    if cooldown(&state.library.read().or_recover().prefs) != Some(interval) {
                        break;
                    }
                    state.reclaim(&session, interval, &mut foreground);
                }
            }));
            return None;
        }
        delay
    }
}

// Reuse the process tree while the foreground owner stays the same.
// Unknown ownership always exempts a visible window.
struct Foreground {
    pid: u32,
    ancestry: Option<std::collections::HashSet<u32>>,
}

fn background(session: &LiveBrowser, foreground: &mut Option<Foreground>) -> bool {
    if *session.launch_mode.lock().or_recover() != LaunchMode::Visible {
        return true;
    }
    let pid = win32_layout::foreground_window_pid();
    if foreground.as_ref().is_none_or(|old| old.pid != pid) {
        *foreground = Some(Foreground {
            pid,
            ancestry: memory::process_ancestry(pid),
        });
    }
    foreground
        .as_ref()
        .and_then(|f| f.ancestry.as_ref())
        .is_some_and(|tree| !tree.contains(&session.pid))
}

pub(super) fn is_background(session: &LiveBrowser) -> bool {
    background(session, &mut None)
}

// Rotate through large sessions without cloning all their URLs or keeping
// a queue of targets alive between sweeps.
fn batch(tabs: &[CdpTarget], round: usize) -> Vec<CdpTarget> {
    const LIMIT: usize = 4;
    if tabs.is_empty() {
        return Vec::new();
    }
    let offset = round.wrapping_mul(LIMIT) % tabs.len();
    tabs[offset..]
        .iter()
        .chain(&tabs[..offset])
        .filter(|tab| page::ordinary(tab))
        .take(LIMIT)
        .cloned()
        .collect()
}

impl AppState {
    fn reclaim(
        &self,
        session: &LiveBrowser,
        interval: Duration,
        foreground: &mut Option<Foreground>,
    ) {
        let Some(port) = session.cdp_port else { return };
        let id = session.profile_id;
        if !session.alive.load(Ordering::Acquire) {
            return;
        }
        let Some((revision, round)) = self.ai_activity.claim_reclaim(id, Instant::now(), interval)
        else {
            return;
        };
        if !background(session, foreground) {
            return;
        }
        // The watcher already supplies the verified page endpoints. Never
        // discover a different browser on a recycled port during a sweep.
        let tabs = {
            let known = session.tabs.lock().or_recover();
            batch(&known, round)
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        for tab in tabs {
            if Instant::now() >= deadline
                || !session.alive.load(Ordering::Acquire)
                || self.ai_activity.while_unattended(id, |r| r) != Some(revision)
            {
                break;
            }
            if self
                .idle_tabs
                .lock()
                .or_recover()
                .get(&(id, session.pid))
                .is_some_and(|history| history.may_be_frozen(&tab.id))
            {
                continue;
            }
            let hidden_only = *session.launch_mode.lock().or_recover() == LaunchMode::Visible;
            let Ok(mut page) = Page::open(port, &tab) else {
                continue;
            };
            if !page.prepare_collection(hidden_only, interval) {
                continue;
            }
            if !background(session, foreground) {
                break;
            }
            let lib = self.library.read().or_recover();
            if cooldown(&lib.prefs) != Some(interval) {
                break;
            }
            let submitted = self
                .ai_activity
                .while_unattended(id, |current| {
                    current == revision
                        && session.alive.load(Ordering::Acquire)
                        && Instant::now() < deadline
                        && page.submit_collection()
                })
                .unwrap_or(false);
            drop(lib);
            if !submitted {
                break;
            }
            page.finish_collection();
        }
    }
}
