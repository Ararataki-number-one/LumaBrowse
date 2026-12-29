//! Win32 counters and Toolhelp fallback. Holds no application state.
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    },
};

#[derive(Clone, Copy)]
pub(super) struct Process {
    pub pid: u32,
    pub parent: u32,
    pub sequence: u64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMemoryStats {
    pub profile_id: u32,
    pub root_pid: u32,
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    #[serde(default)]
    pub private_working_set_bytes: u64,
    pub process_count: u32,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryTelemetrySnapshot {
    pub sampled_at: u64,
    pub system_total_bytes: u64,
    pub system_avail_bytes: u64,
    pub system_used_percent: u8,
    pub manager_private_bytes: u64,
    pub manager_working_set_bytes: u64,
    #[serde(default)]
    pub manager_private_working_set_bytes: u64,
    pub manager_process_count: u32,
    pub total_browsers_private_bytes: u64,
    pub total_browsers_working_set_bytes: u64,
    #[serde(default)]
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

pub(super) fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) fn query_system_memory() -> (u64, u64, u8) {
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
pub(super) struct OwnedHandle(pub(super) HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of a valid process or snapshot handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) fn query_process_memory(handle: &OwnedHandle) -> Option<(u64, u64, u64)> {
    // SAFETY: the handle stays open across both calls. Each counter layout is
    // passed with its exact allocation size, including the legacy fallback.
    unsafe {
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

pub(super) fn snapshot_process_children() -> (HashSet<u32>, HashMap<u32, Vec<u32>>) {
    snapshot_children_matching(|_| true)
}

pub(super) fn snapshot_children_matching(
    include: impl Fn(&PROCESSENTRY32W) -> bool,
) -> (HashSet<u32>, HashMap<u32, Vec<u32>>) {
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
                if pid != 0 && include(&entry) {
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
