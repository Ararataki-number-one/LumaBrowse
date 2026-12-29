//! Session-local background tab history. Never store URLs, titles, media or form data here.
pub(crate) mod page;
mod types;

use super::targets::CdpTarget;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
pub(crate) use types::{FreezeState, Observation, Stamp};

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
mod tests;
