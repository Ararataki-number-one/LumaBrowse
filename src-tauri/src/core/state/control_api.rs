use super::{AppState, ControlApiStatus};
use crate::automation::control_api::{
    ApiAction, ApiRequest, ControlServer, Reply, generate_token, remove_runtime_file,
    write_runtime_file,
};
use crate::browser::ai_activity::{AiProfileSummary, detect_human_attention_cue};
use crate::browser::engines::LaunchMode;
use crate::browser::{
    cdp, engine_manager, hibernation, page_automation, rpa, screencast, snapshots,
};
use crate::core::RecoverLock;
use crate::core::model::ProfileConfig;
use crate::core::vault::Result;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;

impl AppState {
    pub fn control_api_status(&self) -> ControlApiStatus {
        let lib = self.library.read().or_recover();
        let srv = self.control_server.lock().or_recover();
        let running = srv.is_some();
        let port = srv.as_ref().map(|s| s.port()).unwrap_or(lib.prefs.api_port);
        ControlApiStatus {
            enabled: lib.prefs.api_enabled,
            running,
            port,
            endpoint: format!("http://127.0.0.1:{port}/api/v1"),
            has_token: !lib.prefs.api_token.is_empty(),
        }
    }

    pub fn start_or_stop_control_api(
        self: &Arc<Self>,
        app: Option<AppHandle>,
        enabled: bool,
        port_override: Option<u16>,
    ) -> Result<ControlApiStatus> {
        let _writer = self.control_writer.reserve();
        let (port, token) = {
            let mut lib = self.library.write().or_recover();
            if let Some(p) = port_override {
                if p < 1024 {
                    return Err("API 端口范围为 1024～65535".into());
                }
                lib.prefs.api_port = p;
            }
            lib.prefs.api_enabled = enabled;
            if enabled && lib.prefs.api_token.is_empty() {
                lib.prefs.api_token = generate_token()?;
            }
            (lib.prefs.api_port, lib.prefs.api_token.clone())
        };
        self.persist()?;

        // Stop existing server first
        let old = self.control_server.lock().or_recover().take();
        if let Some(old) = old {
            old.shutdown();
            remove_runtime_file(&self.data_dir);
        }

        if enabled {
            let state = self.clone();
            let app_clone = app.clone();
            let server = ControlServer::start(port, token.clone(), move |req| {
                state.dispatch_api_request(app_clone.as_ref(), req);
            })?;
            let actual_port = server.port();
            write_runtime_file(&self.data_dir, actual_port, &token)?;
            *self.control_server.lock().or_recover() = Some(server);
            self.log_activity(
                app.as_ref(),
                "success",
                "本地控制 API 已启动",
                format!("http://127.0.0.1:{actual_port}/api/v1"),
            );
        } else {
            self.log_activity(app.as_ref(), "info", "本地控制 API 已关闭", "");
        }
        Ok(self.control_api_status())
    }

    pub fn rotate_control_api_token(&self, app: Option<&AppHandle>) -> Result<ControlApiStatus> {
        let _writer = self.control_writer.reserve();
        let new_token = generate_token()?;
        {
            let mut lib = self.library.write().or_recover();
            lib.prefs.api_token = new_token.clone();
        }
        self.persist()?;
        let port = {
            let server = self.control_server.lock().or_recover();
            if let Some(srv) = server.as_ref() {
                srv.set_token(new_token.clone())?;
                Some(srv.port())
            } else {
                None
            }
        };
        if let Some(port) = port {
            write_runtime_file(&self.data_dir, port, &new_token)?;
        }
        self.log_activity(app, "info", "已轮换本地 API Token", "");
        Ok(self.control_api_status())
    }

