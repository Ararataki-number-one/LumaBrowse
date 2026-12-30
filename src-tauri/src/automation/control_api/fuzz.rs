//! Exercise the production reader, bearer checks and router using in-memory bytes.
use super::{
    actions::ApiAction,
    auth::Token,
    http::{BODY_LIMIT, HEADER_LIMIT, read_action},
    router::route,
};
use crate::test_cases::CaseRng;
use std::collections::HashSet;

const PORT: u16 = 18080;
const VALID: &str =
    "GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:18080\r\nAuthorization: Bearer test-only\r\n";

#[tokio::test]
async fn fuzz_parsers_control() {
    let key = Token::new("test-only".into());
    let ready = format!("{VALID}Content-Length: 0\r\n\r\n");
    assert!(matches!(
        read_action(&mut ready.as_bytes(), PORT, &key).await,
        Ok(ApiAction::Health)
    ));
    let mut rng = CaseRng::new(0x5500_0c01);
    let mut cases = HashSet::new();
    for i in 0..640 {
        let id = rng.next_u32();
        let head = format!("{VALID}X-Case: {i}-{id}\r\n");
        let (raw, expected) = match i % 20 {
            0 => (
                format!("{head}{}\r\n\r\n", "a".repeat(HEADER_LIMIT + rng.index(32))),
                431,
            ),
            1 => (
                format!(
                    "{head}Content-Length: {}\r\n\r\n",
                    BODY_LIMIT + 1 + rng.index(5000)
                ),
                413,
            ),
            2 => (format!("{head}hOST: localhost\r\n\r\n"), 403),
            3 => (
                format!("{head}aUThorization: Bearer test-only\r\n\r\n"),
                401,
            ),
            4 => (format!("{head}Origin: http://{id}.invalid\r\n\r\n"), 403),
            5 => (
                format!(
                    "{}\r\n",
                    head.replace("127.0.0.1:18080", "localhost.invalid:18080")
                ),
                403,
            ),
            6 => (
                format!("{}\r\n", head.replace("health", &format!("health%{id:X}Z"))),
                400,
            ),
            7 => (
                format!(
                    "{head}X-Owned: {}\r\n\r\n",
                    char::from([0u8, 1, 12, 14, 31, 127][rng.index(6)])
                ),
                400,
            ),
            8 => (
                format!("{head}Content-Length: 0\r\ncontent-length: 0\r\n\r\n"),
                400,
            ),
            9 => (
                format!("{head}Transfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n"),
                400,
            ),
            10 => (format!("{head}Content-Length: -{id}\r\n\r\n"), 400),
            11 => (
                format!("{head}Content-Length: 18446744073709551616{id}\r\n\r\n"),
                400,
            ),
            12 => (
                format!("{}\r\n", head.replace("test-only", "test-mismatch")),
                401,
            ),
            13 => (format!("{}\r\n", head.replace("18080", "18081")), 403),
            14 => (format!("{head}\r\nextra"), 400),
            15 => (format!("{head}X-Truncated: {id}\r"), 400),
            16 => (format!("{head}Content-Length: 1\r\n\r\nx"), 400),
            17 => (format!("{head}X-Space : a\r\n\r\n"), 400),
            18 => (
                format!(
                    "{}Content-Length: 12\r\n\r\n{{}}",
                    head.replace("GET /api/v1/health", "POST /api/v1/profiles")
                ),
                400,
            ),
            _ => (format!("{head}X-Invalid: ?\r\n\r\n"), 400),
        };
        let mut raw = raw.into_bytes();
        if i % 20 == 19 {
            let end = raw.len() - 5;
            raw[end] = 0xf5 + rng.index(11) as u8;
        }
        assert_eq!(
            read_action(&mut raw.as_slice(), PORT, &key).await.err(),
            Some(expected),
            "case {i}"
        );
        assert!(cases.insert(raw));
    }
    println!("LUMA_FUZZ control {}", cases.len());
}

#[test]
fn malformed_scopes_never_expand_to_all_windows() {
    for path in [
        "/api/v1/memory/optimize",
        "/api/v1/telemetry/memory/optimize",
    ] {
        for body in [
            r#"{"id":1}"#,
            r#"{"profileId":0}"#,
            r#"{"profileId":null}"#,
            r#"{"profileId":-1}"#,
            r#"{"profileId":4294967296}"#,
            r#"{"includeManager":null}"#,
        ] {
            assert!(matches!(route("POST", path, body.as_bytes()), Err(400)));
        }
        assert!(matches!(
            route("POST", path, b"{}"),
            Ok(ApiAction::OptimizeMemory {
                profile_id: None,
                include_manager: true
            })
        ));
    }
    for path in ["/api/v1/rpa/run", "/api/v1/sync-broadcast"] {
        for ids in [vec![], vec![0], vec![1, 1], (1..=101).collect()] {
            let body =
                serde_json::json!({"profileIds":ids,"macroId":"test","action":{"type":"reload"}});
            assert!(matches!(
                route("POST", path, body.to_string().as_bytes()),
                Err(400)
            ));
        }
        let ids: Vec<_> = (1..=100).collect();
        let body =
            serde_json::json!({"profileIds":ids,"macroId":"test","action":{"type":"reload"}});
        assert!(route("POST", path, body.to_string().as_bytes()).is_ok());
    }
}

#[tokio::test]
async fn rotation_while_reading_body_rejects_old_authentication() {
    use tokio::io::AsyncWriteExt;
    let key = Token::new("test-only".into());
    let (mut read, mut write) = tokio::io::duplex(256);
    let header = format!(
        "{}Content-Length: 2\r\n\r\n",
        VALID.replace("GET /api/v1/health", "POST /api/v1/memory/optimize")
    );
    write.write_all(header.as_bytes()).await.unwrap();
    let action = read_action(&mut read, PORT, &key);
    tokio::pin!(action);
    tokio::select! {
        biased;
        value = &mut action => panic!("expected more body bytes, got {value:?}"),
        _ = std::future::ready(()) => {}
    }
    key.replace("new-test-token".into()).unwrap();
    write.write_all(b"{}").await.unwrap();
    assert!(matches!(action.await, Err(401)));
}
