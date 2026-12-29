use super::headers::header;
use super::types::INVALID;
use super::types::Radar;
use super::types::Result;
use crate::core::RecoverLock;
use http_body_util::BodyExt;
use http_body_util::Full;
use http_body_util::combinators::UnsyncBoxBody;
use hyper::Request;
use hyper::Response;
use hyper::body::Bytes;
use hyper::body::Incoming;
use serde::Deserialize;
use serde_json::json;
use zeroize::Zeroizing;

pub(super) type Out = Response<UnsyncBoxBody<Bytes, std::io::Error>>;
pub(super) fn reply(status: u16, data: impl Into<Bytes>) -> Out {
    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .header("Cache-Control", "no-store")
        .body(
            Full::new(data.into())
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .unwrap_or_else(|_| {
            Response::new(
                Full::new(Bytes::new())
                    .map_err(|never| match never {})
                    .boxed_unsync(),
            )
        })
}
pub(super) fn denied(status: u16) -> Out {
    reply(
        status,
        json!({"error":{"message":"Gateway request unavailable","status":status}}).to_string(),
    )
}
pub(super) fn authorize(
    radar: &Radar,
    req: &Request<Incoming>,
) -> std::result::Result<Zeroizing<String>, u16> {
    let method = req.method();
    let path = req.uri().path();
    if req.uri().authority().is_some()
        || req.uri().query().is_some()
        || req.headers().contains_key("origin")
        || !matches!(
            (method.as_str(), path),
            ("GET", "/v1/models")
                | (
                    "POST",
                    "/v1/chat/completions" | "/v1/responses" | "/v1/messages"
                )
        )
    {
        return Err(404);
    }
    {
        let p = radar.pool.lock().or_recover();
        let h = req.headers();
        if p.token.is_empty()
            || h.get_all("authorization").iter().count() != 1
            || !header(h, "authorization").is_some_and(|v| {
                crate::sync::node::constant_time_eq(
                    v.as_bytes(),
                    Zeroizing::new(format!("Bearer {}", p.token)).as_bytes(),
                )
            })
        {
            return Err(401);
        }
        if !header(h, "host").is_some_and(|v| {
            v == format!("127.0.0.1:{}", p.port) || v == format!("localhost:{}", p.port)
        }) {
            return Err(403);
        }
        Ok(Zeroizing::new(p.token.clone()))
    }
}
#[derive(Deserialize)]
pub(super) struct ModelOnly<'a> {
    #[serde(borrow)]
    pub(super) model: Option<&'a serde_json::value::RawValue>,
}
pub(super) fn request_model(bytes: &[u8]) -> Result<String> {
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(INVALID);
    }
    let body: ModelOnly = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    Ok(body
        .model
        .and_then(|m| serde_json::from_str::<String>(m.get()).ok())
        .unwrap_or_default())
}
