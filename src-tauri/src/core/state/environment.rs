use super::AppState;
use crate::browser::{cdp, cookies, dashboard, env_audit, page_automation, snapshots, webdriver};
use crate::core::RecoverLock;
use crate::core::model::{ProfileConfig, now};
use crate::core::vault::Result;
use crate::network::{address, probe};
use std::time::Duration;
use tauri::AppHandle;

impl AppState {
    pub fn align_profile_to_proxy_geo(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        probe_if_missing: bool,
    ) -> Result<env_audit::GeoAlignReport> {
        self.align_geo_guarded(app, profile_id, probe_if_missing, |_| Ok(()))
    }

    pub(super) fn align_geo_guarded(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        probe_if_missing: bool,
        guard: impl Fn(u32) -> Result<()>,
    ) -> Result<env_audit::GeoAlignReport> {
        let (before, cached) = {
            let lib = self.library.read().or_recover();
            let p = lib.get(profile_id)?;
            if p.archived || p.trashed != 0 {
                return Err("请先恢复回收站中的窗口".into());
            }
            if p.config.proxy.trim().is_empty() {
                return Err("当前窗口未绑定代理，无法按代理出口自动校准".into());
            }
            // A masked host:port can be shared by different authenticated routes.
            let cached = lib
                .routes
                .iter()
                .filter(|r| r.address == p.config.proxy)
                .filter_map(|r| r.fresh_geo(now()))
                .max_by_key(|result| result.at)
                .cloned();
            (p.config.clone(), cached)
        };
        // Both callers use blocking workers. Never hold a library lock over a network request.
        let (probe, source) = match cached {
            Some(result) => (result, "cached_route"),
            None if probe_if_missing => {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(probe::probe_proxy(&before.proxy, 8));
                (result, "live_probe")
            }
            None => return Err("未找到近期有效的代理出口信息，请先测速或允许实时探测".into()),
        };
        let mut next = before.clone();
        let mut report = env_audit::plan_geo_alignment(profile_id, &mut next, &probe, source)?;
        let changed = !report.changed_fields.is_empty();
        let update_route = {
            let transaction = self.library.reserve();
            let mut lib = self.library.read().or_recover().clone();
            let p = lib.get_mut(profile_id)?;
            if p.archived || p.trashed != 0 || p.config != before {
                return Err("探测期间窗口配置已变更，请重新校准".into());
            }
            guard(profile_id)?;
            if changed {
                let snapshot = snapshots::create_snapshot(
                    &self.data_dir,
                    profile_id,
                    "按代理校准地理前自动保护",
                    &before,
                    Vec::new(),
                    before.pages.clone(),
                )?;
                guard(profile_id)?;
                report.snapshot_id = Some(snapshot.id);
                p.config = next;
                p.bump_sync_revision();
            }
            let updated = if source == "live_probe"
                && let Some(route) = lib.routes.iter_mut().find(|r| r.address == before.proxy)
            {
                route.record_probe(&probe);
                true
            } else {
                false
            };
            *transaction.write() = lib;
            updated
        };
        if changed || update_route {
            self.persist()?;
            self.emit_state_changed(app, "align_profile_to_proxy_geo");
        }
        if changed {
            self.log_activity(
                app,
                "success",
                format!("已按代理出口校准窗口 #{profile_id} 的地区设置"),
                format!("更新 {} 项，已保存修改前快照", report.changed_fields.len()),
            );
        }
        Ok(report)
    }

