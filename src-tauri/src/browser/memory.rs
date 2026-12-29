//! Zero-external-dependency Win32 process-tree memory monitor.
//!
//! Uses a single `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` pass to map parent -> child PID
//! relationships, walks each running browser profile's full descendant tree (root + GPU + Network +
//! Renderer + Utility processes), and aggregates `PrivateUsage` & `WorkingSetSize` via
//! `K32GetProcessMemoryInfo` alongside system-wide RAM via `GlobalMemoryStatusEx`.
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::size_of;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{
            OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
            ProcessPowerThrottling, SetProcessInformation,
        },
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

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMemoryStats {
    pub profile_id: u32,
    pub root_pid: u32,
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub private_working_set_bytes: u64,
    pub process_count: u32,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryTelemetrySnapshot {
    pub sampled_at: u64,
    pub system_total_bytes: u64,
    pub system_avail_bytes: u64,
    pub system_used_percent: u8,
    pub manager_private_bytes: u64,
    pub manager_working_set_bytes: u64,
    pub manager_private_working_set_bytes: u64,
    pub manager_process_count: u32,
    pub total_browsers_private_bytes: u64,
    pub total_browsers_working_set_bytes: u64,
    pub total_browsers_private_working_set_bytes: u64,
    pub total_browser_processes: u32,
    pub profiles: Vec<ProfileMemoryStats>,
}

/// Win10 2004+ / Win11 `PROCESS_MEMORY_COUNTERS_EX2` layout providing `PrivateWorkingSetSize`
/// (the exact 1:1 metric displayed in Windows Task Manager's "Memory" column).
#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx2 {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
    private_working_set_size: usize,
    shared_commit_usage: u64,
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn query_system_memory() -> (u64, u64, u8) {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status.dwLength` matches `MEMORYSTATUSEX` size as required by Win32.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status).is_ok() };
    if !ok {
        return (0, 0, 0);
    }
    let pct = status.dwMemoryLoad.min(100) as u8;
    (status.ullTotalPhys, status.ullAvailPhys, pct)
}

// Only constructed from successful, owning Win32 calls. Never wrap a pseudo-handle.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of a valid process or snapshot handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn query_process_memory(pid: u32) -> Option<(u64, u64, u64)> {
    if pid == 0 {
        return None;
    }
    // SAFETY: `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` is read-only and safe on any PID;
    // the handle is always closed before returning.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let handle = OwnedHandle(handle);
        let mut ex2 = ProcessMemoryCountersEx2 {
            cb: size_of::<ProcessMemoryCountersEx2>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(
            handle.0,
            (&mut ex2 as *mut ProcessMemoryCountersEx2).cast(),
            size_of::<ProcessMemoryCountersEx2>() as u32,
        )
        .as_bool()
        {
            return Some((
                ex2.private_usage as u64,
                ex2.working_set_size as u64,
                ex2.private_working_set_size as u64,
            ));
        }

        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok = K32GetProcessMemoryInfo(
            handle.0,
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
        .as_bool();
        if !ok {
            return None;
        }
        let private_bytes = counters.PrivateUsage as u64;
        let working_set_bytes = counters.WorkingSetSize as u64;
        let private_ws = working_set_bytes.min(private_bytes);
        Some((private_bytes, working_set_bytes, private_ws))
    }
}

fn snapshot_process_children() -> (HashSet<u32>, HashMap<u32, Vec<u32>>) {
    let mut existing = HashSet::with_capacity(256);
    let mut children: HashMap<u32, Vec<u32>> = HashMap::with_capacity(128);
    // SAFETY: The bindings reject INVALID_HANDLE_VALUE. OwnedHandle closes the snapshot on every path.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (existing, children);
        };
        let snap = OwnedHandle(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap.0, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                let ppid = entry.th32ParentProcessID;
                if pid != 0 {
                    existing.insert(pid);
                    if ppid != 0 && ppid != pid {
                        children.entry(ppid).or_default().push(pid);
                    }
                }
                entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
                if Process32NextW(snap.0, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    (existing, children)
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

fn sum_tree_memory(
    root_pid: u32,
    existing: &HashSet<u32>,
    children: &HashMap<u32, Vec<u32>>,
    stop_boundaries: &HashSet<u32>,
    mem_cache: &mut HashMap<u32, Option<(u64, u64, u64)>>,
) -> (u64, u64, u64, u32) {
    let pids = collect_tree_pids(root_pid, existing, children, stop_boundaries);
    let mut priv_total = 0u64;
    let mut ws_total = 0u64;
    let mut priv_ws_total = 0u64;
    let mut count = 0u32;
    for pid in pids {
        let entry = *mem_cache
            .entry(pid)
            .or_insert_with(|| query_process_memory(pid));
        if let Some((p, w, pws)) = entry {
            priv_total = priv_total.saturating_add(p);
            ws_total = ws_total.saturating_add(w);
            priv_ws_total = priv_ws_total.saturating_add(pws);
            count = count.saturating_add(1);
        }
    }
    (priv_total, ws_total, priv_ws_total, count)
}

/// Samples system RAM, the LumaBrowse host + WebView2 process tree, and each running browser
/// profile's complete descendant process tree in a single OS snapshot pass.
pub fn sample_memory_telemetry(profile_roots: &[(u32, u32)]) -> MemoryTelemetrySnapshot {
    let (system_total_bytes, system_avail_bytes, system_used_percent) = query_system_memory();
    let (existing, children) = snapshot_process_children();
    let mut mem_cache = HashMap::with_capacity(existing.len().min(16 + profile_roots.len() * 8));

    // Exclude spawned browser roots from the manager tree so Chromium/Camoucat children
    // spawned directly by lumabrowse.exe are never double-counted as manager RAM.
    let browser_root_pids: HashSet<u32> = profile_roots
        .iter()
        .map(|&(_, pid)| pid)
        .filter(|&p| p != 0)
        .collect();

    let manager_pid = std::process::id();
    let (
        manager_private_bytes,
        manager_working_set_bytes,
        manager_private_working_set_bytes,
        manager_process_count,
    ) = sum_tree_memory(
        manager_pid,
        &existing,
        &children,
        &browser_root_pids,
        &mut mem_cache,
    );

    let no_stops = HashSet::new();
    let mut profiles = Vec::with_capacity(profile_roots.len());
    let mut total_browsers_private_bytes = 0u64;
    let mut total_browsers_working_set_bytes = 0u64;
    let mut total_browsers_private_working_set_bytes = 0u64;
    let mut total_browser_processes = 0u32;

    for &(profile_id, root_pid) in profile_roots {
        let (private_bytes, working_set_bytes, private_working_set_bytes, process_count) =
            sum_tree_memory(root_pid, &existing, &children, &no_stops, &mut mem_cache);
        total_browsers_private_bytes = total_browsers_private_bytes.saturating_add(private_bytes);
        total_browsers_working_set_bytes =
            total_browsers_working_set_bytes.saturating_add(working_set_bytes);
        total_browsers_private_working_set_bytes =
            total_browsers_private_working_set_bytes.saturating_add(private_working_set_bytes);
        total_browser_processes = total_browser_processes.saturating_add(process_count);
        profiles.push(ProfileMemoryStats {
            profile_id,
            root_pid,
            private_bytes,
            working_set_bytes,
            private_working_set_bytes,
            process_count,
        });
    }

    MemoryTelemetrySnapshot {
        sampled_at: unix_now_secs(),
        system_total_bytes,
        system_avail_bytes,
        system_used_percent,
        manager_private_bytes,
        manager_working_set_bytes,
        manager_private_working_set_bytes,
        manager_process_count,
        total_browsers_private_bytes,
        total_browsers_working_set_bytes,
        total_browsers_private_working_set_bytes,
        total_browser_processes,
        profiles,
    }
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
    if root_pid == 0 {
        return 0;
    }
    let (existing, children) = snapshot_process_children();
    let no_stops = HashSet::new();
    let pids = collect_tree_pids(root_pid, &existing, &children, &no_stops);
    let mut updated = 0usize;
    for pid in pids {
        if apply_pid_eco_qos(pid, enable_eco) {
            updated += 1;
        }
    }
    updated
}

/// Returns true if `target_pid` is `root_pid` or any descendant of `root_pid`.
pub fn pid_in_process_tree(root_pid: u32, target_pid: u32) -> bool {
    if root_pid == 0 || target_pid == 0 {
        return false;
    }
    if root_pid == target_pid {
        return true;
    }
    let (existing, children) = snapshot_process_children();
    let no_stops = HashSet::new();
    collect_tree_pids(root_pid, &existing, &children, &no_stops).contains(&target_pid)
}

/// Immediately hints Windows to reclaim stale working-set pages across all target browser
/// process trees (and optionally the LumaBrowse Manager WebView2 tree) without closing any tabs.
pub fn trim_process_trees(profile_roots: &[(u32, u32)], include_manager: bool) -> usize {
    let (existing, children) = snapshot_process_children();
    let browser_roots: HashSet<u32> = profile_roots
        .iter()
        .map(|&(_, pid)| pid)
        .filter(|&p| p != 0)
        .collect();
    let mut target_pids = HashSet::with_capacity(existing.len().min(16 + profile_roots.len() * 8));
    if include_manager {
        for pid in collect_tree_pids(std::process::id(), &existing, &children, &browser_roots) {
            target_pids.insert(pid);
        }
    }
    let no_stops = HashSet::new();
    for &(_, root_pid) in profile_roots {
        for pid in collect_tree_pids(root_pid, &existing, &children, &no_stops) {
            target_pids.insert(pid);
        }
    }
    let mut trimmed = 0usize;
    for pid in target_pids {
        if empty_pid_working_set(pid) {
            trimmed += 1;
        }
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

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
