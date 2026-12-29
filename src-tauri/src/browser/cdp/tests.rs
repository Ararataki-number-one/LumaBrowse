use super::{
    client::accept_key,
    maintenance::freeze_targets,
    targets::{CdpTarget, bounded_tabs, is_user_visible_tab_url, session_endpoint},
    transport::endpoint,
};
use std::time::{Duration, Instant};

#[test]
fn discovery_cannot_redirect_commands_to_a_sibling_browser_or_page() {
    let browser = "ws://127.0.0.1:9222/devtools/browser/abc";
    let page = "ws://localhost:9222/devtools/page/def";
    assert!(session_endpoint(9222, browser, None).is_ok());
    assert!(session_endpoint(9222, page, Some("def")).is_ok());
    assert!(session_endpoint(9223, browser, None).is_err());
    assert!(session_endpoint(9223, page, Some("def")).is_err());
    assert!(session_endpoint(9222, page, Some("other")).is_err());
    assert!(session_endpoint(9222, page, None).is_err());
    assert!(session_endpoint(9222, browser, Some("abc")).is_err());
    assert!(session_endpoint(9222, "ws://localhost:9222/devtools/browser/", None).is_err());
}

#[test]
fn freeze_respects_primary_internal_and_closed_pages() {
    let pages = [
        "chrome://settings",
        "http://127.0.0.1:12/dashboard.html",
        "devtools://x",
        "chrome-extension://id/bg",
        "https://a.test",
        "https://b.test",
        "https://closed.test",
    ]
    .map(|url| CdpTarget {
        id: url.into(),
        url: url.into(),
        title: String::new(),
        ws_url: String::new(),
    });
    for (requested, kept, frozen) in [
        (Some("https://b.test"), "https://b.test", "https://a.test"),
        (Some("stale"), "https://a.test", "https://b.test"),
        (None, "https://a.test", "https://b.test"),
    ] {
        let mut calls = vec![];
        let report = freeze_targets(&pages, requested, |t| {
            calls.push(t.id.clone());
            if t.id.contains("closed") {
                return Err("closed".into());
            }
            Ok(())
        });
        assert_eq!(calls, [frozen, "https://closed.test"]);
        assert_eq!(report.kept_target_id.as_deref(), Some(kept));
        assert_eq!(
            (report.total_tabs, report.frozen_count, report.skipped_count),
            (7, 1, 6)
        );
    }
    assert!(
        freeze_targets(&pages[..4], None, |_| panic!())
            .kept_target_id
            .is_none()
    );
    assert_eq!(
        freeze_targets(&pages[..5], None, |_| panic!()).frozen_count,
        0
    );
}

#[tokio::test]
async fn stalled_fanout_has_one_deadline() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    for n in [10, 100] {
        let start = Instant::now();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(1800);
        let out = futures_util::future::join_all(
            (0..n).map(|_| bounded_tabs(port, Duration::from_millis(600), deadline)),
        )
        .await;
        assert!(out.iter().all(Option::is_none));
        println!(
            "PERF stalled_cdp targets={n} elapsed_ms={}",
            start.elapsed().as_millis()
        );
        assert!(start.elapsed() < Duration::from_millis(2200));
    }
}
#[test]
fn rfc6455_handshake_and_endpoint_guard() {
    assert_eq!(
        accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    assert!(endpoint("ws://127.0.0.1:9222/devtools/browser/abc").is_ok());
    assert!(endpoint("ws://192.168.1.5:9222/x").is_err());
    assert!(endpoint("wss://127.0.0.1:9222/x").is_err());
    assert!(is_user_visible_tab_url("https://example.com/shop"));
    assert!(is_user_visible_tab_url("http://127.0.0.1:8080/test"));
    assert!(!is_user_visible_tab_url(
        "devtools://devtools/bundled/inspector.html"
    ));
    assert!(!is_user_visible_tab_url(
        "chrome-extension://abcdef/background.html"
    ));
}