    pub fn audit_profile_environment(
        &self,
        profile_id: Option<u32>,
        config_override: Option<ProfileConfig>,
        run_live_check: bool,
    ) -> Result<env_audit::EnvironmentAuditReport> {
        let (cfg, linked_route) = {
            let lib = self.library.read().or_recover();
            let cfg = match (config_override, profile_id) {
                (Some(c), _) => c,
                (None, Some(id)) => lib.get(id)?.config.clone(),
                (None, None) => return Err("请提供 profileId 或 config".into()),
            };
            let p_disp = address::proxy_display(&cfg.proxy);
            let route = if cfg.proxy.is_empty() {
                None
            } else {
                lib.routes
                    .iter()
                    .find(|r| {
                        r.address == cfg.proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
                    .cloned()
            };
            (cfg, route)
        };
        let detected = self.detected_engines();
        let live_probe = if run_live_check
            && let Some(pid) = profile_id
            && let Ok(backend) = self.resolve_page_backend(pid)
        {
            page_automation::probe_live_fingerprint(&backend).ok()
        } else {
            None
        };
        Ok(env_audit::audit_profile_config(
            &cfg,
            linked_route.as_ref(),
            &detected,
            live_probe.as_ref(),
        ))
    }

    pub fn fix_profile_environment(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
    ) -> Result<env_audit::EnvironmentAuditReport> {
        let detected = self.detected_engines();
        let (fixed_count, report) = {
            let mut lib = self.library.write().or_recover();
            let p_proxy = lib.get(profile_id)?.config.proxy.clone();
            let p_disp = address::proxy_display(&p_proxy);
            let linked_route = if p_proxy.is_empty() {
                None
            } else {
                lib.routes
                    .iter()
                    .find(|r| {
                        r.address == p_proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
                    .cloned()
            };
            let p = lib.get_mut(profile_id)?;
            let count =
                env_audit::auto_fix_profile_config(&mut p.config, linked_route.as_ref(), &detected);
            if count > 0 {
                p.modified = now();
                p.bump_sync_revision();
            }
            let rep =
                env_audit::audit_profile_config(&p.config, linked_route.as_ref(), &detected, None);
            (count, rep)
        };
        if fixed_count > 0 {
            self.persist()?;
            self.emit_state_changed(app, "fix_profile_environment");
            self.log_activity(
                app,
                "success",
                format!("已自动修复窗口 #{profile_id} 共 {fixed_count} 项防关联冲突"),
                format!("修复后综合评分 {}/100 ({})", report.score, report.grade),
            );
        }
        Ok(report)
    }

    pub fn audit_all_profiles_summary(&self) -> env_audit::FleetAuditSummary {
        let detected = self.detected_engines();
        let lib = self.library.read().or_recover();
        env_audit::audit_fleet_profiles(&lib.profiles, &lib.routes, &detected)
    }

    pub fn fix_all_profiles_environment(
        &self,
        app: Option<&AppHandle>,
    ) -> Result<env_audit::FleetAutoFixReport> {
        let detected = self.detected_engines();
        let before = self.audit_all_profiles_summary();
        let mut fixed_profiles = 0usize;
        let mut total_fixes_applied = 0usize;
        let mut snapshots_created = 0usize;
        {
            let transaction = self.library.reserve();
            let mut lib = self.library.read().or_recover().clone();
            let routes = lib.routes.clone();
            for p in lib
                .profiles
                .iter_mut()
                .filter(|p| p.trashed == 0 && !p.archived)
            {
                let linked = if p.config.proxy.is_empty() {
                    None
                } else {
                    let p_disp = address::proxy_display(&p.config.proxy);
                    routes.iter().find(|r| {
                        r.address == p.config.proxy
                            || (!p_disp.is_empty() && address::proxy_display(&r.address) == p_disp)
                    })
                };
                let pre = env_audit::audit_profile_config(&p.config, linked, &detected, None);
                if pre.fixable_count == 0 {
                    continue;
                }
                if snapshots::create_snapshot(
                    &self.data_dir,
                    p.id,
                    "全库体检修复前自动保护",
                    &p.config,
                    Vec::new(),
                    p.config.pages.clone(),
                )
                .is_ok()
                {
                    snapshots_created += 1;
                }
                let applied = env_audit::auto_fix_profile_config(&mut p.config, linked, &detected);
                if applied > 0 {
                    p.modified = now();
                    p.bump_sync_revision();
                    fixed_profiles += 1;
                    total_fixes_applied += applied;
                }
            }
            *transaction.write() = lib;
        }
        if fixed_profiles > 0 {
            self.persist()?;
            self.emit_state_changed(app, "fix_all_profiles_environment");
        }
        let summary = self.audit_all_profiles_summary();
        if fixed_profiles > 0 {
            self.log_activity(
                app,
                "success",
                format!("全库防关联一键修复完成：修正 {fixed_profiles} 个窗口（{total_fixes_applied} 项冲突）"),
                format!(
                    "全库均分 {} → {} · 已自动创建 {snapshots_created} 份修复前安全快照",
                    before.average_score, summary.average_score
                ),
            );
        }
        Ok(env_audit::FleetAutoFixReport {
            fixed_profiles,
            total_fixes_applied,
            snapshots_created,
            before_average_score: before.average_score,
            after_average_score: summary.average_score,
            summary,
        })
    }

    pub fn create_profile_snapshot_blocking(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        label: &str,
    ) -> Result<snapshots::ProfileSnapshotMeta> {
        let cfg = {
            let lib = self.library.read().or_recover();
            lib.get(profile_id)?.config.clone()
        };
        let (live_cookies, live_urls) = match self.resolve_page_backend(profile_id) {
            Ok(page_automation::PageBackend::Cdp(port)) => {
                let ck = cdp::get_cookies(port).unwrap_or_default();
                let urls: Vec<String> =
                    cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|t| t.url)
                        .filter(|u| {
                            !u.is_empty()
                                && u != "about:blank"
                                && cdp::is_user_visible_tab_url(u)
                                && !dashboard::is_dashboard_url(u)
                        })
                        .collect();
                (ck, urls)
            }
            Ok(page_automation::PageBackend::WebDriver { port, session_id }) => {
                let urls: Vec<String> =
                    webdriver::list_tabs(port, &session_id, Duration::from_secs(2))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|t| t.url)
                        .filter(|u| !u.is_empty() && u != "about:blank")
                        .collect();
                (Vec::new(), urls)
            }
            Err(_) => {
                let offline_ck =
                    cookies::read_pending(&self.data_dir, profile_id).unwrap_or_default();
                (offline_ck, cfg.pages.clone())
            }
        };
        let meta = snapshots::create_snapshot(
            &self.data_dir,
            profile_id,
            label,
            &cfg,
            live_cookies,
            live_urls,
        )?;
        self.log_activity(
            app,
            "success",
            format!("已创建窗口 #{profile_id} 时间机器快照「{}」", meta.label),
            format!(
                "{} 条 Cookie · {} 个标签页 · SHA-256 校验保护",
                meta.cookie_count, meta.tab_count
            ),
        );
        Ok(meta)
    }
}
