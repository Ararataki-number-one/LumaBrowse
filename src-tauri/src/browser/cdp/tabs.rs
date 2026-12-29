//! Page and browser management over the local control channel.
use super::{
    client::Client,
    startup,
    targets::{CdpTarget, browser_ws_url, list_page_targets},
};
use crate::core::vault::Result;
use serde_json::json;

pub(super) fn page_client(port: u16) -> Result<Client> {
    let pages = list_page_targets(port)?;
    Client::open(&pages.first().ok_or("没有可用的 CDP 页面")?.ws_url)
}

pub(super) fn browser_client(port: u16) -> Result<Client> {
    browser_ws_url(port)
        .and_then(|url| Client::open(&url))
        .or_else(|_| page_client(port))
}

pub(super) fn create_blank_target(client: &mut Client, background: bool) -> Result<String> {
    let reply = client.call(
        "Target.createTarget",
        json!({"url":"about:blank", "background":background}),
    )?;
    Ok(reply["targetId"]
        .as_str()
        .ok_or("创建标签页失败")?
        .to_owned())
}

pub fn create_tab(port: u16, url: &str) -> Result<CdpTarget> {
    // A separate navigation observes the auto-attach barrier on the new page.
    let id = create_blank_target(&mut browser_client(port)?, false)?;
    let mut tab = list_page_targets(port)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or("新标签页已关闭")?;
    if url != "about:blank" {
        let mut page = Client::open(&tab.ws_url)?;
        let result = page.call("Page.navigate", json!({"url":url}))?;
        if !startup::accepted(&json!({"result":result})) {
            return Err("新标签页导航失败".into());
        }
        tab.url = url.to_owned();
    }
    Ok(tab)
}

pub fn activate_tab(port: u16, target_id: &str) -> Result<()> {
    browser_client(port)?.call("Target.activateTarget", json!({"targetId": target_id}))?;
    Ok(())
}

pub fn close_tab(port: u16, target_id: &str) -> Result<()> {
    browser_client(port)?.call("Target.closeTarget", json!({"targetId": target_id}))?;
    Ok(())
}

pub fn close_browser(port: u16) -> Result<()> {
    close_browser_if_running(port, || true)
}

/// Recheck the original child after connecting, before writing a close command.
pub(crate) fn close_browser_if_running(port: u16, running: impl FnOnce() -> bool) -> Result<()> {
    let mut client = browser_client(port)?;
    if running() {
        client.call("Browser.close", json!({}))?;
    }
    Ok(())
}
