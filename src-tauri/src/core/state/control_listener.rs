//! Keep the listener, runtime discovery file and persisted opt-in in sync.
use super::{AppState, ControlApiStatus};
use crate::automation::control_api::{
    ControlServer, generate_token, remove_runtime_file, write_runtime_file,
};
use crate::core::{RecoverLock, Result, model::Preferences};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::AppHandle;
use zeroize::Zeroizing;

#[derive(PartialEq)]
struct Settings {
    enabled: bool,
    port: u16,
    token: Zeroizing<String>,
}

impl Settings {
    fn read(prefs: &Preferences) -> Self {
        Self {
            enabled: prefs.api_enabled,
            port: prefs.api_port,
            token: Zeroizing::new(prefs.api_token.clone()),
        }
    }
    fn apply(&self, prefs: &mut Preferences) {
        prefs.api_enabled = self.enabled;
        prefs.api_port = self.port;
        prefs.api_token.clone_from(&self.token);
    }
}

impl AppState {
    pub fn control_api_status(&self) -> ControlApiStatus {
        let (enabled, configured, has_token) = {
            let lib = self.library.read().or_recover();
            (
                lib.prefs.api_enabled,
                lib.prefs.api_port,
                !lib.prefs.api_token.is_empty(),
            )
        };
        let server = self.control_server.lock().or_recover();
        let port = server.as_ref().map_or(configured, ControlServer::port);
        ControlApiStatus {
            enabled,
            running: server.is_some(),
            port,
            endpoint: format!("http://127.0.0.1:{port}/api/v1"),
            has_token,
        }
    }

    fn store_control_settings(&self, before: &Settings, next: &Settings) -> Result<()> {
        if before == next {
            return Ok(());
        }
        self.commit_library_import(|library| {
            next.apply(&mut library.prefs);
            Ok(())
        })
    }

    pub fn start_or_stop_control_api(
        self: &Arc<Self>,
        app: Option<AppHandle>,
        enabled: bool,
        port_override: Option<u16>,
    ) -> Result<ControlApiStatus> {
        let _writer = self.control_writer.reserve();
        if self.force_quit.load(Ordering::Acquire) {
            return Err("管理器正在退出".into());
        }
        let before = Settings::read(&self.library.read().or_recover().prefs);
        let port = port_override.unwrap_or(before.port);
        if port < 1024 {
            return Err("API 端口范围为 1024～65535".into());
        }
        let token = if enabled && before.token.is_empty() {
            Zeroizing::new(generate_token()?)
        } else {
            before.token.clone()
        };
        let next = Settings {
            enabled,
            port,
            token,
        };
        let running = self
            .control_server
            .lock()
            .or_recover()
            .as_ref()
            .map(ControlServer::port);

        // Bind the replacement first. A busy new port must not turn off
        // the existing endpoint, change its saved address or drop its key.
        let admitted = Arc::new(AtomicBool::new(false));
        let replacement = if enabled && running != Some(port) {
            let owner = Arc::downgrade(self);
            let app = app.clone();
            let ready = admitted.clone();
            Some(ControlServer::start(
                port,
                next.token.to_string(),
                move |req| {
                    if ready.load(Ordering::Acquire)
                        && let Some(state) = owner.upgrade()
                        && !state.force_quit.load(Ordering::Acquire)
                    {
                        state.dispatch_api_request(app.as_ref(), req);
                    }
                },
            )?)
        } else {
            None
        };

        if enabled {
            write_runtime_file(&self.data_dir, port, &next.token)?;
        }
        if let Err(error) = self.store_control_settings(&before, &next) {
            if enabled {
                if let Some(old) = running {
                    write_runtime_file(&self.data_dir, old, &before.token)?;
                } else {
                    remove_runtime_file(&self.data_dir);
                }
            }
            return Err(error);
        }
        if enabled {
            if let Some(server) = replacement {
                let old = self.control_server.lock().or_recover().replace(server);
                admitted.store(true, Ordering::Release);
                drop(old);
            }
            self.log_activity(
                app.as_ref(),
                "success",
                "本地控制 API 已启动",
                format!("http://127.0.0.1:{port}/api/v1"),
            );
        } else {
            self.stop_listener();
            self.log_activity(app.as_ref(), "info", "本地控制 API 已关闭", "");
        }
        Ok(self.control_api_status())
    }

    pub fn rotate_control_api_token(&self, app: Option<&AppHandle>) -> Result<ControlApiStatus> {
        let _writer = self.control_writer.reserve();
        if self.force_quit.load(Ordering::Acquire) {
            return Err("管理器正在退出".into());
        }
        let before = Settings::read(&self.library.read().or_recover().prefs);
        let next = Settings {
            enabled: before.enabled,
            port: before.port,
            token: Zeroizing::new(generate_token()?),
        };
        let port = self
            .control_server
            .lock()
            .or_recover()
            .as_ref()
            .map(ControlServer::port);
        if let Some(port) = port {
            write_runtime_file(&self.data_dir, port, &next.token)?;
        }
        if let Err(error) = self.store_control_settings(&before, &next) {
            if let Some(port) = port {
                write_runtime_file(&self.data_dir, port, &before.token)?;
            }
            return Err(error);
        }
        if let Some(server) = self.control_server.lock().or_recover().as_ref() {
            server.set_token(next.token.to_string())?;
        }
        self.log_activity(app, "info", "已轮换本地 API Token", "");
        Ok(self.control_api_status())
    }

    fn stop_listener(&self) {
        let server = self.control_server.lock().or_recover().take();
        remove_runtime_file(&self.data_dir);
        drop(server);
    }

    pub(super) fn stop_control_server(&self) {
        let _writer = self.control_writer.reserve();
        self.stop_listener();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        net::{Ipv4Addr, TcpListener},
    };

    #[test]
    fn busy_port_or_publication_failure_preserves_active_listener_and_preferences() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let busy = occupied.local_addr()?.port();
        let selected = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let file = root.join("control_api.json");
        assert!(
            state
                .start_or_stop_control_api(None, true, Some(busy))
                .is_err()
        );
        assert!(!state.control_api_status().enabled);
        assert!(!file.exists());
        state.start_or_stop_control_api(None, true, Some(selected))?;
        let original = fs::read(&file)?;
        assert!(
            state
                .start_or_stop_control_api(None, true, Some(busy))
                .is_err()
        );
        let current = state.control_api_status();
        assert!(current.enabled && current.running && current.port == selected);
        assert_eq!(
            state.storage.with(|db| db.load_library())?.prefs.api_port,
            selected
        );
        assert!(original == fs::read(&file)?);
        state.start_or_stop_control_api(None, true, Some(selected))?;
        fs::remove_file(&file)?;
        fs::create_dir(&file)?;
        let previous = Settings::read(&state.library.read().or_recover().prefs);
        assert!(state.rotate_control_api_token(None).is_err());
        assert!(previous == Settings::read(&state.library.read().or_recover().prefs));
        fs::remove_dir(&file)?;
        state.rotate_control_api_token(None)?;
        assert!(original != fs::read(&file)?);
        state.shutdown_all();
        assert!(!file.exists());
        assert!(!state.control_api_status().running);
        assert!(state.start_or_stop_control_api(None, true, None).is_err());
        assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, selected)).is_ok());
        drop(state);
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
}
