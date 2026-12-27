use super::authorization::Out;
use super::authorization::authorize;
use super::authorization::denied;
use super::authorization::reply;
use super::authorization::request_model;
use super::cooldown::AccountOutcome;
use super::headers::failure;
use super::headers::header;
use super::headers::rate;
use super::http::bounded;
use super::http::request;
use super::meter::Phase;
use super::meter::RequestMeter;
use super::pool::switched;
use super::selector::choices;
use super::types::INVALID;
use super::types::NETWORK;
use super::usage::Envelope;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use futures_util::StreamExt;
use futures_util::stream;
use http_body_util::BodyExt;
use http_body_util::Limited;
use http_body_util::StreamBody;
use hyper::Request;
use hyper::Response;
use hyper::body::Bytes;
use hyper::body::Frame;
use hyper::body::Incoming;
use serde::Deserialize;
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
    match authorize(radar, &req) {
        Ok(()) => (),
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
    let list = choices(&mut radar.pool.lock().or_recover(), &path, model.as_deref());
    let mut previous = None;
    let mut last = 503;
    for mut a in list {
        if previous.is_some() && a.status != "ready" {
            continue;
        }
        if !radar
            .pool
            .lock()
            .or_recover()
            .accounts
            .iter()
            .any(|x| x.id == a.id && x.ready() && (x.generation == a.generation || !x.recovery))
        {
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
        let mut meter = RequestMeter::new(state.clone(), a.id.clone(), previous.is_some());
        let sent = rq.send().await;
        meter.header_ms = Some(meter.elapsed_ms());
        let Ok(resp) = sent else {
            let _ = radar.change(&state, "quota_updated", |p| {
                let x = p
                    .accounts
                    .iter_mut()
                    .find(|x| x.id == a.id && x.ready())
                    .ok_or(INVALID)?;
                if x.generation != a.generation {
                    return Ok(());
                }
                x.generation = x.generation.saturating_add(1);
                x.error = NETWORK.into();
                x.status = "error".into();
                x.checked = now_ms();
                Ok(())
            });
            return denied(502);
        };
        meter.phase = Phase::HeadersReceived;
        let status = resp.status();
        let h = resp.headers().clone();
        if status.is_redirection() {
            return denied(502);
        }
        let sse = status.is_success()
            && header(&h, "content-type").is_some_and(|c| c.starts_with("text/event-stream"));
        let mut non_stream = None;
        let mut stream_response = Some(resp);
        if !sse {
            let Some(response) = stream_response.take() else {
                return denied(502);
            };
            let capacity = response
                .content_length()
                .unwrap_or(16 * 1024 * 1024)
                .min(16 * 1024 * 1024) as usize;
            let Ok(permit) = BODY_BUDGET.try_acquire_many(capacity as u32) else {
                return denied(503);
            };
            let Ok(buf) = bounded(response, capacity).await else {
                return denied(502);
            };
            let envelope = serde_json::from_slice::<Envelope>(&buf).ok();
            if let Some(e) = &envelope {
                e.apply(&mut meter.usage)
            }
            let error = envelope.as_ref().and_then(|e| e.error);
            let parsed = if let Some(raw) = error {
                #[derive(Deserialize)]
                struct ErrorFields {
                    code: Option<String>,
                    #[serde(rename = "type")]
                    kind: Option<String>,
                    scope: Option<String>,
                }
                if let Ok(f) = serde_json::from_str::<ErrorFields>(raw.get()) {
                    json!({"error":{"code":f.code,"type":f.kind,"scope":f.scope}})
                } else {
                    json!({"error":true})
                }
            } else if envelope.is_some() {
                json!({})
            } else {
                serde_json::from_slice(&buf).unwrap_or_default()
            };
            meter.finish(true);
            let generation = a.generation;
            if let Some(reason) = failure(&mut a, status.as_u16(), &h, &parsed) {
                a.generation = generation;
                last = if status.is_success() {
                    429
                } else {
                    status.as_u16()
                };
                let id = a.id.clone();
                if radar
                    .change(&state, "quota_updated", |p| {
                        let old = p.accounts.iter_mut().find(|x| x.id == id).ok_or(INVALID)?;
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
                let scope = parsed["error"]["scope"]
                    .as_str()
                    .or_else(|| header(&h, "x-ratelimit-scope"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(
                    scope.as_str(),
                    "global" | "shared" | "organization" | "project" | "workspace"
                ) {
                    return denied(last);
                }
                previous = Some((id, reason));
                continue;
            }
            if !status.is_success()
                || parsed.is_null()
                || a.key.is_empty()
                || buf.windows(a.key.len()).any(|w| w == a.key.as_bytes())
                || parsed.get("error").is_some_and(|v| !v.is_null())
            {
                return denied(if status.is_success() {
                    502
                } else {
                    status.as_u16()
                });
            }

            non_stream = Some(Bytes::from_owner(BudgetedBody {
                bytes: buf,
                _permit: permit,
            }))
        }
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
            old.checked = now_ms();
            old.error.clear();
            rate(old, &h);
            if let Some((from, reason)) = previous {
                switched(p, &from, &a.id, reason)
            } else {
                p.active = a.id.clone()
            }
            Ok(())
        });
        if let Some(data) = non_stream {
            return reply(status.as_u16(), data);
        }
        meter.phase = Phase::Streaming;
        let Some(response) = stream_response else {
            return denied(502);
        };
        let mut upstream = response.bytes_stream();
        let stream = stream::poll_fn(move |cx| {
            use std::task::Poll;
            match upstream.poll_next_unpin(cx) {
                Poll::Ready(Some(Ok(bytes))) => {
                    meter.usage.feed(&bytes);
                    Poll::Ready(Some(Ok(Frame::data(bytes))))
                }
                Poll::Ready(Some(Err(_))) => {
                    meter.finish(false);
                    Poll::Ready(Some(Err(std::io::Error::other("stream ended"))))
                }
                Poll::Ready(None) => {
                    meter.finish(true);
                    Poll::Ready(None)
                }
                Poll::Pending => Poll::Pending,
            }
        });
        return Response::builder()
            .status(status)
            .header("content-type", "text/event-stream")
            .header("cache-control", "no-store")
            .body(BodyExt::boxed_unsync(StreamBody::new(stream)))
            .unwrap_or_else(|_| denied(502));
    }
    denied(last)
}
