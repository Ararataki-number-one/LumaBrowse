use crate::browser::{
    cdp,
    cookies::{self, ProfileCookiesView},
};
use crate::commands::err;
use crate::core::state::AppState;
use serde::Serialize;
use std::fs;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieParsePreview {
    pub format: String,
    pub count: usize,
    pub domains: Vec<(String, usize)>,
    pub sample_names: Vec<String>,
}

#[tauri::command]
pub fn preview_import_cookies(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    raw_text: String,
    default_domain: String,
) -> Result<CookieParsePreview, String> {
    let fallback_domain = if default_domain.trim().is_empty() {
        state
            .library
            .read()
            .unwrap()
            .get(profile_id)
            .map(|p| p.config.home.clone())
            .unwrap_or_default()
    } else {
        default_domain
    };
    let (format, items) = cookies::parse(&raw_text, &fallback_domain).map_err(err)?;
    Ok(CookieParsePreview {
        format,
        count: items.len(),
        domains: cookies::domain_summary(&items),
        sample_names: items.iter().take(6).map(|c| c.name.clone()).collect(),
    })
}

#[tauri::command]
pub fn list_profile_cookies(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<ProfileCookiesView, String> {
    let port = state
        .sessions
        .lock()
        .unwrap()
        .get(&profile_id)
        .and_then(|s| s.cdp_port);
    if let Some(p) = port {
        let items = cdp::get_cookies(p).map_err(err)?;
        Ok(cookies::view_from_items(profile_id, true, &items))
    } else {
        let items = cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default();
        Ok(cookies::view_from_items(profile_id, false, &items))
    }
}

#[tauri::command]
pub fn import_profile_cookies(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    raw_text: String,
    default_domain: String,
) -> Result<usize, String> {
    let fallback_domain = if default_domain.trim().is_empty() {
        state
            .library
            .read()
            .unwrap()
            .get(profile_id)
            .map(|p| p.config.home.clone())
            .unwrap_or_default()
    } else {
        default_domain
    };
    let (_, items) = cookies::parse(&raw_text, &fallback_domain).map_err(err)?;
    let port = state
        .sessions
        .lock()
        .unwrap()
        .get(&profile_id)
        .and_then(|s| s.cdp_port);
    let count = if let Some(p) = port {
        cdp::set_cookies(p, &items).map_err(err)?
    } else {
        cookies::stage_pending(&state.data_dir, profile_id, &items).map_err(err)?;
        items.len()
    };
    state.log_activity(
        Some(&app),
        "success",
        format!("已为窗口 #{profile_id} 导入 {count} 条 Cookie"),
        if port.is_some() {
            "实时 CDP 注入"
        } else {
            "DPAPI 暂存，下次打开自动写入"
        },
    );
    Ok(count)
}

#[tauri::command]
pub fn export_profile_cookies(
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
    format: String,
    dest_path: String,
) -> Result<usize, String> {
    let port = state
        .sessions
        .lock()
        .unwrap()
        .get(&profile_id)
        .and_then(|s| s.cdp_port);
    let items = if let Some(p) = port {
        cdp::get_cookies(p).map_err(err)?
    } else {
        cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default()
    };
    let output = match format.as_str() {
        "netscape" => cookies::to_netscape(&items),
        _ => cookies::to_json(&items),
    };
    fs::write(&dest_path, output).map_err(err)?;
    Ok(items.len())
}

#[tauri::command]
pub fn clear_profile_cookies(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: u32,
) -> Result<(), String> {
    let port = state
        .sessions
        .lock()
        .unwrap()
        .get(&profile_id)
        .and_then(|s| s.cdp_port);
    if let Some(p) = port {
        cdp::clear_cookies(p).map_err(err)?;
    }
    cookies::clear_pending(&state.data_dir, profile_id);
    state.log_activity(
        Some(&app),
        "info",
        format!("已清空窗口 #{profile_id} Cookie"),
        "",
    );
    Ok(())
}
