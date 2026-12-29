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

#[tauri::command]
pub async fn sync_install_scrcpy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let slot = &state.sync.companions.install;
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut lock = slot.lock().or_recover();
        if lock.is_some() {
            return Err("正在安装".into());
        }
        *lock = Some(tx);
    }
    let result = companions::install(&state.data_dir, tauri_sync_emitter(app), rx).await;
    let cancelled = slot.lock().or_recover().take().is_none();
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
    if let Some(tx) = state.sync.companions.install.lock().or_recover().take() {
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
