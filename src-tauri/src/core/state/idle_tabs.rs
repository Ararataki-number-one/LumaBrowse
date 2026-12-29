//! Opt-in tab freezing, separate from whole-profile hibernation and manual memory trimming.
use super::{AppState, LiveBrowser};
use crate::browser::cdp::{
    self,
    idle::{
        Observation, Stamp,
        page::{self, Page},
    },
};
use crate::core::{RecoverLock, model::Preferences};
use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Policy {
    minutes: u16,
    interval: Duration,
    idle: Duration,
}

impl Policy {
    fn new(minutes: Option<u16>, background: bool, explicit_test: bool) -> Option<Self> {
        if background && !explicit_test {
            return None;
        }
        let minutes = minutes?.clamp(1, 120);
        Some(Self {
            minutes,
            interval: Duration::from_secs(if background { 1 } else { 60 }),
            idle: Duration::from_secs(u64::from(minutes) * if background { 3 } else { 60 }),
        })
    }

    fn enabled(self, prefs: &Preferences) -> bool {
        prefs.auto_freeze_idle_tabs && prefs.auto_freeze_idle_mins.clamp(1, 120) == self.minutes
    }
}

/// At most one bounded sweep can be in progress. Browser timeouts must never
/// stall IPC, traffic sampling or a user's preference change.
pub(super) struct IdleScheduler {
    background: bool,
    explicit_test: bool,
    last: Option<(Policy, Instant)>,
    worker: Option<tokio::task::JoinHandle<()>>,
}

impl IdleScheduler {
    pub(super) fn new(background: bool) -> Self {
        Self {
            background,
            explicit_test: background
                && std::env::var_os("LUMA_TEST_AUTO_FREEZE").is_some_and(|v| v == "1"),
            last: None,
            worker: None,
        }
    }

    pub(super) fn tick(&mut self, state: &Arc<AppState>, minutes: Option<u16>) -> Option<Duration> {
        let Some(policy) = Policy::new(minutes, self.background, self.explicit_test) else {
            self.last = None;
            return None;
        };
        if let Some((previous, since)) = self.last
            && previous == policy
            && let Some(remaining) = policy.interval.checked_sub(since.elapsed())
        {
            return Some(remaining);
        }
        self.last = Some((policy, Instant::now()));
        if self
            .worker
            .as_ref()
            .is_none_or(|worker| worker.is_finished())
        {
            let owner = Arc::downgrade(state);
            let sessions = state.session_snapshot();
            self.worker = Some(tokio::task::spawn_blocking(move || {
                for session in sessions {
                    let Some(state) = owner.upgrade() else { break };
                    if !policy.enabled(&state.library.read().or_recover().prefs) {
                        break;
                    }
                    if let Some(port) = session.cdp_port {
                        state.check_idle_profile(&session, port, policy);
                    }
                }
            }));
        }
        Some(policy.interval)
    }
}

impl AppState {
    pub(crate) fn reset_idle_tab_timers(&self) {
        for history in self.idle_tabs.lock().or_recover().values_mut() {
            history.reset();
        }
    }

    pub(crate) fn tab_activated(&self, session: &LiveBrowser, id: &str) {
        let frozen = {
            let mut sessions = self.idle_tabs.lock().or_recover();
            let Some(history) = sessions.get_mut(&(session.profile_id, session.pid)) else {
                return;
            };
            let frozen = history.may_be_frozen(id);
            history.activated(id);
            frozen
        };
        if frozen && let Some(port) = session.cdp_port {
            let tab = session
                .tabs
                .lock()
                .or_recover()
                .iter()
                .find(|t| t.id == id)
                .cloned();
            if let Some(tab) = tab
                && session.alive.load(Ordering::Acquire)
            {
                // Chromium normally thaws on activation. Explicitly release our own
                // lifecycle request too, without executing code on a suspended page.
                let _ = page::resume(port, &tab);
            }
        }
    }

