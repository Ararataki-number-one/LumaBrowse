//! Routing, token rotation, failure handling and server shutdown tests.

use super::{actions::ApiAction, http::TIMEOUT, router::route, server::ControlServer};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::{Duration, Instant},
};

fn req(port: u16, line: &str, headers: &str, body: &str) -> (u16, Value) {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    write!(
        s,
        "{line} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, data) = out.split_once("\r\n\r\n").unwrap();
    (
        head.split_whitespace().nth(1).unwrap().parse().unwrap(),
        serde_json::from_str(data).unwrap(),
    )
}

#[test]
fn control_errors_redact_sensitive_fields_and_reject_duplicate_headers() {
    let server = ControlServer::start(0, "token".into(), |req| {
        let _ = req.reply.send(Err((409, "api_key=private".into())));
    })
    .unwrap();
    let head = "Host: localhost\r\nAuthorization: Bearer token\r\n";
    let (status, error) = req(server.port(), "GET /api/v1/health", head, "");
    assert_eq!(status, 409);
    assert!(!error.to_string().contains("private"));
    for (extra, status) in [
        ("Host: localhost", 403),
        ("Authorization: Bearer token", 401),
        ("Content-Length: 0", 400),
        ("Transfer-Encoding: chunked", 400),
    ] {
        assert_eq!(
            req(
                server.port(),
                "GET /api/v1/health",
                &format!("{head}{extra}\r\n"),
                ""
            )
            .0,
            status
        );
    }
}

#[test]
fn align_geo_requires_explicit_boolean_to_probe() {
    use ApiAction::AlignProfileGeo;
    let path = "/api/v1/profiles/42/align-geo";
    for body in [b"".as_slice(), b"{}", br#"{"probeIfMissing":false}"#] {
        assert!(matches!(
            route("POST", path, body),
            Ok(AlignProfileGeo {
                id: 42,
                probe_if_missing: false
            })
        ));
    }
    assert!(matches!(
        route("POST", path, br#"{"probeIfMissing":true}"#),
        Ok(AlignProfileGeo {
            id: 42,
            probe_if_missing: true
        })
    ));
    for bad in [
        br#"{"probeIfMissing":"true"}"#.as_slice(),
        br#"{"profileId":42}"#,
        b"null",
        br#"{"probeIfMissing":null}"#,
    ] {
        assert!(matches!(route("POST", path, bad), Err(400)));
    }
    assert!(matches!(route("GET", path, b""), Err(405)));
}

#[test]
fn maintenance_routes_keep_the_requested_scope() {
    use ApiAction::*;
    assert!(matches!(
        route("GET", "/api/v1/memory/breakdown", b""),
        Ok(MemoryBreakdown {
            force_refresh: false
        })
    ));
    assert!(matches!(
        route("GET", "/api/v1/memory/breakdown/fresh", b""),
        Ok(MemoryBreakdown {
            force_refresh: true
        })
    ));
    assert!(matches!(
        route("GET", "/api/v1/telemetry/memory/fresh", b""),
        Ok(MemoryTelemetry {
            force_refresh: true
        })
    ));
    assert!(matches!(
        route("GET", "/api/v1/telemetry/memory", b""),
        Ok(MemoryTelemetry {
            force_refresh: false
        })
    ));
    assert!(route("POST", "/api/v1/memory/breakdown", b"{}").is_err());
    let cache = "/api/v1/maintenance/cache-clean";
    let freeze = "/api/v1/profiles/42/tabs/freeze-inactive";
    assert!(matches!(
        route("POST", cache, br#"{"profileId":7}"#),
        Ok(CleanCaches {
            profile_id: Some(7)
        })
    ));
    for bad in [
        br#"{"id":7}"#.as_slice(),
        br#"{"profileId":0}"#,
        br#"{"profileId":"7"}"#,
    ] {
        assert!(matches!(route("POST", cache, bad), Err(400)));
    }
    assert!(matches!(route("GET", cache, b""), Err(404)));
    assert!(
        matches!(route("POST",freeze,br#"{"keepTargetId":"primary"}"#), Ok(FreezeInactiveTabs {id:42,keep_target_id:Some(id)}) if id=="primary")
    );
    assert!(matches!(
        route("POST", freeze, b""),
        Ok(FreezeInactiveTabs {
            id: 42,
            keep_target_id: None
        })
    ));
    for path in [
        "/api/v1/memory/optimize",
        "/api/v1/telemetry/memory/optimize",
    ] {
        assert!(matches!(
            route("POST", path, br#"{"profileId":42,"includeManager":false}"#),
            Ok(OptimizeMemory {
                profile_id: Some(42),
                include_manager: false
            })
        ));
    }
}

#[test]
fn shutdown_wakes_idle_and_saturated_listener() {
    for count in [0, 8] {
        let server = ControlServer::start(0, "tok1".into(), |_| {}).unwrap();
        let clients: Vec<_> = (0..count)
            .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap())
            .collect();
        let started = Instant::now();
        server.shutdown();
        assert!(started.elapsed() < Duration::from_secs(3));
        drop(clients);
    }
}

#[tokio::test]
async fn dispatch_deadline_retains_capacity_until_worker_returns() {
    use super::http::dispatch_bounded;
    use std::sync::{Arc, Mutex, atomic::AtomicBool, mpsc};
    use tokio::sync::Semaphore;
    let workers = Arc::new(Semaphore::new(1));
    let stop = Arc::new(AtomicBool::new(false));
    let (release, wait) = mpsc::sync_channel(1);
    let wait = Mutex::new(wait);
    let (observed, result) = mpsc::sync_channel(1);
    let blocked = Arc::new(move |req: super::ApiRequest| {
        let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(4));
        let _ = observed.send(req.budget.cancelled());
    });
    let response = dispatch_bounded(
        ApiAction::Health,
        stop.clone(),
        blocked,
        workers.clone(),
        Duration::from_millis(350),
    )
    .await;
    assert!(matches!(response, Err(504)));
    assert_eq!(workers.available_permits(), 0);
    let response = dispatch_bounded(
        ApiAction::Health,
        stop.clone(),
        Arc::new(|_| unreachable!()),
        workers.clone(),
        TIMEOUT,
    )
    .await;
    assert!(matches!(response, Err(503)));
    release.send(()).unwrap();
    assert!(result.recv_timeout(Duration::from_secs(2)).unwrap());
    let permit = tokio::time::timeout(Duration::from_secs(2), workers.acquire())
        .await
        .unwrap()
        .unwrap();
    drop(permit);
    let response = dispatch_bounded(
        ApiAction::Health,
        stop,
        Arc::new(|req| {
            let _ = req.reply.send(Ok(json!({"ok":true})));
        }),
        workers,
        TIMEOUT,
    )
    .await;
    assert!(matches!(response, Ok(Ok(_))));
}

#[test]
fn enforces_host_origin_bearer_and_rotation() {
    let srv = ControlServer::start(0, "tok1".into(), |r| {
        let _ = r.reply.send(Ok(json!({"ok": true})));
    })
    .unwrap();
    let p = srv.port();
    assert_eq!(
        req(p, "GET /api/v1/health", "Host: localhost\r\n", "").0,
        401
    );
    assert_eq!(
        req(
            p,
            "GET /api/v1/health",
            "Host: evil.test\r\nAuthorization: Bearer tok1\r\n",
            ""
        )
        .0,
        403
    );
    assert_eq!(
        req(
            p,
            "GET /api/v1/health",
            "Host: localhost\r\nOrigin: https://evil.test\r\nAuthorization: Bearer tok1\r\n",
            ""
        )
        .0,
        403
    );
    assert_eq!(
        req(
            p,
            "GET /api/v1/health",
            "Host: localhost\r\nAuthorization: Bearer tok1\r\n",
            ""
        )
        .0,
        200
    );
    srv.set_token("tok2".into()).unwrap();
    assert_eq!(
        req(
            p,
            "GET /api/v1/health",
            "Host: localhost\r\nAuthorization: Bearer tok1\r\n",
            ""
        )
        .0,
        401
    );
    assert_eq!(
        req(
            p,
            "GET /api/v1/health",
            "Host: localhost\r\nAuthorization: Bearer tok2\r\n",
            ""
        )
        .0,
        200
    );
    srv.shutdown();
}
