use super::authorization::Out;
use super::authorization::authorize;
use super::authorization::denied;
use super::authorization::reply;
use super::authorization::request_model;
use super::cooldown::AccountOutcome;
use super::cooldown::{NETWORK_SWITCH, OVERLOADED};
use super::headers::failure;
use super::headers::header;
use super::headers::rate;
use super::headers::shared_scope;
use super::http::bounded;
use super::http::request;
use super::meter::RequestMeter;
use super::pool::switched;
use super::response::{ResponseGuard, with_meta};
use super::selector::choices;
use super::types::AiAccountEntry;
use super::types::INVALID;
use super::usage::Envelope;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use http_body_util::BodyExt;
use http_body_util::Limited;
use hyper::HeaderMap;
use hyper::Request;
use hyper::body::Bytes;
use hyper::body::Incoming;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

// The permit lives with the downstream Bytes, including slow local readers.
pub(super) static BODY_BUDGET: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(192 * 1024 * 1024);
pub(super) struct BudgetedBody {
    pub(super) bytes: Vec<u8>,
    pub(super) _permit: tokio::sync::SemaphorePermit<'static>,
}
impl AsRef<[u8]> for BudgetedBody {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
pub(super) async fn gateway(
    state: Arc<AppState>,
    req: Request<Incoming>,
    http: reqwest::Client,
) -> Out {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();

    let radar = &state.sync.ai;
    let token = match authorize(radar, &req) {
        Ok(token) => token,
        Err(status) => {
            // Windows resets a connection closed with unread request data. Drain short rejected
            // messages before replying. Never wait for an unbounded or slow unauthenticated body.
            let _ = timeout(
                Duration::from_secs(2),
                Limited::new(req.into_body(), 64 * 1024).collect(),
            )
            .await;
            return denied(status);
        }
    };
    let size = header(req.headers(), "content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(8 * 1024 * 1024);
    if size > 8 * 1024 * 1024 {
        return denied(413);
    }
    let Ok(_request) = BODY_BUDGET.try_acquire_many(size as u32) else {
        return denied(503);
    };
    let Ok(Ok(body)) = timeout(
        Duration::from_secs(15),
        Limited::new(req.into_body(), size).collect(),
    )
    .await
    else {
        return denied(413);
    };
    let bytes = body.to_bytes();
    let model = if method == hyper::Method::POST {
        let Ok(model) = request_model(&bytes) else {
            return denied(400);
        };
        Some(model)
    } else {
        None
    };
    let candidates = || {
        choices(
            &mut radar.pool.write().or_recover(),
            &path,
            model.as_deref(),
        )
    };
    let mut list = candidates().into_iter();
    let mut previous = None;
    let mut last = 503;
    let mut switches = 0;
    let mut tried = std::collections::HashSet::new();
    // A final failure can empty the primary group during this very request.
    // Re-evaluate once, never replaying an attempt on the same credential.
    let mut reselected = false;
    loop {
        let Some(mut a) = list.next() else {
            if previous.is_none() || reselected {
                return denied(last);
            }
            list = candidates().into_iter();
            reselected = true;
            continue;
        };
        if tried.contains(&a.id) {
            continue;
        }
        if !radar.pool.write().or_recover().accounts.iter().any(|x| {
            x.id == a.id
                && x.ready()
                && x.supports(model.as_deref())
                && (x.generation == a.generation || !x.recovery)
        }) {
            continue;
        }
        let _lease = if a.recovery || a.retry_until > 0 {
            let Some(lease) = radar.claim(&a.id) else {
                continue;
            };
            Some(lease)
        } else {
            None
        };
        let target = match a.provider.as_str() {
            "openrouter" => format!("/api{path}"),
            "gemini" => format!("/v1beta/openai{}", path.trim_start_matches("/v1")),
            _ => path.clone(),
        };
        let Ok(mut rq) = request(&http, &a, method.clone(), &target) else {
            return denied(502);
        };
        if method == hyper::Method::POST {
            rq = rq
                .header("content-type", "application/json")
                .body(bytes.clone())
        }
        if previous.is_some() {
            switches += 1;
        }
        tried.insert(a.id.clone());
        let mut meter = RequestMeter::new(state.clone(), a.id.clone(), previous.is_some());
        let guard = ResponseGuard::new(std::mem::take(&mut a.key), token.clone());
        let generation = a.generation;
        let (headers, body) = match forward(rq, &mut a, &mut meter, &guard).await {
            Ok(result) => result,
            Err(err) => {
                meter.finish(false);
                let (status, reason, stop) = match err {
                    AttemptError::Network => {
                        a.transient(NETWORK_SWITCH, None);
                        (502, NETWORK_SWITCH, false)
                    }
                    AttemptError::Switch(status, reason, stop) => (status, reason, stop),
                    AttemptError::Reject(status) => return denied(status),
                };
                last = status;
                a.generation = generation;
                if radar
                    .change(&state, "quota_updated", |p| {
                        let old = p
                            .accounts
                            .iter_mut()
                            .find(|x| x.id == a.id)
                            .ok_or(INVALID)?;
                        AccountOutcome {
                            observed: &a,
                            probe: false,
                        }
                        .merge(old);
                        Ok(())
                    })
                    .is_err()
                {
                    return denied(503);
                }
                if stop {
                    return denied(last);
                }
                previous = Some((a.id.clone(), reason));
                continue;
            }
        };
        let kind = if previous.is_some() {
            "account_switched"
        } else {
            "quota_updated"
        };
        let _ = radar.metrics(&state, kind, |p| {
            let old = p
                .accounts
                .iter_mut()
                .find(|x| x.id == a.id && x.ready())
                .ok_or(INVALID)?;
            if old.generation != a.generation {
                return Ok(());
            }
            old.generation = old.generation.saturating_add(1);
            old.retry_until = 0;
            old.recovery = false;
            old.consecutive_errors = 0;
            old.checked = now_ms();
            old.error.clear();
            rate(old, &headers);
            if let Some((from, reason)) = previous {
                switched(p, &from, &a.id, reason)
            } else {
                p.active = a.id.clone()
            }
            Ok(())
        });
        let out = match body {
            Payload::Json(status, data) => {
                meter.finish(true);
                reply(status, data)
            }
            Payload::Stream(upstream) => guard.stream(upstream, meter),
        };
        return with_meta(out, &a.id, switches);
    }
}

enum Payload {
    Json(u16, Bytes),
    Stream(reqwest::Response),
}
enum AttemptError {
    Network,
    Reject(u16),
    Switch(u16, &'static str, bool),
}

// Only retry before committing a response to the downstream client. Once an SSE
// stream starts, errors terminate it and the meter records an interruption.
async fn forward(
    rq: reqwest::RequestBuilder,
    a: &mut AiAccountEntry,
    meter: &mut RequestMeter,
    guard: &ResponseGuard,
) -> Result<(HeaderMap, Payload), AttemptError> {
    use AttemptError::{Network, Reject, Switch};
    let response = rq.send().await.map_err(|_| Network)?;
    meter.headers_received();
    let status = response.status();
    let h = response.headers().clone();
    if status.is_redirection() {
        return Err(Reject(502));
    }
    if status.is_success()
        && header(&h, "content-type").is_some_and(|c| {
            c.split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
        })
    {
        return Ok((h, Payload::Stream(response)));
    }
    const LIMIT: u64 = 16 * 1024 * 1024;
    let capacity = response.content_length().unwrap_or(LIMIT).min(LIMIT) as usize;
    let permit = BODY_BUDGET
        .try_acquire_many(capacity as u32)
        .map_err(|_| Reject(503))?;
    let buf = bounded(response, capacity).await.map_err(|_| {
        if shared_scope(&h, &Value::Null) {
            Reject(502)
        } else {
            Network
        }
    })?;
    let envelope = serde_json::from_slice::<Envelope>(&buf).ok();
    if let Some(e) = &envelope {
        e.apply(&mut meter.usage);
    }
    // Keep successful large responses on the borrowed projection path.
    let parsed = if !status.is_success() || envelope.is_none() {
        serde_json::from_slice(&buf).unwrap_or_else(|_| {
            if status.as_u16() == 403 {
                json!(String::from_utf8_lossy(&buf[..buf.len().min(4096)]))
            } else {
                Value::Null
            }
        })
    } else if let Some(raw) = envelope.and_then(|e| e.error) {
        json!({"error":serde_json::from_str::<Value>(raw.get()).unwrap_or(Value::Bool(true))})
    } else {
        json!({})
    };
    if let Some(reason) = failure(a, status.as_u16(), &h, &parsed) {
        let code = if !status.is_success() {
            status.as_u16()
        } else if reason == OVERLOADED {
            503
        } else {
            429
        };
        return Err(Switch(code, reason, shared_scope(&h, &parsed)));
    }
    if !status.is_success() {
        return Err(Reject(status.as_u16()));
    }
    if parsed.is_null() || parsed.get("error").is_some_and(|v| !v.is_null()) || guard.exposed(&buf)
    {
        return Err(Reject(502));
    }
    let data = Bytes::from_owner(BudgetedBody {
        bytes: buf,
        _permit: permit,
    });
    Ok((h, Payload::Json(status.as_u16(), data)))
}