    fn check_idle_profile(&self, session: &LiveBrowser, port: u16, policy: Policy) {
        let key = (session.profile_id, session.pid);
        let reset = || {
            if let Some(history) = self.idle_tabs.lock().or_recover().get_mut(&key) {
                history.reset();
            }
        };
        let permitted = || {
            if !session.alive.load(Ordering::Acquire)
                || !policy.enabled(&self.library.read().or_recover().prefs)
            {
                return None;
            }
            self.ai_activity
                .while_unattended(session.profile_id, |revision| revision)
        };
        let Some(revision) = permitted() else {
            return reset();
        };
        if session.tabs.lock().or_recover().len() < 2 {
            return reset();
        }
        let Ok(mut tabs) = cdp::list_page_targets_with_timeout(port, Duration::from_millis(300))
        else {
            return reset();
        };
        // Compare with the live watcher as well. A recycled port or a closing
        // session must not let the sweep operate on a different browser.
        {
            let live = session.tabs.lock().or_recover();
            let known: HashMap<_, _> = live.iter().map(|tab| (&tab.id, tab)).collect();
            tabs.retain(|tab| {
                known.get(&tab.id).is_some_and(|old| {
                    old.url == tab.url && old.title == tab.title && old.ws_url == tab.ws_url
                })
            });
        }
        tabs.retain(page::ordinary);
        if tabs.len() < 2 {
            return reset();
        }
        let primary_changed = {
            let mut sessions = self.idle_tabs.lock().or_recover();
            if !session.alive.load(Ordering::Acquire) {
                return;
            }
            sessions
                .entry(key)
                .or_default()
                .begin(&tabs[0].id, revision)
        };
        let mut candidates = Vec::new();
        let mut visible = None;
        let deadline = Instant::now() + Duration::from_secs(2);
        for (index, tab) in tabs.iter().enumerate() {
            if permitted() != Some(revision) {
                return reset();
            }
            if Instant::now() >= deadline {
                break;
            }
            let frozen = self
                .idle_tabs
                .lock()
                .or_recover()
                .get(&key)
                .is_some_and(|h| h.may_be_frozen(&tab.id));
            // Don't wait on a frozen renderer every minute. A changed primary
            // is a reason to probe once, never a reason to freeze another tab.
            if frozen && !(index == 0 && primary_changed) {
                continue;
            }
            let mut page = Page::open(port, tab).ok();
            let observation = page.as_mut().and_then(|p| p.inspect().ok());
            let mut sessions = self.idle_tabs.lock().or_recover();
            let Some(history) = sessions.get_mut(&key) else {
                return;
            };
            match observation {
                Some(Observation::Visible) => {
                    if visible.is_none() {
                        visible = page;
                        history.activated(&tab.id);
                    } else {
                        history.forget(&tab.id);
                    }
                }
                Some(Observation::Hidden(stamp)) => {
                    if history.observe_hidden(&tab.id, &stamp, Instant::now(), policy.idle)
                        && candidates.len() < 16
                        && let Some(page) = page
                    {
                        candidates.push((&tab.id, stamp, page));
                    }
                }
                Some(Observation::Busy) => history.forget(&tab.id),
                None if !frozen => history.forget(&tab.id),
                None => {}
            }
        }
        // A minimized or occluded window may report every page hidden. Without
        // a confirmed visible peer we can't distinguish its current tab.
        let Some(mut visible) = visible else {
            return reset();
        };
        for (id, stamp, mut page) in candidates {
            if Instant::now() >= deadline || permitted() != Some(revision) {
                break;
            }
            if !matches!(visible.inspect(), Ok(Observation::Visible)) {
                return reset();
            }
            if !page.prepare(&stamp) {
                if let Some(history) = self.idle_tabs.lock().or_recover().get_mut(&key) {
                    history.forget(id);
                }
                continue;
            }
            if self.submit_freeze(session, policy, revision, id, &stamp, &mut page) {
                let reply = page.confirm();
                if let Some(history) = self.idle_tabs.lock().or_recover().get_mut(&key) {
                    history.resolve(id, &stamp, reply);
                }
            }
        }
    }

    fn submit_freeze(
        &self,
        session: &LiveBrowser,
        policy: Policy,
        revision: u64,
        id: &str,
        stamp: &Stamp,
        page: &mut Page,
    ) -> bool {
        // Keep the settings check, target reservation and final takeover check
        // atomic with the nonblocking send. Never wait for CDP under these locks.
        let library = self.library.read().or_recover();
        if !policy.enabled(&library.prefs) {
            return false;
        }
        let mut sessions = self.idle_tabs.lock().or_recover();
        let Some(history) = sessions.get_mut(&(session.profile_id, session.pid)) else {
            return false;
        };
        self.ai_activity
            .while_unattended(session.profile_id, |current| {
                current == revision
                    && session.alive.load(Ordering::Acquire)
                    && history.submit(id, stamp, || page.submit())
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::ai_activity::AiActivityTracker;
    use serde_json::json;

    #[test]
    fn old_preferences_are_opt_out_and_saved_limits_are_normalized() -> crate::core::Result<()> {
        let mut old: Preferences = serde_json::from_value(json!({}))?;
        assert!(!old.auto_freeze_idle_tabs);
        assert_eq!(old.auto_freeze_idle_mins, 10);
        old.auto_freeze_idle_tabs = true;
        for (input, expected) in [(0, 1), (2, 2), (999, 120)] {
            old.auto_freeze_idle_mins = input;
            old.check()?;
            let public = old.masked();
            assert_eq!(public["autoFreezeIdleTabs"], true);
            assert_eq!(public["autoFreezeIdleMins"], expected);
            let restored: Preferences = serde_json::from_value(public)?;
            assert!(restored.auto_freeze_idle_tabs);
            assert_eq!(restored.auto_freeze_idle_mins, expected);
        }
        Ok(())
    }

    #[test]
    fn disabled_and_ordinary_test_runs_have_no_timer() -> crate::core::Result<()> {
        assert_eq!(Policy::new(None, false, false), None);
        assert_eq!(Policy::new(None, true, true), None);
        assert_eq!(Policy::new(Some(1), true, false), None);
        let live = Policy::new(Some(10), false, true).ok_or("missing live policy")?;
        assert_eq!(live.interval, Duration::from_secs(60));
        assert_eq!(live.idle, Duration::from_secs(600));
        let test = Policy::new(Some(1), true, true).ok_or("missing test policy")?;
        assert_eq!(test.interval, Duration::from_secs(1));
        assert_eq!(test.idle, Duration::from_secs(3));
        Ok(())
    }

    #[test]
    fn takeover_cancels_an_in_flight_check_even_after_release() {
        let ai = AiActivityTracker::default();
        ai.start_profile(1);
        let old = ai.while_unattended(1, |revision| revision);
        ai.set_takeover(1, true, None, None);
        assert!(ai.while_unattended(1, |_| panic!("takeover")).is_none());
        ai.set_takeover(1, false, None, None);
        for _ in 0..48 {
            ai.action(1, "system", "test", 0, true);
        }
        let new = ai.while_unattended(1, |revision| revision);
        assert!(new.is_some() && new != old);
        ai.clear_profile(1);
        assert!(ai.while_unattended(1, |_| panic!("closed")).is_none());
    }
}