    pub fn ai_overview(&self) -> Vec<AiProfileSummary> {
        let mut ids: Vec<_> = self.running_ids().into_iter().collect();
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| self.ai_activity.summary(id, 8))
            .collect()
    }

    pub fn page_diagnostics(&self, id: u32) -> Result<Value> {
        let backend = self.resolve_page_backend(id)?;
        let mut result = page_automation::diagnostics(&backend).unwrap_or_else(|_| {
            json!({"healthy":false,"responsive":false,"readyState":null,"url":null,"title":null,"interactiveCount":0})
        });
        let cue = detect_human_attention_cue(
            result["url"].as_str().unwrap_or_default(),
            result["title"].as_str().unwrap_or_default(),
        );
        if cue.is_some() {
            self.ai_activity.attention(id, cue.clone());
        }
        let activity = self.ai_activity.summary(id, 8).ok_or("窗口已关闭")?;
        result["attentionCue"] = json!(cue.or_else(|| activity.alert_reason.clone()));
        result["needsHuman"] = json!(activity.status == "needs_human");
        result["activity"] = json!(activity);
        Ok(result)
    }

    pub fn recover_page(&self, id: u32, args: &page_automation::RecoverArgs) -> Result<Value> {
        let start = Instant::now();
        let last = self.ai_activity.recovery_url(id);
        let result = self
            .resolve_page_backend(id)
            .and_then(|backend| page_automation::recover(&backend, args, last.as_deref()));
        self.ai_activity.action(
            id,
            "recovery",
            if result.is_ok() {
                "已请求恢复页面"
            } else {
                "页面恢复失败"
            },
            start.elapsed().as_millis() as u64,
            result.is_ok(),
        );
        result
    }

    fn dispatch_api_request(self: &Arc<Self>, app: Option<&AppHandle>, req: ApiRequest) {
        let _ = req.reply.send(self.control_action(app, req.action));
    }

    // Only the external control surface passes this gate. Local viewer input and
    // the desktop-only release command remain available throughout takeover.
    pub(super) fn control_action(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        action: ApiAction,
    ) -> Reply {
        use ApiAction::*;
        let (name, ids, writes) = match &action {
            FreezeInactiveTabs { id, .. } => ("freeze_inactive_tabs", vec![*id], true),
            OpenProfile { id, .. } => ("open_profile", vec![*id], true),
            SwitchMode { id, .. } => ("switch_profile_mode", vec![*id], true),
            CloseProfile { id } => ("close_profile", vec![*id], true),
            WakeProfile { id, .. } => ("wake_profile", vec![*id], true),
            HibernateProfile { id, .. } => ("hibernate_profile", vec![*id], true),
            HotSwapProxy { id, .. } => ("hot_swap_proxy", vec![*id], true),
            FixProfileAudit { id } => ("fix_profile_audit", vec![*id], true),
            AlignProfileGeo { id, .. } => ("align_profile_geo", vec![*id], true),
            CaptureScreenshot { id } => ("capture_screenshot", vec![*id], false),
            PageOpenUrl { id, .. } => ("page_open_url", vec![*id], true),
            PageReadDom { id, .. } => ("page_read_dom", vec![*id], false),
            PageSnapshot { id, .. } => ("page_snapshot", vec![*id], false),
            PageClick { id, .. } => ("page_click", vec![*id], true),
            PageType { id, .. } => ("page_type", vec![*id], true),
            PageWait { id, .. } => ("page_wait", vec![*id], false),
            PageWaitIdle { id, .. } => ("page_wait_idle", vec![*id], false),
            PageEval { id, .. } => ("page_eval_js", vec![*id], true),
            PageDiagnostics { id } => ("page_diagnostics", vec![*id], false),
            PageRecover { id, .. } => ("page_recover", vec![*id], true),
            SyncBroadcast { profile_ids, .. } => ("sync_broadcast", profile_ids.clone(), true),
            RunRpaMacro { profile_ids, .. } => ("run_rpa_macro", profile_ids.clone(), true),
            HibernateAll { .. }
            | FixAuditFleet
            | OptimizeMemory {
                profile_id: None, ..
            } => (
                "批量管理窗口",
                self.running_ids().into_iter().collect(),
                true,
            ),
            OptimizeMemory {
                profile_id: Some(id),
                ..
            } => ("optimize_browser_memory", vec![*id], true),
            Health
            | ListProfiles
            | CreateProfile { .. }
            | CloneProfile { .. }
            | GetCdp { .. }
            | AiActivity { .. }
            | AiQuotaHealth
            | ListRunningTabs
            | SystemIntegrity
            | KernelsHealth
            | KernelsRepair
            | ListHibernated
            | ListSnapshots { .. }
            | CreateSnapshot { .. }
            | ListRpaMacros
            | AuditFleet
            | AuditProfile { .. }
            | ProfileNetworkLogs { .. }
            | ScanCaches
            | CleanCaches { .. }
            | MemoryTelemetry
            | MemoryBreakdown => return self.execute_action(app, action),
        };
        if writes {
            for &id in &ids {
                if let Some(msg) = self.ai_activity.takeover_block_message(id) {
                    return Err((423, msg));
                }
            }
        }
        let started = Instant::now();
        let response = self.execute_action(app, action);
        let elapsed = started.elapsed().as_millis() as u64;
        for id in ids {
            let ok = response.as_ref().is_ok_and(|v| {
                if let Some(outcomes) = v["outcomes"].as_array() {
                    return outcomes
                        .iter()
                        .any(|o| o["profileId"] == id && o["ok"] == true);
                }
                v["matched"] != false
                    && v["clicked"] != false
                    && v["typed"] != false
                    && v["idle"] != false
                    && v["timedOut"] != true
                    && v["responsive"] != false
            });
            self.ai_activity.action(id, "mcp", name, elapsed, ok);
        }
        response
    }

    fn execute_action(self: &Arc<Self>, app: Option<&AppHandle>, action: ApiAction) -> Reply {
        let page = |result: Result<Value>| result.map_err(|e| (409, e.to_string()));
        let blocked = std::sync::OnceLock::new();
        let recheck = |id| -> Result<()> {
            if let Some(message) = self.ai_activity.takeover_block_message(id) {
                let _ = blocked.set(message.clone());
                return Err(message.into());
            }
            Ok(())
        };
        match action {
            ApiAction::AiActivity { id: None } => Ok(json!(self.ai_overview())),
            ApiAction::AiQuotaHealth => Ok(self.sync.ai.health()),
            ApiAction::AiActivity { id: Some(id) } => self
                .ai_activity
                .summary(id, 40)
                .map(|s| json!(s))
                .ok_or_else(|| (404, "窗口未运行".into())),
            ApiAction::PageSnapshot { id, args } => page(
                self.resolve_page_backend(id)
                    .and_then(|b| page_automation::snapshot(&b, &args)),
            ),
            ApiAction::PageWaitIdle { id, args } => page(
                self.resolve_page_backend(id)
                    .and_then(|b| page_automation::wait_idle(&b, &args)),
            ),
            ApiAction::PageDiagnostics { id } => page(self.page_diagnostics(id)),
            ApiAction::PageRecover { id, args } => page(self.recover_page(id, &args)),
            ApiAction::Health => Ok(json!({
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "running": self.running_ids().len(),
            })),
            ApiAction::ListProfiles => {
                let lib = self.library.read().or_recover();
                Ok(lib.public_snapshot())
            }
            ApiAction::CreateProfile {
                name,
                runtime,
                group,
                proxy,
            } => {
                let cfg = ProfileConfig {
                    name,
                    runtime,
                    group,
                    proxy,
                    ..Default::default()
                };
                let res = self.library.write().or_recover().save_profile(0, cfg, 1);
                match res {
                    Ok(ids) => {
                        let _ = self.persist();
                        self.emit_state_changed(app, "api_create_profile");
                        Ok(json!({ "id": ids[0] }))
                    }
                    Err(e) => Err((400, e.to_string())),
                }
            }
            ApiAction::OpenProfile { id, mode, urls } => {
                let existing_mode = self
                    .sessions
                    .lock()
                    .or_recover()
                    .get(&id)
                    .map(|s| *s.launch_mode.lock().or_recover());
                let res = match (existing_mode, mode) {
                    (Some(cur), Some(wanted)) if cur != wanted => {
                        self.switch_profile_mode(app, id, wanted)
                    }
                    (Some(_), _) => self.open_profile(app, id),
                    (None, m) => {
                        self.open_profile_with_mode(app, id, m.unwrap_or(LaunchMode::Visible), urls)
                    }
                };
                match res {
                    Ok(view) => Ok(json!({
                        "opened": true,
                        "profileId": id,
                        "mode": view.launch_mode,
                        "cdpPort": view.cdp_port,
                        "bridgePort": view.bridge_port,
                        "pid": view.pid,
                    })),
                    Err(e) => Err((409, e.to_string())),
                }
            }
            ApiAction::SwitchMode { id, mode } => match self.switch_profile_mode(app, id, mode) {
                Ok(view) => Ok(json!({
                    "switched": true,
                    "profileId": id,
                    "mode": view.launch_mode,
                    "cdpPort": view.cdp_port,
                    "bridgePort": view.bridge_port,
                    "pid": view.pid,
                })),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::CaptureScreenshot { id } => match self.resolve_page_backend(id) {
                Ok(page_automation::PageBackend::Cdp(p)) => {
                    match screencast::capture_screenshot(id, p, None, 78) {
                        Ok(shot) => serde_json::to_value(shot).map_err(|e| (500, e.to_string())),
                        Err(e) => Err((502, e.to_string())),
                    }
                }
                Ok(page_automation::PageBackend::WebDriver { port, session_id }) => {
                    match screencast::capture_webdriver_screenshot(id, port, &session_id, None) {
                        Ok(shot) => serde_json::to_value(shot).map_err(|e| (500, e.to_string())),
                        Err(e) => Err((502, e.to_string())),
                    }
                }
                Err(e) => Err((404, e.to_string())),
            },
            ApiAction::PageOpenUrl { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::open_url(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageReadDom { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::read_dom(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageClick { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::click(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageType { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::type_text(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageWait { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::wait_for(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::PageEval { id, args } => match self
                .resolve_page_backend(id)
                .and_then(|b| page_automation::eval_js(&b, &args))
            {
                Ok(v) => Ok(v),
                Err(e) => Err((409, e.to_string())),
            },
            ApiAction::AuditProfile { id } => {
                match self.audit_profile_environment(Some(id), None, true) {
                    Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                    Err(e) => Err((404, e.to_string())),
                }
            }
            ApiAction::AlignProfileGeo {
                id,
                probe_if_missing,
            } => {
                let result = self.align_geo_guarded(app, id, probe_if_missing, recheck);
                if let Some(msg) = blocked.get() {
                    return Err((423, msg.clone()));
                }
                page(result.map(|report| json!(report)))
            }
            ApiAction::FixProfileAudit { id } => match self.fix_profile_environment(app, id) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((404, e.to_string())),
            },
            ApiAction::ProfileNetworkLogs { id } => {
                let logs = self.profile_network_logs(id);
                Ok(json!({ "profileId": id, "count": logs.len(), "logs": logs }))
            }
            ApiAction::MemoryTelemetry => {
                let snap = self.sample_memory();
                serde_json::to_value(snap).map_err(|e| (500, e.to_string()))
            }
            ApiAction::MemoryBreakdown => {
                let roots: Vec<_> = self
                    .sessions
                    .lock()
                    .or_recover()
                    .values()
                    .map(|s| (s.profile_id, s.pid))
                    .collect();
                let report = crate::browser::memory::sample_process_breakdown(&roots);
                serde_json::to_value(report).map_err(|e| (500, e.to_string()))
            }
            ApiAction::CloseProfile { id } => match self.close_profile(app, id) {
                Ok(()) => Ok(json!({ "closed": true, "profileId": id })),
                Err(e) => Err((400, e.to_string())),
            },
            ApiAction::HotSwapProxy { id, proxy } => match self.hot_swap_proxy(app, id, &proxy) {
                Ok(snap) => Ok(json!({ "swapped": true, "snapshot": snap })),
                Err(e) => Err((400, e.to_string())),
            },
            ApiAction::CloneProfile { id } => {
                let res = self.library.write().or_recover().clone_profile(id);
                match res {
                    Ok(p) => {
                        let _ = self.persist();
                        self.emit_state_changed(app, "api_clone_profile");
                        Ok(json!({ "id": p.id, "name": p.config.name }))
                    }
                    Err(e) => Err((400, e.to_string())),
                }
            }
            ApiAction::GetCdp { id } => {
                let port = self
                    .sessions
                    .lock()
                    .or_recover()
                    .get(&id)
                    .and_then(|s| s.cdp_port);
                match port {
                    Some(p) => {
                        let ws = cdp::browser_ws_url(p).unwrap_or_default();
                        let pages = cdp::list_page_targets(p).map(|v| v.len()).unwrap_or(0);
                        Ok(json!({
                            "profileId": id,
                            "port": p,
                            "wsUrl": ws,
                            "pages": pages,
                        }))
                    }
                    None => Err((404, "该窗口未运行或不支持 CDP".into())),
                }
            }
            ApiAction::ListRunningTabs => {
                let targets: Vec<(u32, String, String, u16)> = {
                    let sessions = self.session_snapshot();
                    let lib = self.library.read().or_recover();
                    sessions
                        .iter()
                        .filter_map(|s| {
                            let port = s.cdp_port?;
                            let name = lib
                                .get(s.profile_id)
                                .map(|p| p.config.name.clone())
                                .unwrap_or_else(|_| format!("窗口 #{}", s.profile_id));
                            let serial = format!("LB-{:03}", s.profile_id);
                            Some((s.profile_id, name, serial, port))
                        })
                        .collect()
                };
                let mut tabs = Vec::new();
                let timeout = Duration::from_millis(380);
                for (profile_id, profile_name, serial, port) in targets {
                    if let Ok(pages) = cdp::list_page_targets_with_timeout(port, timeout) {
                        for t in pages
                            .into_iter()
                            .filter(|t| cdp::is_user_visible_tab_url(&t.url))
                        {
                            tabs.push(json!({
                                "profileId": profile_id,
                                "profileName": profile_name,
                                "serial": serial,
                                "targetId": t.id,
                                "title": t.title,
                                "url": t.url,
                            }));
                        }
                    }
                }
                let count = tabs.len();
                Ok(json!({ "count": count, "tabs": tabs }))
            }
            ApiAction::SystemIntegrity => {
                let (redb_ok, dpapi_checked, dpapi_healthy, dpapi_corrupted) =
                    self.storage.with(|db| db.verify_redb_dpapi_health());
                let report = crate::core::integrity::inspect_library_integrity(
                    &self.library,
                    &self.data_dir,
                    redb_ok,
                    dpapi_checked,
                    dpapi_healthy,
                    dpapi_corrupted,
                );
                serde_json::to_value(report).map_err(|e| (500, e.to_string()))
            }
            ApiAction::KernelsHealth => {
                let catalog = self
                    .catalog_cache
                    .lock()
                    .or_recover()
                    .as_ref()
                    .map(|(_, c)| c.clone())
                    .unwrap_or_else(engine_manager::builtin_catalog);
                let report = self.inspect_kernels_health(&catalog);
                serde_json::to_value(report).map_err(|e| (500, e.to_string()))
            }
            ApiAction::KernelsRepair => match self.repair_kernel_storage(app) {
                Ok(report) => serde_json::to_value(report).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
            ApiAction::ListHibernated => {
                let items = hibernation::load_hibernated(&self.data_dir);
                Ok(json!({ "count": items.len(), "items": items }))
            }
            ApiAction::HibernateProfile { id, reason } => {
                match self.hibernate_profile(app, id, &reason) {
                    Ok(item) => serde_json::to_value(item).map_err(|e| (500, e.to_string())),
                    Err(e) => Err((409, e.to_string())),
                }
            }
            ApiAction::WakeProfile { id, mode } => {
                match self.wake_hibernated_profile(app, id, mode) {
                    Ok(view) => Ok(json!({
                        "woken": true,
                        "bridgePort": view.bridge_port,
                        "profileId": id,
                        "mode": view.launch_mode,
                        "cdpPort": view.cdp_port,
                        "webdriverPort": view.webdriver_port,
                        "pid": view.pid,
                    })),
                    Err(e) => Err((409, e.to_string())),
                }
            }
            ApiAction::ListSnapshots { id } => {
                let items = snapshots::list_snapshots(&self.data_dir, id);
                Ok(json!({ "profileId": id, "count": items.len(), "snapshots": items }))
            }
            ApiAction::CreateSnapshot { id, label } => {
                match self.create_profile_snapshot_blocking(app, id, &label) {
                    Ok(meta) => serde_json::to_value(meta).map_err(|e| (500, e.to_string())),
                    Err(e) => Err((400, e.to_string())),
                }
            }
            ApiAction::ListRpaMacros => {
                let macros = rpa::load_macros(&self.data_dir);
                Ok(json!({ "count": macros.len(), "macros": macros }))
            }
            ApiAction::RunRpaMacro {
                macro_id,
                profile_ids,
                stagger_ms,
            } => {
                if profile_ids.is_empty() {
                    Err((400, "请选择至少 1 个运行中窗口".into()))
                } else if let Some(found) = rpa::load_macros(&self.data_dir)
                    .into_iter()
                    .find(|m| m.id == macro_id)
                {
                    let targets: Vec<_> = profile_ids
                        .into_iter()
                        .filter_map(|pid| self.resolve_page_backend(pid).ok().map(|b| (pid, b)))
                        .collect();
                    if targets.is_empty() {
                        Err((409, "所选窗口均未运行或不支持自动化回放".into()))
                    } else {
                        let rep = rpa::run_macro_guarded(targets, &found, stagger_ms, &recheck);
                        if let Some(msg) = blocked.get() {
                            return Err((423, msg.clone()));
                        }
                        serde_json::to_value(rep).map_err(|e| (500, e.to_string()))
                    }
                } else {
                    Err((404, "找不到指定的 RPA 宏脚本".into()))
                }
            }
            ApiAction::SyncBroadcast {
                profile_ids,
                action,
                humanize,
            } => match serde_json::from_value::<rpa::SyncBroadcastAction>(action) {
                Ok(act) => {
                    let targets: Vec<_> = profile_ids
                        .into_iter()
                        .filter_map(|pid| self.resolve_page_backend(pid).ok().map(|b| (pid, b)))
                        .collect();
                    if targets.is_empty() {
                        Err((409, "所选窗口均未运行或不支持群控协议".into()))
                    } else {
                        let rep = rpa::run_sync_guarded(targets, act, humanize, &recheck);
                        if let Some(msg) = blocked.get() {
                            return Err((423, msg.clone()));
                        }
                        serde_json::to_value(rep).map_err(|e| (500, e.to_string()))
                    }
                }
                Err(e) => Err((400, format!("群控动作格式无效：{e}"))),
            },
            ApiAction::AuditFleet => {
                let rep = self.audit_all_profiles_summary();
                serde_json::to_value(rep).map_err(|e| (500, e.to_string()))
            }
            ApiAction::FixAuditFleet => match self.fix_all_profiles_environment(app) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
            ApiAction::HibernateAll { reason } => {
                match self.hibernate_all_running_profiles(app, &reason) {
                    Ok(items) => Ok(json!({ "count": items.len(), "items": items })),
                    Err(e) => Err((500, e.to_string())),
                }
            }
            ApiAction::FreezeInactiveTabs { id, keep_target_id } => page(
                self.freeze_inactive_profile_tabs(app, id, keep_target_id.as_deref())
                    .map(|rep| json!(rep)),
            ),
            ApiAction::ScanCaches => Ok(json!(self.scan_browser_caches())),
            ApiAction::CleanCaches { profile_id } => {
                page(self.clean_browser_caches(profile_id).map(|rep| json!(rep)))
            }
            ApiAction::OptimizeMemory {
                profile_id,
                include_manager,
            } => match self.optimize_browser_memory(app, profile_id, include_manager) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
        }
    }
}
