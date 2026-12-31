//! One immutable observation per manager. Never retain process handles, paths
//! or command lines. Explicit actions always have a fresh-sample option.
use super::{
    breakdown::{self, MemoryBreakdown},
    os::MemoryTelemetrySnapshot,
};
use crate::core::RecoverLock;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_millis(400);

struct Entry {
    sampled: Instant,
    details: bool,
    report: Arc<MemoryBreakdown>,
}

impl Entry {
    fn matches(&self, roots: &[(u32, u32)], details: bool) -> bool {
        let snapshot = &self.report.snapshot;
        (!details || self.details)
            && self.sampled.elapsed() < TTL
            && snapshot.profiles.len() == roots.len()
            && snapshot
                .profiles
                .iter()
                .zip(roots)
                .all(|(p, root)| (p.profile_id, p.root_pid) == *root)
    }
}

#[derive(Default)]
pub(crate) struct MemoryCache(Mutex<Option<Entry>>);

impl MemoryCache {
    pub(crate) fn snapshot(
        &self,
        roots: &[(u32, u32)],
        force_refresh: bool,
    ) -> MemoryTelemetrySnapshot {
        self.read(roots, false, force_refresh).snapshot.clone()
    }

    pub(crate) fn breakdown(
        &self,
        roots: &[(u32, u32)],
        force_refresh: bool,
    ) -> Arc<MemoryBreakdown> {
        self.read(roots, true, force_refresh)
    }

    fn read(
        &self,
        roots: &[(u32, u32)],
        details: bool,
        force_refresh: bool,
    ) -> Arc<MemoryBreakdown> {
        // Only blocking workers enter here. Hold this private lock through
        // collection so followers share the same PID walk and counters.
        let mut slot = self.0.lock().or_recover();
        if !force_refresh
            && let Some(entry) = slot.as_ref()
            && entry.matches(roots, details)
        {
            return entry.report.clone();
        }
        // Upgrading a summary requires fresh membership. Never inspect a
        // command line based on a PID from a previous process table.
        let report = Arc::new(breakdown::sample(roots, details));
        let snapshot = &report.snapshot;
        let complete = snapshot.manager_process_count > 0
            && snapshot.profiles.iter().all(|p| p.process_count > 0);
        *slot = complete.then(|| Entry {
            sampled: Instant::now(),
            details,
            report: report.clone(),
        });
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Barrier, thread};

    #[test]
    fn parallel_detail_reads_share_the_same_observation() {
        let cache = MemoryCache::default();
        let start = Barrier::new(4);
        thread::scope(|scope| {
            let workers: Vec<_> = (0..3)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        cache.breakdown(&[], false)
                    })
                })
                .collect();
            start.wait();
            let first = cache.breakdown(&[], false);
            for worker in workers {
                assert!(worker.join().is_ok_and(|other| Arc::ptr_eq(&first, &other)));
            }
        });
    }

    #[test]
    fn summary_upgrade_scope_expiry_and_bypass() {
        let cache = MemoryCache::default();
        let brief = cache.read(&[], false, false);
        assert!(brief.processes.is_empty());
        let full = cache.breakdown(&[], false);
        assert!(!full.processes.is_empty());
        assert!(Arc::ptr_eq(&full, &cache.read(&[], false, false)));
        let fresh = cache.breakdown(&[], true);
        assert!(!Arc::ptr_eq(&fresh, &full));
        if let Some(entry) = cache.0.lock().or_recover().as_mut() {
            entry.sampled -= TTL;
        }
        let expired = cache.breakdown(&[], false);
        assert!(!Arc::ptr_eq(&expired, &fresh));
        let pid = std::process::id();
        assert_eq!(cache.snapshot(&[(1, pid)], false).profiles[0].root_pid, pid);
        assert_eq!(cache.snapshot(&[(2, pid)], false).profiles[0].profile_id, 2);
        assert_eq!(cache.snapshot(&[(2, 0)], false).profiles[0].root_pid, 0);
        assert!(cache.0.lock().or_recover().is_none());
        assert!(cache.snapshot(&[], false).profiles.is_empty());
    }
}
