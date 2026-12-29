//! Loopback target discovery with bounded fan-out across browser profiles.
use super::transport::{TIMEOUT, discover_with_timeout, endpoint};
use crate::core::vault::Result;
use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpTarget {
    pub id: String,
    pub title: String,
    pub url: String,
    pub ws_url: String,
}

pub fn is_user_visible_tab_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    !u.starts_with("devtools://") && !u.starts_with("chrome-extension://")
}

// A discovery response belongs to one local browser. A different loopback
// port can refer to another session, even when both URLs are syntactically valid.
pub(super) fn session_endpoint(port: u16, url: &str, page_id: Option<&str>) -> Result<()> {
    let (actual_port, path) = endpoint(url)?;
    let id = if page_id.is_some() {
        path.strip_prefix("devtools/page/")
    } else {
        path.strip_prefix("devtools/browser/")
    };
    if actual_port != port
        || !id.is_some_and(|value| {
            !value.is_empty()
                && !value.contains(['/', '?'])
                && page_id.is_none_or(|expected| expected == value)
        })
    {
        return Err("CDP 连接与窗口或标签页不匹配".into());
    }
    Ok(())
}

// Hold a global permit in the blocking closure, including after an RPC
// timeout. No timed-out caller can oversubscribe the blocking pool.
pub(crate) async fn bounded_tabs(
    port: u16,
    per_target: Duration,
    deadline: tokio::time::Instant,
) -> Option<Vec<CdpTarget>> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    if tokio::time::Instant::now() >= deadline {
        return None;
    }
    tokio::time::timeout_at(deadline, async {
        let permit = SLOTS.acquire().await.ok()?;
        let remaining = deadline.checked_duration_since(tokio::time::Instant::now())?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            list_page_targets_with_timeout(port, per_target.min(remaining)).ok()
        })
        .await
        .ok()
        .flatten()
    })
    .await
    .ok()
    .flatten()
}

pub fn list_page_targets_with_timeout(port: u16, timeout: Duration) -> Result<Vec<CdpTarget>> {
    let data = discover_with_timeout(port, "/json/list", timeout)?;
    Ok(data
        .as_array()
        .ok_or("无效的 CDP 页面列表")?
        .iter()
        .filter(|v| v["type"] == "page")
        .filter_map(|v| {
            let ws_url = v["webSocketDebuggerUrl"].as_str()?;
            let id = v["id"].as_str()?;
            session_endpoint(port, ws_url, Some(id)).ok()?;
            Some(CdpTarget {
                id: id.into(),
                title: v["title"].as_str().unwrap_or_default().into(),
                url: v["url"].as_str().unwrap_or_default().into(),
                ws_url: ws_url.into(),
            })
        })
        .collect())
}

pub fn list_page_targets(port: u16) -> Result<Vec<CdpTarget>> {
    list_page_targets_with_timeout(port, TIMEOUT)
}

pub fn browser_ws_url_with_timeout(port: u16, timeout: Duration) -> Result<String> {
    let data = discover_with_timeout(port, "/json/version", timeout)?;
    let url = data["webSocketDebuggerUrl"]
        .as_str()
        .ok_or("缺少 CDP 调试地址")?;
    session_endpoint(port, url, None)?;
    Ok(url.into())
}

pub fn browser_ws_url(port: u16) -> Result<String> {
    browser_ws_url_with_timeout(port, TIMEOUT)
}
