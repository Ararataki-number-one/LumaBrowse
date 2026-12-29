//! Track only the initial deferred navigations. A socket close, negative reply
//! or timeout must not turn a partially restored window into a successful wake.
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) fn accepted(reply: &Value) -> bool {
    reply.get("error").is_none()
        && reply["result"]["frameId"].is_string()
        && reply["result"]["errorText"]
            .as_str()
            .is_none_or(str::is_empty)
        && reply["result"]["isDownload"] != true
}

// Page.navigate can acknowledge a browser-generated error page or a proxy
// HTTP 502. For wake only, correlate the main document response by loader ID.
// Never keep URLs, request headers or response bodies in the tracker.
#[derive(Default)]
struct Response {
    loader: Option<String>,
    seen: HashMap<String, bool>,
}

pub(super) struct Delivery<F: FnOnce(bool)> {
    remaining: usize,
    ids: HashMap<u32, Option<String>>,
    responses: HashMap<String, Response>,
    finish: Option<F>,
    deadline: Instant,
}

impl<F: FnOnce(bool)> Delivery<F> {
    pub fn new(urls: &[String], finish: F) -> Self {
        let remaining = urls.len();
        let mut delivery = Self {
            remaining,
            ids: HashMap::new(),
            responses: HashMap::new(),
            finish: Some(finish),
            deadline: Instant::now() + Duration::from_secs(12),
        };
        if remaining == 0 {
            delivery.resolve(true);
        }
        delivery
    }

    fn resolve(&mut self, ok: bool) {
        if let Some(finish) = self.finish.take() {
            self.ids.clear();
            self.responses.clear();
            finish(ok);
        }
    }

    pub fn active(&self) -> bool {
        self.finish.is_some()
    }

    pub fn sent(&mut self, id: u32, session: Option<&str>) {
        if self.finish.is_some() {
            if let Some(sid) = session {
                self.responses.insert(sid.to_owned(), Response::default());
            }
            self.ids.insert(id, session.map(str::to_owned));
        }
    }

    pub fn confirmed(&mut self) {
        self.expire();
        if self.active() {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.resolve(true);
            }
        }
    }

    fn match_response(&mut self, sid: &str) {
        let Some(ok) = self
            .responses
            .get(sid)
            .and_then(|r| r.seen.get(r.loader.as_ref()?))
            .copied()
        else {
            return;
        };
        self.responses.remove(sid);
        if ok {
            self.confirmed();
        } else {
            self.failed();
        }
    }

    pub fn response(&mut self, msg: &Value) {
        let params = &msg["params"];
        if params["type"] != "Document" {
            return;
        }
        let (Some(sid), Some(loader), Some(status)) = (
            msg["sessionId"].as_str(),
            params["loaderId"].as_str(),
            params["response"]["status"].as_f64(),
        ) else {
            return;
        };
        let Some(entry) = self.responses.get_mut(sid) else {
            return;
        };
        if entry.seen.len() >= 32 {
            self.failed();
            return;
        }
        entry
            .seen
            .insert(loader.to_owned(), (200.0..400.0).contains(&status));
        self.match_response(sid);
    }

    pub fn reply(&mut self, id: u32, msg: &Value) -> bool {
        self.expire();
        let Some(session) = self.ids.remove(&id) else {
            return false;
        };
        if !accepted(msg) {
            self.resolve(false);
        } else if let Some(sid) = session {
            if let Some(loader) = msg["result"]["loaderId"].as_str()
                && let Some(entry) = self.responses.get_mut(&sid)
            {
                entry.loader = Some(loader.to_owned());
                self.match_response(&sid);
            } else {
                self.failed();
            }
        } else {
            self.confirmed();
        }
        true
    }

    pub fn expire(&mut self) {
        if self.finish.is_some() && Instant::now() >= self.deadline {
            self.resolve(false);
        }
    }

    pub fn failed(&mut self) {
        self.resolve(false);
    }
}

impl<F: FnOnce(bool)> Drop for Delivery<F> {
    fn drop(&mut self) {
        self.failed();
    }
}

#[cfg(test)]
mod tests;
