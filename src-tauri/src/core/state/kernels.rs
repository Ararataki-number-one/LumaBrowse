use super::AppState;
use crate::browser::engine_manager::InstalledKernel;
use crate::browser::engines::DetectedEngine;
use crate::browser::{engine_manager, engines, win32_layout};
use crate::core::RecoverLock;
use crate::core::model::now;
use crate::core::vault::Result;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

impl AppState {
    pub fn has_running_family(&self, family: &str) -> bool {
        let fam = crate::core::model::normalize_runtime(family);
        self.sessions
            .lock()
            .or_recover()
            .values()
            .any(|s| s.engine_family.eq_ignore_ascii_case(&fam))
    }

    pub fn inspect_kernels_health(
        &self,
        catalog: &[engine_manager::CatalogKernel],
    ) -> engine_manager::KernelMaintenanceReport {
        let active = self
            .library
            .read()
            .or_recover()
            .prefs
            .active_kernels
            .clone();
        engine_manager::inspect_kernels_health(&self.data_dir, &active, catalog)
    }

    pub fn repair_kernel_storage(
        &self,
        app: Option<&AppHandle>,
    ) -> Result<engine_manager::KernelStorageRepairReport> {
        let _maintenance = self.kernel_jobs.maintain()?;
        let mut active = self
            .library
            .read()
            .or_recover()
            .prefs
            .active_kernels
            .clone();
        let before = active.clone();
        let report = engine_manager::repair_kernel_storage(&self.data_dir, &mut active, false)?;
        if !report.cleared_active_families.is_empty() {
            {
                let mut lib = self.library.write().or_recover();
                // Keep user choices made while the on-disk repair was running.
                for family in &report.cleared_active_families {
                    if lib.prefs.active_kernels.get(family) == before.get(family) {
                        if let Some(id) = active.get(family) {
                            lib.prefs.active_kernels.insert(family.clone(), id.clone());
                        } else {
                            lib.prefs.active_kernels.remove(family);
                        }
                    }
                }
            }
            self.persist()?;
        }
        self.invalidate_engine_cache();
        self.emit_state_changed(app, "repair_kernel_storage");
        let catalog = self
            .catalog_cache
            .lock()
            .or_recover()
            .as_ref()
            .map(|(_, c)| c.clone())
            .unwrap_or_else(engine_manager::builtin_catalog);
        let health = self.inspect_kernels_health(&catalog);
        if let Some(handle) = app {
            let _ = handle.emit("kernel-maintenance-updated", &health);
        }
        self.log_activity(
            app,
            "success",
            "已完成内核存储体检与异常修复",
            format!(
                "清理临时残留 {} 项 / 剔除损坏清单 {} 项 / 释放 {} B",
                report.removed_orphan_entries,
                report.pruned_manifest_entries,
                report.reclaimed_bytes
            ),
        );
        Ok(report)
    }

    pub async fn run_kernel_maintenance_cycle(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        allow_auto_pull_servo: bool,
    ) -> Result<engine_manager::KernelMaintenanceReport> {
        let catalog = engine_manager::fetch_catalog_live().await;
        *self.catalog_cache.lock().or_recover() = Some((now(), catalog.clone()));
        {
            let mut lib = self.library.write().or_recover();
            lib.prefs.last_kernel_check_at = now();
        }
        let state = self.clone();
        let window = app.cloned();
        let items = catalog.clone();
        let mut report = tokio::task::spawn_blocking(move || -> Result<_> {
            state.persist()?;
            let mut report = state.inspect_kernels_health(&items);
            if report.orphan_temp_count > 0 && state.repair_kernel_storage(window.as_ref()).is_ok()
            {
                report = state.inspect_kernels_health(&items);
            }
            Ok(report)
        })
        .await??;

        // Optional scheduled auto-pull for Servo (Rust) when an older Servo is installed and idle
        if allow_auto_pull_servo
            && !self.has_running_family("servo")
            && let Some(servo_item) = report
                .items
                .iter()
                .find(|i| i.family == "servo" && (i.update_available || !i.healthy))
            && let Some(latest_id) = servo_item.latest_catalog_id.as_deref()
            && let Some(target_cat) = catalog.iter().find(|c| c.id == latest_id).cloned()
        {
            let download = self.kernel_jobs.start(&target_cat.id)?;
            let previous = self
                .library
                .read()
                .or_recover()
                .prefs
                .active_kernels
                .get("servo")
                .cloned();
            let app_clone = app.cloned();
            let kid = target_cat.id.clone();
            let pulled = engine_manager::replace_or_install_from_url_async(
                &self.data_dir,
                &target_cat,
                download.flag.clone(),
                move |prog| {
                    if let Some(ref handle) = app_clone {
                        let _ = handle.emit(
                            "kernel-download-progress",
                            json!({
                                "kernelId": kid,
                                "percent": prog.percent,
                                "stage": prog.stage,
                                "downloadedBytes": prog.downloaded_bytes,
                                "totalBytes": prog.total_bytes,
                                "speedBytesPerSec": prog.speed_bytes_per_sec,
                                "etaSeconds": prog.eta_seconds,
                                "cancelled": false,
                                "done": prog.percent >= 100,
                            }),
                        );
                    }
                },
            )
            .await;
            if let Ok(installed) = pulled {
                let switched = {
                    let mut lib = self.library.write().or_recover();
                    let switch = lib.prefs.active_kernels.get("servo") == previous.as_ref();
                    if switch {
                        lib.prefs
                            .active_kernels
                            .insert("servo".into(), installed.id.clone());
                    }
                    switch
                };
                self.invalidate_engine_cache();
                let state = self.clone();
                let items = catalog.clone();
                report = tokio::task::spawn_blocking(move || -> Result<_> {
                    if switched {
                        state.persist()?;
                    }
                    Ok(state.inspect_kernels_health(&items))
                })
                .await??;
                self.emit_state_changed(app, "auto_pull_servo");
                self.log_activity(
                    app,
                    "success",
                    format!("已定时安装 Servo (Rust) v{}", installed.version),
                    if switched {
                        "已选用新版本"
                    } else {
                        "保留下载期间的手动选择"
                    },
                );
            } else if let Err(error) = pulled {
                self.log_activity(app, "warn", "定时安装 Servo 未完成", error.to_string());
            }
        }

        if let Some(handle) = app {
            let _ = handle.emit("kernel-maintenance-updated", &report);
        }
        if report.broken_count > 0 {
            self.log_activity(
                app,
                "warn",
                format!("内核巡检发现 {} 个损坏内核需维修", report.broken_count),
                "请前往内核中心执行一键重装维修",
            );
        } else if report.updates_available > 0 {
            self.log_activity(
                app,
                "info",
                format!(
                    "内核巡检发现 {} 个上游新版本可更新",
                    report.updates_available
                ),
                "可在内核中心一键拉取升级",
            );
        }
        Ok(report)
    }

