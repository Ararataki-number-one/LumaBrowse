use super::{AppState, ControlApiStatus};
use crate::automation::control_api::{
    ApiAction, ApiRequest, ControlServer, generate_token, remove_runtime_file, write_runtime_file,
};
use crate::browser::engines::LaunchMode;
use crate::browser::{
    cdp, engine_manager, hibernation, page_automation, rpa, screencast, snapshots,
};
use crate::core::RecoverLock;
use crate::core::model::ProfileConfig;
use crate::core::vault::Result;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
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
        let (port, token) = {
            let mut lib = self.library.write().or_recover();
            lib.prefs.api_enabled = enabled;
            if let Some(p) = port_override {
                if p < 1024 {
                    return Err("API 端口范围为 1024～65535".into());
                }
                lib.prefs.api_port = p;
            }
            if enabled && lib.prefs.api_token.is_empty() {
                lib.prefs.api_token = generate_token()?;
            }
            (lib.prefs.api_port, lib.prefs.api_token.clone())
        };
        self.persist()?;

        // Stop existing server first
        if let Some(old) = self.control_server.lock().or_recover().take() {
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
        let new_token = generate_token()?;
        {
            let mut lib = self.library.write().or_recover();
            lib.prefs.api_token = new_token.clone();
        }
        self.persist()?;
        if let Some(ref srv) = *self.control_server.lock().or_recover() {
            srv.set_token(new_token.clone())?;
            write_runtime_file(&self.data_dir, srv.port(), &new_token)?;
        }
        self.log_activity(app, "info", "已轮换本地 API Token", "");
        Ok(self.control_api_status())
    }

    fn dispatch_api_request(self: &Arc<Self>, app: Option<&AppHandle>, req: ApiRequest) {
        let resp = match req.action {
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
                    let sessions = self.sessions.lock().or_recover();
                    let lib = self.library.read().or_recover();
                    sessions
                        .values()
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
                    self.storage.lock().or_recover().verify_redb_dpapi_health();
                let lib = self.library.read().or_recover();
                let report = crate::core::integrity::inspect_library_integrity(
                    &lib,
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
                        let rep = rpa::run_macro_on_targets(targets, &found, stagger_ms);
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
                        let rep = rpa::run_sync_broadcast(targets, act, humanize);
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
            ApiAction::OptimizeMemory {
                profile_id,
                include_manager,
            } => match self.optimize_browser_memory(app, profile_id, include_manager) {
                Ok(rep) => serde_json::to_value(rep).map_err(|e| (500, e.to_string())),
                Err(e) => Err((500, e.to_string())),
            },
        };
        let _ = req.reply.send(resp);
    }
}
