//! Process-tree memory telemetry and explicit Windows memory controls.
//! Ordinary samples use a lightweight PID topology when available. Details
//! are collected only on demand. Trimming remains an explicit user action.
mod breakdown;
mod cache;
mod native;
mod os;
mod topology;

pub use breakdown::{MemoryBreakdown, ProcessUsage, sample_process_breakdown};
pub(crate) use cache::MemoryCache;

pub use os::{MemoryTelemetrySnapshot, ProfileMemoryStats};
use os::{OwnedHandle, snapshot_children_matching};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::size_of;
use windows::Win32::System::{
    ProcessStatus::K32EmptyWorkingSet,
    Threading::{
        OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
        ProcessPowerThrottling, SetProcessInformation,
    },
};

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryTrimReport {
    pub trimmed_processes: usize,
    pub cdp_purged_targets: usize,
    pub eco_qos_processes: usize,
    pub before_working_set_bytes: u64,
    pub after_working_set_bytes: u64,
    pub reclaimed_working_set_bytes: u64,
    pub before_private_bytes: u64,
    pub after_private_bytes: u64,
    pub reclaimed_private_bytes: u64,
}

fn collect_tree_pids(
    root_pid: u32,
    existing: &HashSet<u32>,
    children: &HashMap<u32, Vec<u32>>,
    stop_boundaries: &HashSet<u32>,
) -> Vec<u32> {
    if root_pid == 0 || !existing.contains(&root_pid) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(16);
    let mut visited = HashSet::with_capacity(16);
    let mut queue = VecDeque::with_capacity(16);
    visited.insert(root_pid);
    queue.push_back(root_pid);
    while let Some(pid) = queue.pop_front() {
        out.push(pid);
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if stop_boundaries.contains(&kid) {
                    continue;
                }
                if visited.insert(kid) {
                    queue.push_back(kid);
                }
            }
        }
    }
    out
}

/// One system snapshot, one memory query per reachable PID, no command lines.
pub fn sample_memory_telemetry(profile_roots: &[(u32, u32)]) -> MemoryTelemetrySnapshot {
    breakdown::sample(profile_roots, false).snapshot
}

fn empty_pid_working_set(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: Opens process with minimal quota/query rights to hint Windows to trim stale working
    // set pages, then always closes the handle.
    unsafe {
        let Ok(handle) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
            false,
            pid,
        ) else {
            return false;
        };
        let handle = OwnedHandle(handle);
        K32EmptyWorkingSet(handle.0).as_bool()
    }
}

fn apply_pid_eco_qos(pid: u32, enable_eco: bool) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: Passes properly sized `PROCESS_POWER_THROTTLING_STATE` struct to Win32
    // `SetProcessInformation` and always closes the process handle.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else {
            return false;
        };
        let handle = OwnedHandle(handle);
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable_eco {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        SetProcessInformation(
            handle.0,
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok()
    }
}

/// Applies or clears Windows 11 Efficiency Mode (EcoQoS) across a browser process tree so
/// background/headless/stealth windows yield CPU P-cores to the active foreground window.
pub fn set_process_tree_eco_qos(root_pid: u32, enable_eco: bool) -> usize {
    let Some(browser) = crate::browser::win32_layout::BoundBrowser::active(root_pid) else {
        return 0;
    };
    let mut updated = 0usize;
    topology::Topology::snapshot().visit(root_pid, &HashSet::new(), |pid| {
        if browser.running() && apply_pid_eco_qos(pid, enable_eco) {
            updated += 1;
        }
    });
    updated
}

/// One fresh snapshot per maintenance sweep, regardless of the window count.
pub(crate) fn process_ancestry(pid: u32) -> Option<HashSet<u32>> {
    (pid != 0).then(|| topology::Topology::snapshot().ancestry(pid))?
}

/// Returns true if `target_pid` is `root_pid` or any descendant of `root_pid`.
pub fn pid_in_process_tree(root_pid: u32, target_pid: u32) -> bool {
    root_pid != 0
        && (root_pid == target_pid
            || process_ancestry(target_pid).is_some_and(|tree| tree.contains(&root_pid)))
}

/// Only the manager and WebView2 descendants may be trimmed. A Chromium
/// profile is also a child of the manager, including during launch/teardown.
pub fn trim_manager_working_set() -> usize {
    trim_manager_if(|| true)
}

pub(crate) fn trim_manager_if(allowed: impl Fn() -> bool) -> usize {
    if !allowed() {
        return 0;
    }
    let (existing, children) = snapshot_children_matching(|entry| {
        let name = &entry.szExeFile;
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        entry.th32ProcessID == std::process::id()
            || String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("msedgewebview2.exe")
    });
    collect_tree_pids(std::process::id(), &existing, &children, &HashSet::new())
        .into_iter()
        .take_while(|_| allowed())
        .filter(|&pid| empty_pid_working_set(pid))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HANDLE;

    #[test]
    fn cancelled_trim_and_unbound_qos_do_not_mutate_processes() {
        assert_eq!(trim_manager_if(|| false), 0);
        assert_eq!(set_process_tree_eco_qos(0, true), 0);
    }

    #[test]
    fn tree_walk_excludes_boundaries_and_handles_cycles() {
        let existing: HashSet<u32> = [1, 2, 3, 4, 5, 6].into_iter().collect();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        children.insert(1, vec![2, 3]);
        children.insert(2, vec![4, 1]); // cycle back to 1
        children.insert(3, vec![5, 6]); // 3 is a browser root boundary

        let stops: HashSet<u32> = [3].into_iter().collect();
        let mgr = collect_tree_pids(1, &existing, &children, &stops);
        assert_eq!(mgr, vec![1, 2, 4]);

        let browser = collect_tree_pids(3, &existing, &children, &HashSet::new());
        assert_eq!(browser, vec![3, 5, 6]);

        let missing = collect_tree_pids(999_999, &existing, &children, &HashSet::new());
        assert!(missing.is_empty());
    }

    #[test]
    fn owned_handle_releases_exclusive_access_on_early_return() -> std::io::Result<()> {
        use std::fs::OpenOptions;
        use std::os::windows::{fs::OpenOptionsExt, io::IntoRawHandle};
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&path)?;
        let fail = move || -> std::io::Result<()> {
            let _handle = OwnedHandle(HANDLE(file.into_raw_handle()));
            Err(std::io::Error::other("test early return"))
        };
        assert!(fail().is_err());
        std::fs::remove_file(path)?;
        let sample = sample_memory_telemetry(&[(12, std::process::id())]);
        assert!(sample.profiles[0].process_count >= 1);
        assert_eq!(
            sample.profiles[0].private_bytes,
            sample.manager_private_bytes
        );
        Ok(())
    }

    #[test]
    fn samples_self_and_handles_invalid_pids_safely() {
        let snap = sample_memory_telemetry(&[(999, 0), (1000, u32::MAX - 1)]);
        assert!(snap.system_total_bytes > 0);
        assert!(snap.system_used_percent <= 100);
        assert!(snap.manager_process_count >= 1);
        assert!(snap.manager_working_set_bytes > 0);
        assert!(snap.manager_private_working_set_bytes > 0);
        assert!(snap.manager_private_working_set_bytes <= snap.manager_working_set_bytes);
        assert_eq!(snap.profiles.len(), 2);
        assert_eq!(snap.profiles[0].process_count, 0);
        assert_eq!(snap.profiles[1].process_count, 0);
    }
}
