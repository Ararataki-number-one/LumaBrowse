use super::AppState;
use crate::browser::engines::LaunchMode;
use crate::browser::{cdp, memory};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

impl AppState {
    /// Live zero-loss RAM optimization:
    /// 1) Sends CDP `Memory.forciblyPurgeJavaScriptMemory` + `HeapProfiler.collectGarbage` to
    ///    reclaim V8/Blink/PartitionAlloc/image caches without closing tabs or losing logins.
    /// 2) Hints Windows `K32EmptyWorkingSet` across browser (and optionally Manager WebView2) trees.
    /// 3) Applies EcoQoS only to headless browsers in ultra mode.
    pub fn optimize_browser_memory(
        &self,
        app: Option<&AppHandle>,
        profile_id: Option<u32>,
        include_manager: bool,
    ) -> Result<memory::MemoryTrimReport> {
        let perf_mode = self
            .library
            .read()
            .or_recover()
            .prefs
            .browser_performance_mode
            .clone();
        let targets: Vec<(u32, u32, Option<u16>, LaunchMode)> = {
            let sessions = self.sessions.lock().or_recover();
            sessions
                .values()
                .filter(|s| profile_id.is_none_or(|id| id == s.profile_id))
                .map(|s| {
                    (
                        s.profile_id,
                        s.pid,
                        s.cdp_port,
                        *s.launch_mode.lock().or_recover(),
                    )
                })
                .collect()
        };
        let roots: Vec<(u32, u32)> = targets.iter().map(|&(id, pid, _, _)| (id, pid)).collect();
        let all_roots: Vec<(u32, u32)> = self
            .sessions
            .lock()
            .or_recover()
            .values()
            .map(|s| (s.profile_id, s.pid))
            .collect();

        let before = memory::sample_memory_telemetry(&all_roots);
        let before_ws = before.total_browsers_working_set_bytes
            + if include_manager {
                before.manager_working_set_bytes
            } else {
                0
            };
        let before_priv = before.total_browsers_private_bytes
            + if include_manager {
                before.manager_private_bytes
            } else {
                0
            };

        let cdp_ports: Vec<u16> = targets.iter().filter_map(|t| t.2).collect();
        let cdp_purged_targets: usize = thread::scope(|scope| {
            let mut handles = Vec::with_capacity(cdp_ports.len());
            for port in cdp_ports {
                handles.push(scope.spawn(move || cdp::purge_browser_memory(port).unwrap_or(0)));
            }
            handles.into_iter().filter_map(|h| h.join().ok()).sum()
        });

        let trimmed_processes = memory::trim_process_trees(&roots, include_manager);

        let mut eco_qos_processes = 0usize;
        if perf_mode == "ultra" {
            for &(_, pid, _, mode) in &targets {
                if mode == LaunchMode::Headless {
                    eco_qos_processes += memory::set_process_tree_eco_qos(pid, true);
                }
            }
        }

        thread::sleep(Duration::from_millis(120));
        let after = memory::sample_memory_telemetry(&all_roots);
        if let Some(handle) = app {
            let _ = handle.emit("memory-telemetry", &after);
        }
        let after_ws = after.total_browsers_working_set_bytes
            + if include_manager {
                after.manager_working_set_bytes
            } else {
                0
            };
        let after_priv = after.total_browsers_private_bytes
            + if include_manager {
                after.manager_private_bytes
            } else {
                0
            };

        let report = memory::MemoryTrimReport {
            trimmed_processes,
            cdp_purged_targets,
            eco_qos_processes,
            before_working_set_bytes: before_ws,
            after_working_set_bytes: after_ws,
            reclaimed_working_set_bytes: before_ws.saturating_sub(after_ws),
            before_private_bytes: before_priv,
            after_private_bytes: after_priv,
            reclaimed_private_bytes: before_priv.saturating_sub(after_priv),
        };
        self.log_activity(
            app,
            "success",
            format!(
                "一键活体内存瘦身完成：回收物理内存 {} MB",
                report.reclaimed_working_set_bytes / (1024 * 1024)
            ),
            format!(
                "V8/Blink 深度回收 {} 个页面 · 瘦身 {} 个进程 · EcoQoS {} 个后台进程",
                report.cdp_purged_targets, report.trimmed_processes, report.eco_qos_processes
            ),
        );
        Ok(report)
    }
}
