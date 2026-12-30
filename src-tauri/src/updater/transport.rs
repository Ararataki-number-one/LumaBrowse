use super::policy::validate_update_url;
use super::types::MAX_MANIFEST_BYTES;
use super::types::MAX_REDIRECT_HOPS;
use super::types::UPDATE_USER_AGENT;
use crate::core::vault::Result;
use crate::network::proxy_bridge::ProxyBridge;
use std::time::Duration;

pub(crate) struct BridgeGuard(Option<ProxyBridge>);

impl Drop for BridgeGuard {
    fn drop(&mut self) {
        if let Some(b) = self.0.take() {
            b.shutdown();
        }
    }
}

pub(crate) fn build_updater_http_client(
    connect_timeout_secs: u64,
    total_timeout_secs: Option<u64>,
) -> Result<(reqwest::Client, BridgeGuard)> {
    // Route through short-lived ProxyBridge::start("") so production automatically follows
    // Windows System Proxy while loopback 127.0.0.1 requests bypass system proxy cleanly!
    let bridge = ProxyBridge::start("")?;
    let local_url = bridge.local_url();
    let guard = BridgeGuard(Some(bridge));
    let proxy = reqwest::Proxy::all(local_url)?;
    let mut builder = reqwest::Client::builder()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(connect_timeout_secs))
        .user_agent(UPDATE_USER_AGENT);
    if let Some(secs) = total_timeout_secs {
        builder = builder.timeout(Duration::from_secs(secs));
    }
    let client = builder.build()?;
    Ok((client, guard))
}

pub(super) async fn get_following_whitelisted_redirects(
    client: &reqwest::Client,
    initial_url: &str,
    allow_test_loopback: bool,
    accept_header: Option<&str>,
) -> Result<reqwest::Response> {
    let mut current = validate_update_url(initial_url, allow_test_loopback)?;
    for _hop in 0..=MAX_REDIRECT_HOPS {
        let mut req = client.get(current.clone());
        if let Some(acc) = accept_header {
            req = req.header(reqwest::header::ACCEPT, acc);
        }
        let resp = req.send().await.map_err(reqwest::Error::without_url)?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("更新重定向响应缺少 Location")?;
            super::policy::validate_raw_path(loc)?;
            let next = current.join(loc).map_err(|_| "更新重定向目标地址无效")?;
            current = validate_update_url(next.as_str(), allow_test_loopback)?;
            continue;
        }
        if !status.is_success() {
            return Err(format!("更新服务器返回 HTTP {}", status.as_u16()).into());
        }
        return Ok(resp);
    }
    Err("更新地址重定向次数超过安全上限（最多 5 次）".into())
}

pub(super) async fn fetch_text_limited(
    client: &reqwest::Client,
    url: &str,
    allow_test_loopback: bool,
    accept: Option<&str>,
) -> Result<String> {
    let mut resp =
        get_following_whitelisted_redirects(client, url, allow_test_loopback, accept).await?;
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(reqwest::Error::without_url)? {
        if buf.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err("更新清单响应体积超出安全上限".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8(buf).map_err(|_| "更新清单不是有效的 UTF-8 文本")?)
}
