use super::{AppState, LiveBrowser, RunningSessionView};
use crate::browser::engines::LaunchMode;
use crate::browser::{cdp, dashboard, hibernation, memory, webdriver};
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
        self.hibernate_session(app, &session, reason, None)
    }

    pub(super) fn hibernate_session(
        &self,
        app: Option<&AppHandle>,
        session: &Arc<LiveBrowser>,
        reason: &str,
        idle_revision: Option<u64>,
    ) -> Result<hibernation::HibernatedProfile> {
        let profile_id = session.profile_id;
        if !session.alive.load(std::sync::atomic::Ordering::Acquire) {
            return Err("窗口已退出，无法休眠".into());
        }
        let eligible = || {
            idle_revision.is_none_or(|revision| {
                super::reclaim::is_background(session)
                    && self.ai_activity.while_unattended(profile_id, |r| r) == Some(revision)
            })
        };
        if !eligible() {
            return Err("窗口已恢复活动，已取消自动休眠".into());
        }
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

        // Read only the captured session. Resolving the profile ID again
        // could select the endpoint of a replacement process.
        let observed = if let Some(port) = session.cdp_port {
            cdp::list_page_targets_with_timeout(port, Duration::from_millis(800)).ok()
        } else if let Some(port) = session.webdriver_port {
            let id = session.webdriver_session.lock().or_recover().clone();
            id.and_then(|id| webdriver::list_tabs(port, &id, Duration::from_secs(2)).ok())
        } else {
            None
        };
        let tabs = observed
            .filter(|tabs| !tabs.is_empty())
            .unwrap_or_else(|| session.tabs.lock().or_recover().clone());
        if tabs.is_empty() && (session.cdp_port.is_some() || session.webdriver_port.is_some()) {
            return Err("尚未取得标签页列表，窗口保持运行".into());
        }
        let mut urls = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for tab in &tabs {
            let url = tab.url.trim();
            if !url.is_empty()
                && url != "about:blank"
                && cdp::is_user_visible_tab_url(url)
                && !dashboard::is_dashboard_url(url)
                && seen.insert(url)
            {
                urls.push(url.to_owned());
            }
        }

        let entry = hibernation::HibernatedProfile {
            profile_id,
            profile_name: profile_name.clone(),
            hibernated_at: now(),
            urls,
            launch_mode,
            freed_memory_bytes,
            reason: reason.to_owned(),
        };
        let mut list = Vec::new();
        self.close_profile_if(app, profile_id, Some(session), || {
            if !eligible() {
                return Err("窗口已恢复活动，已取消自动休眠".into());
            }
            list = hibernation::upsert_hibernated(&self.data_dir, entry.clone())?;
            Ok(())
        })?;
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
        let saved = hibernation::load_checked(&self.data_dir)?
            .into_iter()
            .find(|p| p.profile_id == profile_id);
        let mode = mode_override
            .or_else(|| saved.as_ref().map(|p| p.launch_mode))
            .unwrap_or(LaunchMode::Visible);
        let urls = saved
            .as_ref()
            .map(|p| p.urls.clone())
            .filter(|urls| !urls.is_empty());
        let view = self.launch_profile(app, profile_id, mode, urls, saved.is_some())?;
        let consumed = if let Some(entry) = saved {
            let _gate = self.cache_gate.reserve();
            let current = self
                .sessions
                .lock()
                .or_recover()
                .get(&profile_id)
                .is_some_and(|s| {
                    s.pid == view.pid
                        && s.cdp_port == view.cdp_port
                        && s.alive.load(std::sync::atomic::Ordering::Acquire)
                });
            current && hibernation::complete_wake(&self.data_dir, &entry)?
        } else {
            false
        };
        if consumed && let Some(handle) = app {
            let _ = handle.emit(
                "hibernated-updated",
                hibernation::load_hibernated(&self.data_dir),
            );
        }
        Ok(view)
    }

    pub fn hibernate_all_running_profiles(
        &self,
        app: Option<&AppHandle>,
        reason: &str,
    ) -> Result<Vec<hibernation::HibernatedProfile>> {
        let mut results = Vec::new();
        let mut failure = None;
        for session in self.session_snapshot() {
            match self.hibernate_session(app, &session, reason, None) {
                Ok(item) => results.push(item),
                Err(error) => failure = Some(error),
            }
        }
        if results.is_empty()
            && let Some(error) = failure
        {
            return Err(error);
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::browser;
    use super::*;
    use std::{fs, sync::atomic::Ordering};

    #[test]
    fn failed_hibernation_keeps_session_live_and_retry_restores_the_list() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let current = browser(1, 0);
        current.tabs.lock().or_recover().push(cdp::CdpTarget {
            id: "1".into(),
            url: "https://example.test/kept".into(),
            title: String::new(),
            ws_url: String::new(),
        });
        state
            .sessions
            .lock()
            .or_recover()
            .insert(1, current.clone());
        let path = root.join("hibernated.json");
        fs::write(&path, b"[{")?;
        assert!(state.hibernate_profile(None, 1, "test").is_err());
        assert!(current.alive.load(Ordering::Acquire));
        assert!(state.running_ids().contains(&1));
        assert_eq!(fs::read(&path)?, b"[{");
        fs::remove_file(&path)?;
        let saved = state.hibernate_profile(None, 1, "retry")?;
        assert_eq!(saved.urls, ["https://example.test/kept"]);
        assert_eq!(hibernation::load_checked(&root)?, [saved]);
        assert!(!current.alive.load(Ordering::Acquire));
        drop(state);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn late_hibernation_cannot_close_a_replacement_session() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let first = browser(1, 0);
        let next = browser(1, 0);
        state.sessions.lock().or_recover().insert(1, first.clone());
        let result = state.close_profile_if(None, 1, Some(&first), || {
            state
                .sessions
                .try_lock()
                .map_err(|_| "session lock held during I/O")?
                .insert(1, next.clone());
            Ok(())
        });
        assert!(result.is_err());
        assert!(
            state
                .close_profile_if(None, 1, Some(&first), || panic!("stale checkpoint"))
                .is_err()
        );
        assert!(
            state
                .sessions
                .lock()
                .or_recover()
                .get(&1)
                .is_some_and(|s| Arc::ptr_eq(s, &next))
        );
        assert!(next.alive.load(Ordering::Acquire));
        state.close_profile(None, 1)?;
        drop(state);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
