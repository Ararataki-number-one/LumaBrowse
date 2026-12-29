use super::authorization::{Out, denied};
use super::meter::{Phase, RequestMeter};
use futures_util::stream;
use http_body_util::{BodyExt, StreamBody};
use hyper::Response;
use hyper::body::{Bytes, Frame};
use hyper::header::HeaderValue;
use std::io;
use zeroize::Zeroizing;

/// Only generated IDs and an attempt count travel downstream. Never copy upstream headers.
pub(super) fn with_meta(mut out: Out, id: &str, switches: u32) -> Out {
    let Ok(uuid) = uuid::Uuid::parse_str(id) else {
        return denied(502);
    };
    let Ok(value) = HeaderValue::from_str(&uuid.to_string()) else {
        return denied(502);
    };
    out.headers_mut().insert("x-luma-account-id", value);
    out.headers_mut()
        .insert("x-luma-failover-count", switches.into());
    out
}

pub(super) struct ResponseGuard {
    secrets: [Zeroizing<String>; 2],
    pending: Zeroizing<Vec<u8>>,
}
impl ResponseGuard {
    pub(super) fn new(key: String, token: Zeroizing<String>) -> Self {
        Self {
            secrets: [Zeroizing::new(key), token],
            pending: Zeroizing::default(),
        }
    }
    pub(super) fn exposed(&self, bytes: &[u8]) -> bool {
        self.secrets
            .iter()
            .any(|s| s.is_empty() || bytes.windows(s.len()).any(|part| part == s.as_bytes()))
    }
    // Forward complete events immediately. A transport chunk can split a credential
    // anywhere, so retain only a suffix that could be the start of one.
    pub(super) fn filter(&mut self, mut bytes: Bytes) -> io::Result<Bytes> {
        if !self.pending.is_empty() {
            self.pending.extend_from_slice(&bytes);
            bytes = Bytes::from(std::mem::take(&mut *self.pending));
        }
        if self.exposed(&bytes) {
            return Err(io::Error::other("invalid stream"));
        }
        if bytes.last().is_some_and(u8::is_ascii_graphic) {
            let mut end = bytes.len();
            for s in &self.secrets {
                let start = bytes.len().saturating_sub(s.len() - 1);
                if let Some(i) = (start..end).find(|&i| s.as_bytes().starts_with(&bytes[i..])) {
                    end = i;
                }
            }
            self.pending.extend_from_slice(&bytes[end..]);
            bytes.truncate(end);
        }
        Ok(bytes)
    }

    pub(super) fn stream(self, upstream: reqwest::Response, mut meter: RequestMeter) -> Out {
        meter.phase = Phase::Streaming;
        let status = upstream.status();
        let stream = stream::try_unfold(
            (upstream, self, meter),
            |(mut upstream, mut guard, mut meter)| async move {
                loop {
                    let frame = match upstream.chunk().await {
                        Ok(Some(bytes)) => guard.filter(bytes)?,
                        Ok(None) if !guard.pending.is_empty() => {
                            Bytes::from(std::mem::take(&mut *guard.pending))
                        }
                        Ok(None) => {
                            meter.finish(true);
                            return Ok(None);
                        }
                        Err(_) => return Err(io::Error::other("stream ended")),
                    };
                    if !frame.is_empty() {
                        meter.usage.feed(&frame);
                        return Ok(Some((Frame::data(frame), (upstream, guard, meter))));
                    }
                }
            },
        );
        Response::builder()
            .status(status)
            .header("content-type", "text/event-stream")
            .header("cache-control", "no-store")
            .header("x-accel-buffering", "no")
            .body(BodyExt::boxed_unsync(StreamBody::new(stream)))
            .unwrap_or_else(|_| denied(502))
    }
}
