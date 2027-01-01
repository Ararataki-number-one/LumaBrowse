//! Target selection and one-shot page capture.
use crate::browser::{
    cdp::{self, CdpTarget, Client},
    webdriver,
};
use crate::core::vault::Result;
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageScreenshot {
    pub profile_id: u32,
    pub target_id: String,
    pub url: String,
    pub title: String,
    pub format: String,
    pub data_base64: String,
}

// Move the payload out of the decoded message without copying its base64 bytes.
pub(super) fn take_data(message: &mut Value) -> Option<String> {
    match message.get_mut("data")?.take() {
        Value::String(data) if !data.is_empty() => Some(data),
        _ => None,
    }
}

pub(super) fn requested_target(
    targets: Vec<CdpTarget>,
    target_id: Option<&str>,
) -> Result<CdpTarget> {
    let requested = target_id.filter(|id| !id.trim().is_empty());
    targets
        .into_iter()
        .find(|target| {
            cdp::is_user_visible_tab_url(&target.url) && requested.is_none_or(|id| id == target.id)
        })
        .ok_or_else(|| "指定网页标签已关闭或无法观察".into())
}

pub(super) fn select_target(port: u16, target_id: Option<&str>) -> Result<CdpTarget> {
    requested_target(cdp::list_page_targets(port)?, target_id)
}

/// One-shot JPEG screenshot capture over local loopback CDP (works for Headless, Stealth, and Visible).
pub fn capture_screenshot(
    profile_id: u32,
    port: u16,
    target_id: Option<&str>,
    quality: u8,
) -> Result<PageScreenshot> {
    let target = select_target(port, target_id)?;
    let mut client = Client::open(&target.ws_url)?;
    let _ = client.call("Page.enable", json!({}));
    let mut reply = client.call(
        "Page.captureScreenshot",
        json!({
            "format": "jpeg",
            "quality": quality.clamp(30, 95),
            "fromSurface": true,
        }),
    )?;
    let data = take_data(&mut reply).ok_or("CDP 截图返回为空")?;
    Ok(PageScreenshot {
        profile_id,
        target_id: target.id,
        url: target.url,
        title: target.title,
        format: "jpeg".into(),
        data_base64: data,
    })
}

/// One-shot PNG screenshot capture over Servo loopback W3C WebDriver.
pub fn capture_webdriver_screenshot(
    profile_id: u32,
    port: u16,
    session_id: &str,
    target_id: Option<&str>,
) -> Result<PageScreenshot> {
    if let Some(tid) = target_id.filter(|s| !s.trim().is_empty()) {
        webdriver::switch_window(port, session_id, tid)?;
    }
    let data = webdriver::screenshot_png_base64(port, session_id, Duration::from_secs(6))?;
    let url = webdriver::get_url(port, session_id, Duration::from_secs(2)).unwrap_or_default();
    let title = webdriver::get_title(port, session_id, Duration::from_secs(2)).unwrap_or_default();
    let handle = webdriver::current_handle(port, session_id, Duration::from_secs(2))
        .unwrap_or_else(|_| "servo-main".into());
    Ok(PageScreenshot {
        profile_id,
        target_id: handle,
        url,
        title,
        format: "png".into(),
        data_base64: data,
    })
}
