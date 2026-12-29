use super::{AppState, RunningSessionView};
use crate::browser::engines::LaunchMode;
use crate::browser::{cdp, dashboard, hibernation, memory, page_automation, webdriver};
use crate::core::RecoverLock;
use crate::core::model::now;
use crate::core::vault::Result;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

impl AppState {
    pub fn hibernate_profile(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        reason: &str,
    ) -> Result<hibernation::HibernatedProfile> {
        let session = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无需休眠")?;
        let profile_name = self
            .library
            .read()
            .or_recover()
            .get(profile_id)
            .map(|p| p.config.name.clone())
            .unwrap_or_else(|_| format!("窗口 #{profile_id}"));
        let launch_mode = *session.launch_mode.lock().or_recover();
        let mem = memory::sample_memory_telemetry(&[(profile_id, session.pid)]);
        let freed_memory_bytes = mem.profiles.first().map(|p| p.private_bytes).unwrap_or(0);

        let mut urls: Vec<String> = Vec::new();
        match self.resolve_page_backend(profile_id) {
            Ok(page_automation::PageBackend::Cdp(port)) => {
                let list = cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
                    .unwrap_or_else(|_| session.tabs.lock().or_recover().clone());
                for t in list {
                    let u = t.url.trim();
                    if !u.is_empty()
                        && u != "about:blank"
                        && cdp::is_user_visible_tab_url(u)
                        && !dashboard::is_dashboard_url(u)
                        && !urls.iter().any(|x| x == u)
                    {
                        urls.push(u.to_owned());
                    }
                }
            }
            Ok(page_automation::PageBackend::WebDriver { port, session_id }) => {
                let list = webdriver::list_tabs(port, &session_id, Duration::from_secs(2))
                    .unwrap_or_else(|_| session.tabs.lock().or_recover().clone());
                for t in list {
                    let u = t.url.trim();
                    if !u.is_empty() && u != "about:blank" && !urls.iter().any(|x| x == u) {
                        urls.push(u.to_owned());
                    }
                }
            }
            Err(_) => {}
        }

        self.close_profile(app, profile_id)?;
        let entry = hibernation::HibernatedProfile {
            profile_id,
            profile_name: profile_name.clone(),
            hibernated_at: now(),
            urls,
            launch_mode,
            freed_memory_bytes,
            reason: reason.to_owned(),
        };
        let list = hibernation::upsert_hibernated(&self.data_dir, entry.clone())?;
        if let Some(handle) = app {
            let _ = handle.emit("hibernated-updated", &list);
        }
        let mb = (freed_memory_bytes as f64) / (1024.0 * 1024.0);
        self.log_activity(
            app,
            "success",
            format!("已休眠窗口「{profile_name}」并释放 {mb:.0} MB 内存"),
            format!(
                "已保存 {} 个网页标签，点击唤醒可一键秒恢复",
                entry.urls.len()
            ),
        );
        Ok(entry)
    }

    pub fn wake_hibernated_profile(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        profile_id: u32,
        mode_override: Option<LaunchMode>,
    ) -> Result<RunningSessionView> {
        let saved = hibernation::load_hibernated(&self.data_dir)
            .into_iter()
            .find(|p| p.profile_id == profile_id);
        let mode = mode_override
            .or_else(|| saved.as_ref().map(|p| p.launch_mode))
            .unwrap_or(LaunchMode::Visible);
        let urls = saved
            .as_ref()
            .map(|p| p.urls.clone())
            .filter(|urls| !urls.is_empty());
        let view = self.open_profile_with_mode(app, profile_id, mode, urls)?;
        if saved.is_some() {
            hibernation::remove_hibernated(&self.data_dir, profile_id)?;
            if let Some(handle) = app {
                let _ = handle.emit(
                    "hibernated-updated",
                    hibernation::load_hibernated(&self.data_dir),
                );
            }
        }
        Ok(view)
    }

    pub fn hibernate_all_running_profiles(
        &self,
        app: Option<&AppHandle>,
        reason: &str,
    ) -> Result<Vec<hibernation::HibernatedProfile>> {
        let ids = self.running_ids();
        let mut results = Vec::new();
        for pid in ids {
            if let Ok(item) = self.hibernate_profile(app, pid, reason) {
                results.push(item);
            }
        }
        Ok(results)
    }
}
