use super::types::AiAccountEntry;
use super::types::INVALID;
use super::types::NETWORK;
use super::types::Result;
use std::time::Duration;

pub(super) fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| NETWORK)
}
pub(super) fn request(
    http: &reqwest::Client,
    a: &AiAccountEntry,
    method: reqwest::Method,
    path: &str,
) -> Result<reqwest::RequestBuilder> {
    let r = http.request(method, format!("{}{path}", a.base));
    let api_key = || {
        let mut value = reqwest::header::HeaderValue::from_str(&a.key).map_err(|_| INVALID)?;
        value.set_sensitive(true);
        Ok::<_, &'static str>(value)
    };
    Ok(match a.provider.as_str() {
        "anthropic" => r
            .header("x-api-key", api_key()?)
            .header("anthropic-version", "2023-06-01"),
        "gemini" if path == "/v1beta/models" => r.header("x-goog-api-key", api_key()?),
        _ => r.bearer_auth(&a.key),
    })
}
pub(super) async fn bounded(mut r: reqwest::Response, cap: usize) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| NETWORK)? {
        if b.len() + chunk.len() > cap {
            return Err(NETWORK);
        }
        b.extend_from_slice(&chunk)
    }
    Ok(b)
}
