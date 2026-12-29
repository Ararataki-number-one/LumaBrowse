use crate::accounts::{self, PlatformAccount, PlatformAccountView, TotpPreview};
use crate::browser::{cdp, win32_layout};
use crate::commands::err;
use crate::core::RecoverLock;
use crate::core::{model::now, state::AppState};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use tauri::{AppHandle, State};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAccountInput {
    pub id: Option<String>,
    pub profile_id: u32,
    pub platform: String,
    pub url: String,
    pub username: String,
    pub password: Option<String>,
    pub totp_secret: Option<String>,
    pub keep_password: Option<bool>,
    pub keep_totp: Option<bool>,
    pub note: String,
}

#[tauri::command]
pub fn list_accounts(state: State<'_, Arc<AppState>>) -> Vec<PlatformAccountView> {
    state
        .library
        .read()
        .or_recover()
        .accounts
        .iter()
        .map(|a| a.masked())
        .collect()
}

#[tauri::command]
pub async fn save_account(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input: PlatformAccountInput,
) -> Result<PlatformAccountView, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let acc = PlatformAccount {
            id: input.id.unwrap_or_default(),
            profile_id: input.profile_id,
            platform: input.platform,
            url: input.url,
            username: input.username,
            password: input.password.unwrap_or_default(),
            totp_secret: input.totp_secret.unwrap_or_default(),
            note: input.note,
            updated: 0,
            updated_ms: 0,
        };
        let saved = state
            .library
            .write()
            .or_recover()
            .save_account(
                acc,
                input.keep_password.unwrap_or(true),
                input.keep_totp.unwrap_or(true),
            )
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "save_account");
        state.log_activity(
            Some(&app),
            "success",
            format!("已加密保存平台账号「{}」", saved.platform),
            &saved.username,
        );
        Ok(saved.masked())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn batch_save_accounts(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    inputs: Vec<PlatformAccountInput>,
) -> Result<Vec<PlatformAccountView>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let raw_accounts: Vec<PlatformAccount> = inputs
            .into_iter()
            .map(|input| PlatformAccount {
                id: input.id.unwrap_or_default(),
                profile_id: input.profile_id,
                platform: input.platform,
                url: input.url,
                username: input.username,
                password: input.password.unwrap_or_default(),
                totp_secret: input.totp_secret.unwrap_or_default(),
                note: input.note,
                updated: 0,
                updated_ms: 0,
            })
            .collect();
        let saved = state
            .library
            .write()
            .or_recover()
            .batch_save_accounts(raw_accounts)
            .map_err(err)?;
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "batch_save_accounts");
        state.log_activity(
            Some(&app),
            "success",
            format!("单事务批量加密保存 {} 条平台账号", saved.len()),
            "Windows DPAPI 硬件级加密",
        );
        Ok(saved.iter().map(|a| a.masked()).collect())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn delete_account(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state.library.write().or_recover().delete_account(&id);
        state.persist().map_err(err)?;
        state.emit_state_changed(Some(&app), "delete_account");
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn copy_account_password(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let password = {
            let lib = state.library.read().or_recover();
            let acc = lib
                .accounts
                .iter()
                .find(|a| a.id == id)
                .ok_or("找不到指定平台账号")?;
            if acc.password.is_empty() {
                return Err("该账号未保存密码".into());
            }
            acc.password.clone()
        };
        win32_layout::set_sensitive_clipboard(&password).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn preview_account_totp(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<TotpPreview, String> {
    let secret = {
        let lib = state.library.read().or_recover();
        let acc = lib
            .accounts
            .iter()
            .find(|a| a.id == id)
            .ok_or("找不到指定平台账号")?;
        if acc.totp_secret.is_empty() {
            return Err("该账号未配置 2FA 密钥".into());
        }
        acc.totp_secret.clone()
    };
    accounts::totp_code(&secret, now()).map_err(err)
}

#[tauri::command]
pub async fn batch_preview_totp(
    state: State<'_, Arc<AppState>>,
    ids: Vec<String>,
) -> Result<BTreeMap<String, TotpPreview>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let wanted: HashSet<String> = ids.into_iter().collect();
        let ts = now();
        let lib = state.library.read().or_recover();
        let mut out = BTreeMap::new();
        for acc in &lib.accounts {
            if !wanted.is_empty() && !wanted.contains(&acc.id) {
                continue;
            }
            if !acc.totp_secret.is_empty()
                && let Ok(preview) = accounts::totp_code(&acc.totp_secret, ts)
            {
                out.insert(acc.id.clone(), preview);
            }
        }
        out
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn copy_account_totp(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<TotpPreview, String> {
    let preview = preview_account_totp(state, id)?;
    tokio::task::spawn_blocking(move || {
        win32_layout::set_sensitive_clipboard(&preview.code).map_err(err)?;
        Ok(preview)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn open_account_in_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let (profile_id, url) = {
            let lib = state.library.read().or_recover();
            let acc = lib
                .accounts
                .iter()
                .find(|a| a.id == id)
                .ok_or("找不到指定平台账号")?;
            if acc.profile_id == 0 {
                return Err("该平台账号尚未关联浏览器窗口".into());
            }
            if acc.url.is_empty() {
                return Err("该平台账号未填写登录网址".into());
            }
            (acc.profile_id, acc.url.clone())
        };
        let session = state.open_profile(Some(&app), profile_id).map_err(err)?;
        if let Some(port) = session.cdp_port {
            // Wait up to 8s for cold-started Chromium CDP to become reachable before opening login URL.
            for _ in 0..55 {
                if cdp::browser_ws_url(port).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            let tab = cdp::create_tab(port, &url).map_err(err)?;
            let _ = cdp::activate_tab(port, &tab.id);
        }
        Ok(())
    })
    .await
    .map_err(err)?
}