    pub(crate) fn start_kernel_maintenance(self: &Arc<Self>, app: AppHandle) {
        if win32_layout::background_test_mode() {
            return;
        }
        let owner = Arc::downgrade(self);
        let wake = self.kernel_schedule_changed.clone();
        tauri::async_runtime::spawn(async move {
            let startup = Instant::now();
            loop {
                let Some(state) = owner.upgrade() else { break };
                if state.force_quit.load(Ordering::SeqCst) {
                    break;
                }
                let (enabled, interval_hours, auto_pull_servo, last_check) = {
                    let lib = state.library.read().or_recover();
                    (
                        lib.prefs.kernel_auto_check_updates,
                        lib.prefs.kernel_update_interval_hours.clamp(1, 720),
                        lib.prefs.kernel_auto_pull_servo,
                        lib.prefs.last_kernel_check_at,
                    )
                };
                let interval_secs = u64::from(interval_hours) * 3600;
                let remaining = interval_secs.saturating_sub(now().saturating_sub(last_check));
                let delay = Duration::from_secs(remaining)
                    .max(Duration::from_secs(45).saturating_sub(startup.elapsed()));
                if enabled && delay.is_zero() {
                    let _ = state
                        .run_kernel_maintenance_cycle(Some(&app), auto_pull_servo)
                        .await;
                    continue;
                }
                drop(state);
                if enabled {
                    let _ = tokio::time::timeout(delay, wake.notified()).await;
                } else {
                    wake.notified().await;
                }
            }
        });
    }

    pub fn invalidate_engine_cache(&self) {
        let mut installed = self.installed_kernels_cache.lock().or_recover();
        let mut detected = self.detected_engines_cache.lock().or_recover();
        self.engine_revision.fetch_add(1, Ordering::AcqRel);
        *installed = None;
        *detected = None;
    }

    pub fn installed_kernels(&self) -> Vec<InstalledKernel> {
        if let Some(cached) = self.installed_kernels_cache.lock().or_recover().clone() {
            return cached;
        }
        let revision = self.engine_revision.load(Ordering::Acquire);
        let fresh = engine_manager::list_installed_with_shared(&self.data_dir);
        let mut slot = self.installed_kernels_cache.lock().or_recover();
        if self.engine_revision.load(Ordering::Acquire) != revision {
            return fresh;
        }
        slot.get_or_insert(fresh).clone()
    }

    pub fn detected_engines(&self) -> Vec<DetectedEngine> {
        // Recheck stale paths on the next real request, including after a long
        // idle period. Do filesystem probes without holding either cache lock.
        let cached = self.detected_engines_cache.lock().or_recover().clone();
        if let Some(engines) = cached {
            let due = {
                let mut last = self.engine_check.lock().or_recover();
                if last.elapsed() < Duration::from_secs(30) {
                    false
                } else {
                    *last = Instant::now();
                    true
                }
            };
            if !due
                || !engines.iter().any(|e| {
                    e.available && !Path::new(&e.path).is_file()
                        || !e.custom_path.is_empty()
                            && !e.fallback_notice.is_empty()
                            && Path::new(&e.custom_path).is_file()
                })
            {
                return engines;
            }
            self.invalidate_engine_cache();
        }
        let revision = self.engine_revision.load(Ordering::Acquire);
        let (paths, active) = {
            let lib = self.library.read().or_recover();
            (
                lib.prefs.engine_paths.clone(),
                lib.prefs.active_kernels.clone(),
            )
        };
        let installed = self.installed_kernels();
        let fresh = engines::detect_engines(&self.exe_dir, &paths, &active, &installed);
        let mut slot = self.detected_engines_cache.lock().or_recover();
        if self.engine_revision.load(Ordering::Acquire) == revision {
            *slot = Some(fresh.clone());
        }
        fresh
    }
}
