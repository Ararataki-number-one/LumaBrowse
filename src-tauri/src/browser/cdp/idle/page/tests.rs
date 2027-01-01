use super::{
    CdpTarget, FreezeState, Observation, lifecycle_reply, observation, ordinary, verify_address,
};
use serde_json::{Value, json};

#[test]
fn lifecycle_rejection_is_distinct_from_a_missing_confirmation() {
    assert_eq!(
        lifecycle_reply(Some(&json!({"result":{}}))),
        FreezeState::Frozen
    );
    assert_eq!(
        lifecycle_reply(Some(&json!({"error":{"code":-32000}}))),
        FreezeState::Watching
    );
    assert_eq!(lifecycle_reply(None), FreezeState::Unconfirmed);
    assert_eq!(
        lifecycle_reply(Some(&json!({"error":{}}))),
        FreezeState::Unconfirmed
    );
}

#[test]
fn inspect_only_web_pages_on_the_expected_endpoint() {
    let mut target = CdpTarget {
        id: "a".into(),
        title: String::new(),
        url: "https://a.test/".into(),
        ws_url: "ws://127.0.0.1:4321/devtools/page/a".into(),
    };
    assert!(ordinary(&target));
    assert!(verify_address(4321, &target).is_ok());
    assert!(verify_address(4322, &target).is_err());
    target.id = "b".into();
    assert!(verify_address(4321, &target).is_err());
    for url in [
        "about:blank",
        "chrome://settings",
        "devtools://x",
        "chrome-extension://id/",
        "file:///file",
        "http://127.0.0.1:1234/dashboard.html",
    ] {
        target.url = url.into();
        assert!(!ordinary(&target));
    }
}

#[test]
fn missing_or_ambiguous_probes_are_never_eligible() {
    let probe = |value| observation(&json!({"result":{"value":value}}), "doc");
    for value in [
        Value::Null,
        json!("hidden"),
        json!([0, 0]),
        json!([3, -1]),
        json!([3]),
    ] {
        assert_eq!(probe(value), Observation::Busy);
    }
    assert_eq!(probe(json!("visible")), Observation::Visible);
    assert!(matches!(probe(json!([2, 45])), Observation::Hidden(_)));
    assert_eq!(
        observation(
            &json!({"exceptionDetails":{},"result":{"value":[2,45]}}),
            "doc"
        ),
        Observation::Busy
    );
}

#[test]
fn collection_requires_unambiguous_quiet_document() {
    let ready = |value: Value, hidden| {
        super::collection_ready(
            &json!({"result":{"value":value}}),
            hidden,
            std::time::Duration::from_secs(60),
        )
    };
    for v in [Value::Null, json!(-1), json!(false), json!("60000")] {
        assert!(!ready(v, false));
    }
    assert!(ready(json!(0), false));
    assert!(!ready(json!(59999), true));
    assert!(ready(json!(60000), true));
    assert!(!super::collection_ready(
        &json!({"exceptionDetails":{},"result":{"value":2000}}),
        false,
        std::time::Duration::ZERO
    ));
}

#[test]
fn unsupported_stalled_and_closed_collectors_never_resend() -> crate::core::Result<()> {
    use crate::browser::loopback::ReplyReader;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let server = TcpListener::bind(("127.0.0.1", 0))?;
    let timeout = Duration::from_secs(2);
    for response in [Some(r#"{"id":1,"error":{"code":-32601}}"#), None, Some("")] {
        let socket = ReplyReader::connect(server.local_addr()?.port(), timeout)?;
        let (mut peer, _) = server.accept()?;
        peer.set_read_timeout(Some(timeout))?;
        socket.get_ref().set_nonblocking(true)?;
        let mut page = super::Page {
            client: super::Client { socket, id: 0 },
            context: 1,
            loader: String::new(),
        };
        assert!(page.submit_collection());
        // A single short, masked client frame contains exactly one GC request.
        let mut header = [0u8; 6];
        peer.read_exact(&mut header)?;
        assert_eq!(header[0], 0x81);
        assert!((128..254).contains(&header[1]));
        let mut bytes = vec![0; usize::from(header[1] & 127)];
        peer.read_exact(&mut bytes)?;
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte ^= header[2 + index % 4];
        }
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes)?,
            json!({"id":1,"method":"HeapProfiler.collectGarbage","params":{}})
        );
        match response {
            Some("") => peer.shutdown(std::net::Shutdown::Write)?,
            Some(reply) => {
                peer.write_all(&[0x81, reply.len() as u8])?;
                peer.write_all(reply.as_bytes())?;
            }
            None => {}
        }
        let start = Instant::now();
        page.finish_collection();
        assert!(start.elapsed() < timeout);
        assert_eq!(peer.read(&mut [0u8; 1])?, 0);
    }
    Ok(())
}
