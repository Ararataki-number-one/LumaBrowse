use super::AppState;
use crate::browser::engines::LaunchMode;
use crate::browser::{
    cache_cleaner::{self, CacheCleanReport, CacheScanReport},
    cdp, memory,
};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

impl AppState {
    // Freeze launch registration and shutdown across the running-id snapshot + I/O,
    // without blocking library, telemetry or session readers during the disk walk.
    pub(crate) fn with_cache_access<T>(
        &self,
        task: impl FnOnce(&std::collections::HashSet<u32>) -> T,
    ) -> T {
        let _gate = self.cache_gate.write().or_recover();
        let mut busy = self.opening_profiles.lock().or_recover().clone();
        busy.extend(self.running_ids());
        task(&busy)
    }

    fn cache_profiles(&self) -> Vec<(u32, String)> {
        self.library
            .read()
            .or_recover()
            .profiles
            .iter()
            .map(|p| (p.id, p.config.name.clone()))
            .collect()
    }

    pub fn scan_browser_caches(&self) -> CacheScanReport {
        let profiles = self.cache_profiles();
        self.with_cache_access(|busy| {
            cache_cleaner::scan_profiles_cache(&self.data_dir, &profiles, busy)
        })
    }

    pub fn clean_browser_caches(&self, profile_id: Option<u32>) -> Result<CacheCleanReport> {
        let profiles = self.cache_profiles();
        self.with_cache_access(|busy| {
            cache_cleaner::clean_profiles_cache(&self.data_dir, &profiles, busy, profile_id)
        })
    }

    pub fn freeze_inactive_profile_tabs(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        keep_target_id: Option<&str>,
    ) -> Result<cdp::FreezeTabsReport> {
        let port = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|session| session.cdp_port)
            .ok_or("窗口未运行或不支持 Chromium CDP")?;
        let mut report = cdp::freeze_inactive_tabs(port, keep_target_id)?;
        report.profile_id = profile_id;
        self.log_activity(
            app,
            "info",
            format!(
                "窗口 #{profile_id} 已冻结 {} 个后台标签",
                report.frozen_count
            ),
            format!("保留或跳过 {} 个标签", report.skipped_count),
        );
        Ok(report)
    }

    /// Chromium handles its own working set. Only trim the optional manager WebView tree.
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
                handles.push(scope.spawn(move || {
                    let Ok(report) = cdp::freeze_inactive_tabs(port, None) else {
                        return 0;
                    };
                    // Preserve single-tab GC and never purge the primary page of a multi-tab session.
                    let keep = if report.total_tabs > 1 {
                        report.kept_target_id.as_deref()
                    } else {
                        None
                    };
                    cdp::purge_browser_memory(port, keep).unwrap_or(0)
                }));
            }
            handles.into_iter().filter_map(|h| h.join().ok()).sum()
        });

        let trimmed_processes = if include_manager {
            memory::trim_manager_working_set()
        } else {
            0
        };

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
