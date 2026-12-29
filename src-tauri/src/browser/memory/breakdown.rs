//! On-demand, authenticated telemetry. Neither full paths nor arguments are
//! serialized. Normal telemetry does not query command lines or image names.
use super::{
    native,
    os::{
        MemoryTelemetrySnapshot, OwnedHandle, ProfileMemoryStats, query_process_memory,
        query_system_memory, unix_now_secs,
    },
    topology::Topology,
};
use serde::Serialize;
use std::collections::HashSet;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessUsage {
    pub pid: u32,
    pub root_pid: u32,
    pub profile_id: Option<u32>,
    pub image: &'static str,
    pub role: &'static str,
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub private_working_set_bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBreakdown {
    pub source: &'static str,
    pub snapshot: MemoryTelemetrySnapshot,
    pub processes: Vec<ProcessUsage>,
}

fn browser_image(handle: HANDLE) -> &'static str {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: handle has query rights, buf spans len UTF-16 code units and
    // outlives this synchronous call. The image must match a fixed basename.
    let queried = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    };
    if queried.is_err() || len as usize > buf.len() {
        return "other";
    }
    let file = buf[..len as usize]
        .rsplit(|c| matches!(c, 92 | 47))
        .next()
        .unwrap_or_default();
    [
        "msedgewebview2.exe",
        "chrome.exe",
        "msedge.exe",
        "chromium.exe",
        "brave.exe",
        "servoshell.exe",
        "servo.exe",
        "camoucat.exe",
        "camoufox.exe",
        "firefox.exe",
    ]
    .into_iter()
    .find(|name| {
        name.len() == file.len()
            && name
                .bytes()
                .zip(file)
                .all(|(a, &b)| b <= 127 && a.eq_ignore_ascii_case(&(b as u8)))
    })
    .unwrap_or("other")
}

fn process_role(handle: HANDLE, pid: u32, root: u32) -> (&'static str, &'static str) {
    if pid == std::process::id() {
        return ("LumaBrowse.exe", "main");
    }
    let image = browser_image(handle);
    let role = if pid == root {
        "main"
    } else if matches!(
        image,
        "msedgewebview2.exe" | "chrome.exe" | "msedge.exe" | "brave.exe" | "chromium.exe"
    ) {
        native::command_role(handle).unwrap_or("other")
    } else {
        "other"
    };
    (image, role)
}

pub fn sample_process_breakdown(roots: &[(u32, u32)]) -> MemoryBreakdown {
    sample(roots, true)
}

pub(super) fn sample(roots: &[(u32, u32)], details: bool) -> MemoryBreakdown {
    let (system_total_bytes, system_avail_bytes, system_used_percent) = query_system_memory();
    let mut tree = Topology::snapshot();
    let boundaries: HashSet<u32> = roots
        .iter()
        .map(|&(_, pid)| pid)
        .filter(|&pid| pid != 0)
        .collect();
    let mut processes = if details {
        Vec::with_capacity(8 + roots.len() * 8)
    } else {
        Vec::new()
    };
    let mut measure = |profile_id: Option<u32>, root_pid: u32| {
        let mut group = ProfileMemoryStats {
            profile_id: profile_id.unwrap_or(0),
            root_pid,
            ..Default::default()
        };
        tree.visit(root_pid, &boundaries, |pid| {
            // SAFETY: query-only access for the current tree. The RAII guard
            // closes the handle even if a child disappears partway through.
            let Ok(handle) =
                (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
            else {
                return;
            };
            let owned = OwnedHandle(handle);
            let Some((private, working, private_ws)) = query_process_memory(&owned) else {
                return;
            };
            group.private_bytes = group.private_bytes.saturating_add(private);
            group.working_set_bytes = group.working_set_bytes.saturating_add(working);
            group.private_working_set_bytes =
                group.private_working_set_bytes.saturating_add(private_ws);
            group.process_count += 1;
            if details {
                let (image, role) = process_role(owned.0, pid, root_pid);
                processes.push(ProcessUsage {
                    pid,
                    root_pid,
                    profile_id,
                    image,
                    role,
                    private_bytes: private,
                    working_set_bytes: working,
                    private_working_set_bytes: private_ws,
                });
            }
        });
        group
    };

    let manager_pid = std::process::id();
    let manager = measure(None, manager_pid);
    let mut snapshot = MemoryTelemetrySnapshot {
        sampled_at: unix_now_secs(),
        system_total_bytes,
        system_avail_bytes,
        system_used_percent,
        manager_private_bytes: manager.private_bytes,
        manager_working_set_bytes: manager.working_set_bytes,
        manager_private_working_set_bytes: manager.private_working_set_bytes,
        manager_process_count: manager.process_count,
        profiles: Vec::with_capacity(roots.len()),
        ..Default::default()
    };
    for &(profile, root) in roots {
        // Preserve self-sampling for the diagnostic harness, without opening
        // its handles twice. Real profile roots are child processes.
        let usage = if root == manager_pid {
            ProfileMemoryStats {
                profile_id: profile,
                ..manager.clone()
            }
        } else {
            measure(Some(profile), root)
        };
        snapshot.total_browsers_private_bytes = snapshot
            .total_browsers_private_bytes
            .saturating_add(usage.private_bytes);
        snapshot.total_browsers_working_set_bytes = snapshot
            .total_browsers_working_set_bytes
            .saturating_add(usage.working_set_bytes);
        snapshot.total_browsers_private_working_set_bytes = snapshot
            .total_browsers_private_working_set_bytes
            .saturating_add(usage.private_working_set_bytes);
        snapshot.total_browser_processes = snapshot
            .total_browser_processes
            .saturating_add(usage.process_count);
        snapshot.profiles.push(usage);
    }
    MemoryBreakdown {
        source: tree.source,
        snapshot,
        processes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_details_are_consistent_bounded_and_private() {
        let report = sample_process_breakdown(&[]);
        let main = report
            .processes
            .iter()
            .find(|p| p.pid == std::process::id())
            .unwrap();
        assert_eq!((main.role, main.image), ("main", "LumaBrowse.exe"));
        assert_eq!(
            report.snapshot.manager_process_count as usize,
            report.processes.len()
        );
        assert_eq!(
            report
                .processes
                .iter()
                .map(|p| p.private_working_set_bytes)
                .sum::<u64>(),
            report.snapshot.manager_private_working_set_bytes
        );
        let json = serde_json::to_string(&report).unwrap();
        for sensitive in ["--", "commandLine", "token", "/", "\\"] {
            assert!(!json.contains(sensitive));
        }
        assert!(sample(&[], false).processes.is_empty());
    }
}
