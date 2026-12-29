//! Conversion between the local cookie store and CDP storage commands.
use super::tabs::{browser_client, page_client};
use crate::browser::cookies::CookieItem;
use crate::core::vault::Result;
use serde_json::json;

pub fn get_cookies(port: u16) -> Result<Vec<CookieItem>> {
    let mut client = browser_client(port)?;
    let mut reply = client
        .call("Storage.getCookies", json!({}))
        .or_else(|_| client.call("Network.getAllCookies", json!({})))
        .or_else(|_| page_client(port)?.call("Network.getAllCookies", json!({})))?;
    let mut items: Vec<CookieItem> = serde_json::from_value(reply["cookies"].take())?;
    for item in &mut items {
        item.expires = item.expires.filter(|v| *v > 0.);
        item.same_site = match item.same_site.as_str() {
            "Strict" => "strict",
            "None" => "none",
            _ => "lax",
        }
        .into();
    }
    Ok(items)
}

pub fn set_cookies(port: u16, items: &[CookieItem]) -> Result<usize> {
    let mut cookies = Vec::with_capacity(items.len());
    for mut item in items.iter().cloned() {
        item.normalize()?;
        let same_site = match item.same_site.as_str() {
            "none" => "None",
            "strict" => "Strict",
            _ => "Lax",
        };
        let mut param = json!({
            "name": item.name,
            "value": item.value,
            "path": item.path,
            "httpOnly": item.http_only,
            "secure": item.secure,
            "sameSite": same_site
        });
        if item.domain.starts_with('.') {
            param["domain"] = json!(item.domain);
        } else {
            let scheme = if item.secure { "https" } else { "http" };
            param["url"] = json!(format!("{scheme}://{}/", item.domain));
        }
        if let Some(expires) = item.expires {
            param["expires"] = json!(expires);
        }
        cookies.push(param);
    }
    let reply = browser_client(port)?.call("Storage.setCookies", json!({"cookies": cookies}))?;
    if !reply.is_object() || reply["success"] == false {
        return Err("CDP 未确认 Cookie 写入".into());
    }
    Ok(items.len())
}

pub fn clear_cookies(port: u16) -> Result<()> {
    browser_client(port)?.call("Storage.clearCookies", json!({}))?;
    Ok(())
}
