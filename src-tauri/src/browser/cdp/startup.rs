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
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    #[test]
    fn only_all_confirmed_pages_consume_a_restore() {
        let urls = [
            "about:blank".into(),
            "http://localhost/a".into(),
            "http://localhost/b".into(),
        ];
        let ok = json!({"result":{"frameId":"page"}});
        for last in [
            Some(ok.clone()),
            Some(json!({"result":{"frameId":"page","errorText":"net::ERR_FAILED"}})),
            Some(json!({"error":{"code":-1}})),
            None,
        ] {
            let outcome = Cell::new(None);
            {
                let mut delivery = Delivery::new(&urls, |success| outcome.set(Some(success)));
                delivery.confirmed(); // initial about:blank is registered
                delivery.sent(3, None);
                delivery.sent(5, None);
                assert!(!delivery.reply(4, &ok));
                assert!(delivery.reply(5, &ok));
                assert!(!delivery.reply(5, &ok));
                assert_eq!(outcome.get(), None);
                if let Some(ref msg) = last {
                    assert!(delivery.reply(3, msg));
                }
            }
            assert_eq!(outcome.get(), Some(last.as_ref() == Some(&ok)));
        }
    }

    #[test]
    fn timed_out_delivery_cannot_confirm_late() {
        let outcome = Cell::new(None);
        let mut delivery = Delivery::new(&["http://localhost".into()], |ok| outcome.set(Some(ok)));
        delivery.sent(8, None);
        delivery.deadline = Instant::now();
        assert!(!delivery.reply(8, &json!({"result":{"frameId":"page"}})));
        assert_eq!(outcome.get(), Some(false));
    }

    #[test]
    fn wake_requires_matching_document_and_navigation_in_either_order() {
        for status in [200, 304, 403, 502] {
            for response_first in [false, true] {
                let outcome = Cell::new(None);
                let mut tracker =
                    Delivery::new(&["http://localhost/".into()], |ok| outcome.set(Some(ok)));
                tracker.sent(9, Some("s"));
                let nav = json!({"result":{"frameId":"main", "loaderId":"L"}});
                let resp = json!({"sessionId":"s","params":{"type":"Document", "loaderId":"L","response":{"status":status}}});
                tracker.response(&json!({"sessionId":"s","params":{"type":"Document", "loaderId":"child","response":{"status":500}}}));
                if response_first {
                    tracker.response(&resp);
                } else {
                    assert!(tracker.reply(9, &nav));
                }
                assert_eq!(outcome.get(), None);
                if response_first {
                    assert!(tracker.reply(9, &nav));
                } else {
                    tracker.response(&resp);
                }
                assert_eq!(outcome.get(), Some(status < 400));
            }
        }
    }
}
