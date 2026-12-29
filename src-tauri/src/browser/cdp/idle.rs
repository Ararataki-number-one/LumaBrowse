//! Session-local background tab history. Never store URLs, titles, media or form data here.
pub(crate) mod page;
use super::CdpTarget;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// A document reload or even a short visit between two sweeps invalidates the idle interval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    loader: String,
    visibility_changes: u64,
    hidden_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Observation {
    Visible,
    Busy,
    Hidden(Stamp),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FreezeState {
    Watching,
    Unconfirmed,
    Frozen,
}

struct Record {
    stamp: Stamp,
    last_active: Instant,
    state: FreezeState,
}

#[derive(Default)]
pub(crate) struct History {
    records: HashMap<String, Record>,
    last_primary: Option<String>,
    first_listed: Option<String>,
    takeover_revision: u64,
}

impl History {
    /// A settings or ownership change cancels pending timers. A frozen tab stays
    /// marked until a real activation, navigation, closure or session exit.
    pub(crate) fn reset(&mut self) {
        self.records
            .retain(|_, record| record.state != FreezeState::Watching);
        if self.records.is_empty() {
            self.records = HashMap::new();
        }
    }

    pub(crate) fn forget(&mut self, id: &str) {
        self.records.remove(id);
    }

    pub(crate) fn on_change(
        &mut self,
        previous: &HashMap<&String, &CdpTarget>,
        current: &[CdpTarget],
    ) {
        if self
            .last_primary
            .as_ref()
            .is_some_and(|id| !current.iter().any(|tab| tab.id == *id))
        {
            self.last_primary = None;
        }
        if self.records.is_empty() {
            return;
        }
        let unchanged: HashSet<_> = current
            .iter()
            .filter(|tab| {
                previous.get(&tab.id).is_some_and(|old| {
                    old.url == tab.url && old.title == tab.title && old.ws_url == tab.ws_url
                })
            })
            .map(|tab| tab.id.as_str())
            .collect();
        self.records.retain(|id, _| unchanged.contains(id.as_str()));
    }

    /// CDP often lists the newest background tab first. Use this as an initial
    /// precaution and reactivation hint until visibility identifies the primary.
    pub(crate) fn begin(&mut self, primary: &str, revision: u64) -> bool {
        if self.takeover_revision != revision {
            self.reset();
            self.takeover_revision = revision;
        }
        let changed = self.first_listed.as_deref() != Some(primary);
        if changed {
            self.first_listed = Some(primary.to_owned());
        }
        if self.last_primary.is_none() {
            self.last_primary = Some(primary.to_owned());
        }
        changed
    }

    pub(crate) fn activated(&mut self, id: &str) {
        self.forget(id);
        if self.last_primary.as_deref() != Some(id) {
            self.last_primary = Some(id.to_owned());
        }
    }

    pub(crate) fn may_be_frozen(&self, id: &str) -> bool {
        self.records
            .get(id)
            .is_some_and(|record| record.state != FreezeState::Watching)
    }

    pub(crate) fn observe_hidden(
        &mut self,
        id: &str,
        stamp: &Stamp,
        now: Instant,
        idle: Duration,
    ) -> bool {
        // Preserve the most recently confirmed active page even during occlusion.
        if self.last_primary.as_deref() == Some(id) {
            if !self.may_be_frozen(id) {
                self.forget(id);
            }
            return false;
        }
        if let Some(record) = self.records.get(id)
            && record.stamp == *stamp
        {
            return record.state == FreezeState::Watching
                && now.saturating_duration_since(record.last_active) >= idle;
        }
        self.records.insert(
            id.to_owned(),
            Record {
                stamp: stamp.clone(),
                last_active: now,
                state: FreezeState::Watching,
            },
        );
        false
    }

    /// Only a short, nonblocking socket write is allowed inside this gate. If the
    /// reply is lost, conservatively avoid sending the same freeze twice.
    pub(crate) fn submit(
        &mut self,
        id: &str,
        expected: &Stamp,
        send: impl FnOnce() -> bool,
    ) -> bool {
        if self.last_primary.as_deref() == Some(id) {
            return false;
        }
        let Some(record) = self.records.get_mut(id) else {
            return false;
        };
        if record.state != FreezeState::Watching || record.stamp != *expected || !send() {
            return false;
        }
        record.state = FreezeState::Unconfirmed;
        true
    }

    pub(crate) fn resolve(&mut self, id: &str, expected: &Stamp, result: FreezeState) {
        if let Some(record) = self.records.get_mut(id)
            && record.stamp == *expected
            && record.state == FreezeState::Unconfirmed
        {
            record.state = result;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(loader: &str, visibility_changes: u64) -> Stamp {
        Stamp {
            loader: loader.into(),
            visibility_changes,
            hidden_at: 0,
        }
    }

    #[test]
    fn continuous_hidden_time_only_and_one_command_until_reactivation() {
        let t = Instant::now();
        let delay = Duration::from_secs(60);
        let mut h = History::default();
        let a = stamp("a", 1);
        let b = stamp("a", 3);
        let c = stamp("b", 3);
        assert!(!h.observe_hidden("tab", &a, t, delay));
        assert!(!h.observe_hidden("tab", &a, t + delay - Duration::from_millis(1), delay));
        // Activation and a same-URL reload both invalidate the observation.
        assert!(!h.observe_hidden("tab", &b, t + delay, delay));
        assert!(!h.observe_hidden("tab", &c, t + delay * 2, delay));
        assert!(h.observe_hidden("tab", &c, t + delay * 3, delay));
        assert!(!h.submit("tab", &b, || panic!("stale document")));
        assert!(!h.submit("tab", &c, || false));
        assert!(h.submit("tab", &c, || true));
        h.resolve("tab", &c, FreezeState::Frozen);
        h.reset();
        assert!(!h.observe_hidden("tab", &c, t + delay * 4, delay));
        assert!(!h.submit("tab", &c, || panic!("duplicate")));
        h.forget("tab");
        assert!(!h.observe_hidden("tab", &c, t + delay * 5, delay));
    }

    #[test]
    fn visible_primary_wins_over_reversed_two_tab_order() {
        let now = Instant::now();
        let delay = Duration::from_secs(60);
        let mut history = History::default();
        let stamp = stamp("doc", 1);
        history.begin("idle", 1);
        assert!(!history.observe_hidden("idle", &stamp, now, delay));
        history.activated("current");
        assert!(!history.begin("idle", 1));
        assert!(!history.observe_hidden("idle", &stamp, now, delay));
        assert!(history.observe_hidden("idle", &stamp, now + delay, delay));
        assert!(!history.observe_hidden("current", &stamp, now + delay, delay));
        history.activated("idle");
        assert!(!history.submit("idle", &stamp, || panic!("activated before send")));
    }

    #[test]
    fn protects_primary_and_only_retries_explicit_rejections() {
        let t = Instant::now();
        let delay = Duration::from_secs(60);
        let mut h = History::default();
        let a = stamp("a", 1);
        h.begin("primary", 0);
        assert!(!h.observe_hidden("primary", &a, t, delay));
        assert!(!h.observe_hidden("primary", &a, t + delay, delay));
        assert!(!h.observe_hidden("other", &a, t, delay));
        assert!(h.observe_hidden("other", &a, t + delay, delay));
        assert!(h.submit("other", &a, || true));
        h.resolve("other", &a, FreezeState::Watching);
        assert!(h.observe_hidden("other", &a, t + delay * 2, delay));
        assert!(h.submit("other", &a, || true));
        h.resolve("other", &a, FreezeState::Unconfirmed);
        assert!(!h.observe_hidden("other", &a, t + delay * 3, delay));
        assert!(!h.submit("other", &a, || panic!(
            "unknown outcome must not be repeated"
        )));
        h.forget("other");
        h.resolve("other", &a, FreezeState::Frozen);
        assert!(!h.may_be_frozen("other"));
    }

    #[test]
    fn takeover_and_changes_cancel_pending_work_and_prune_closed_tabs() {
        let t = Instant::now();
        let delay = Duration::from_secs(60);
        let mut h = History::default();
        assert!(h.begin("main", 1));
        assert!(!h.begin("main", 1));
        let a = stamp("a", 1);
        assert!(!h.observe_hidden("tab", &a, t, delay));
        assert!(!h.begin("main", 2));
        assert!(!h.observe_hidden("tab", &a, t + delay, delay));
        let old = ["tab", "closed", "changed"].map(|id| CdpTarget {
            id: id.into(),
            title: "old".into(),
            url: "https://a.test/".into(),
            ws_url: String::new(),
        });
        for target in &old {
            h.observe_hidden(&target.id, &a, t, delay);
        }
        let current = [
            old[0].clone(),
            CdpTarget {
                title: "new".into(),
                ..old[2].clone()
            },
        ];
        h.on_change(&old.iter().map(|tab| (&tab.id, tab)).collect(), &current);
        assert_eq!(h.records.len(), 1);
        assert!(h.records.contains_key("tab"));
        h.forget("tab");
        assert!(!h.submit("tab", &a, || panic!("closed tab")));
    }
}
