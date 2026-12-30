//! Desktop companion tools, device status and link diagnostics.

use super::events::tauri_sync_emitter;
use crate::commands::err;
use crate::core::{RecoverLock, context::AppState};
use crate::sync::companions::{self, LaunchInput};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn sync_get_companion_status(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let a = state.inner().clone();
    let (apollo, scrcpy) = tokio::join!(
        tokio::task::spawn_blocking(move || a.sync.companions.apollo()),
        companions::status(&state.data_dir)
    );
    Ok(
        json!({"apollo":apollo.map_err(|_|"检测失败")?,"scrcpy":scrcpy,"recentRemoteControls":*state.sync.companions.recent.lock().or_recover()}),
    )
}

struct InstallSession<'a> {
    companion: &'a companions::Companions,
    _gate: crate::core::transaction::Permit<'a>,
}

impl Drop for InstallSession<'_> {
    fn drop(&mut self) {
        // Remove our own sender before the gate admits another installer.
        self.companion.install.lock().or_recover().take();
    }
}

fn begin_install(
    companion: &companions::Companions,
) -> Result<(InstallSession<'_>, tokio::sync::oneshot::Receiver<()>), String> {
    let gate = companion.install_gate.try_reserve().ok_or("正在安装")?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut lock = companion.install.lock().or_recover();
        if lock.is_some() {
            return Err("正在安装".into());
        }
        *lock = Some(tx);
    }
    Ok((
        InstallSession {
            companion,
            _gate: gate,
        },
        rx,
    ))
}

#[tauri::command]
pub async fn sync_install_scrcpy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let (session, rx) = begin_install(&state.sync.companions)?;
    let result = companions::install(&state.data_dir, tauri_sync_emitter(app), rx).await;
    let cancelled = session.companion.install.lock().or_recover().is_none();
    result.map_err(|_| {
        if cancelled {
            "已取消安装"
        } else {
            "安装失败，请检查网络与官方发行包校验信息"
        }
        .into()
    })
}

#[tauri::command]
pub fn sync_cancel_scrcpy_install(state: State<'_, Arc<AppState>>) {
    let pending = state.sync.companions.install.lock().or_recover().take();
    if let Some(tx) = pending {
        let _ = tx.send(());
    }
}

#[tauri::command]
pub async fn sync_list_adb_devices(state: State<'_, Arc<AppState>>) -> Result<Vec<Value>, String> {
    companions::list(&state.data_dir)
        .await
        .map_err(|_| "读取设备失败，请检查 adb 与 USB 授权".into())
}

#[tauri::command]
pub async fn sync_connect_adb_wireless(
    state: State<'_, Arc<AppState>>,
    host_port: String,
) -> Result<(), String> {
    companions::connect(&state.data_dir, &host_port)
        .await
        .map_err(|_| "连接失败，请检查无线调试地址与端口".into())
}

#[tauri::command]
pub async fn sync_launch_scrcpy(
    state: State<'_, Arc<AppState>>,
    input: LaunchInput,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        companions::launch(&state.data_dir, input)
            .map_err(|_| "未启动投屏，请检查设备、工具与运行模式".into())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn sync_open_external_url(url: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        companions::open_url(&url).map_err(|_| "未打开外部地址".into())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn sync_run_diagnostics(
    state: State<'_, Arc<AppState>>,
    node_id: Option<String>,
    reset: Option<bool>,
) -> Result<Value, String> {
    crate::sync::diagnostics::run(state.inner(), node_id.as_deref(), reset.unwrap_or(false))
        .await
        .map_err(|_| "诊断失败，请先启动并配对互联节点".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelled_installer_retains_gate_until_cleanup() {
        let companion = companions::Companions::default();
        let (first, received) = begin_install(&companion).unwrap();
        assert!(begin_install(&companion).is_err());
        let pending = companion.install.lock().unwrap().take().unwrap();
        pending.send(()).unwrap();
        received.await.unwrap();
        assert!(begin_install(&companion).is_err());
        drop(first);
        let (next, received) = begin_install(&companion).unwrap();
        drop(next);
        assert!(received.await.is_err());
        assert!(companion.install.lock().unwrap().is_none());
    }
}
