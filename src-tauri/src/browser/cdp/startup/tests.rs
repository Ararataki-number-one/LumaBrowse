use super::Delivery;
use std::time::Instant;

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
