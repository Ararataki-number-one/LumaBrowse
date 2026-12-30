//! In-memory protocol fixtures for the local bridge. Nothing is dialled.
use super::{
    connect::allowed_address,
    dashboard_adapter::{extract_query_param, match_local_dashboard_request},
    http_head::{Body, Head},
    http_request::Request,
    limits::MAX_HEAD,
    socks5::read_reply,
};
use crate::test_cases::CaseRng;
use std::{collections::HashSet, io};

const OWN: u16 = 18081;
fn parse(raw: &[u8]) -> io::Result<Request> {
    let request = Request::parse(Head::read(&mut &*raw)?)?;
    request.check_destination(OWN)?;
    Ok(request)
}

#[test]
fn fuzz_parsers_proxy() {
    let mut rng = CaseRng::new(0x5500_1930);
    let mut inputs = HashSet::new();
    assert!(matches!(parse(b"POST http://fixture.invalid/ HTTP/1.1\r\nHost: fixture.invalid:80\r\nContent-Length: 2\r\n\r\n").unwrap().body, Body::Length(2)));
    assert!(parse(b"CONNECT [::1]:443 HTTP/1.1\r\nHost: [::1]:443\r\n\r\n").is_ok());
    assert!(parse(b"GET http://fixture.invalid/ HTTP/1.0\r\n\r\n").is_ok());
    assert!(
        parse(b"GET http://127.0.0.1:19090/ HTTP/1.1\r\nHost: 127.0.0.1:19090\r\n\r\n").is_ok()
    );
    for reply in [
        vec![5, 0, 0, 1, 127, 0, 0, 1, 0, 1],
        vec![5, 0, 0, 3, 1, b'a', 0, 2],
        {
            let mut buf = vec![5, 0, 0, 4];
            buf.extend([0; 18]);
            buf
        },
    ] {
        assert!(read_reply(&mut reply.as_slice()).is_ok());
    }
    for i in 0..640 {
        let id = rng.next_u32();
        let name = format!("n{i}-{id}.invalid");
        let plain = format!("POST http://{name}/ HTTP/1.1\r\nHost: {name}\r\n");
        let tunnel = format!("CONNECT {name}:443 HTTP/1.1\r\nHost: {name}:443\r\n");
        let raw = match i % 20 {
            0 => format!("{plain}X: {}", "t".repeat(rng.index(50))),
            1 => format!("{plain}X: truncated\n\n"),
            2 => format!("{plain}Content-Length: -{id}\r\n\r\n"),
            3 => format!("{plain}Content-Length: 18446744073709551616{id}\r\n\r\n"),
            4 => format!("{plain}Content-Length: 1\r\ncontent-LENGTH: 1\r\n\r\n"),
            5 => format!("{plain}Transfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n"),
            6 => format!("{plain}X-Test: a\0b\r\n\r\n"),
            7 => format!("{plain}HOST: {name}\r\n\r\n"),
            8 => format!("{tunnel}Content-Length: {}\r\n\r\n", 1 + rng.index(128)),
            9 => format!("{tunnel}Transfer-Encoding: chunked\r\n\r\n"),
            10 => format!("{tunnel}Host: {name}\r\n\r\n"),
            11 => format!("CONNECT {name}:0 HTTP/1.1\r\nHost: {name}:0\r\n\r\n"),
            12 => format!("CONNECT {name}:443 HTTP/1.1\r\nHost: other.invalid:443\r\n\r\n"),
            13 => format!("GET http://{name}/ HTTP/1.1\r\nHost: example.invalid\r\n\r\n"),
            14 => {
                format!("GET http://127.0.0.1:{OWN}/{i} HTTP/1.1\r\nHost: 127.0.0.1:{OWN}\r\n\r\n")
            }
            15 => format!("{plain}X-Too-Large: {}\r\n\r\n", "x".repeat(MAX_HEAD)),
            16 => format!("{plain}{}\r\n", "X: x\r\n".repeat(513)),
            17 => format!("{tunnel}Proxy-Authorization: a\r\nproxy-authorization: b\r\n\r\n"),
            18 => {
                format!("{plain}Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n")
            }
            _ => format!("{plain}\r\n"),
        };
        let mut bytes = raw.into_bytes();
        if i % 20 == 19 {
            bytes[0] = 0xf5 + rng.index(11) as u8;
        }
        assert!(parse(&bytes).is_err(), "bridge case {i}");
        assert!(inputs.insert(bytes));
    }
    for i in 0..240u8 {
        let mut reply = match i % 5 {
            0 => vec![5, 0, 0, i + 8],
            1 => vec![5, 0, 0, 3, 0],
            2 => vec![5, 0, 0, 4],
            3 => vec![5, 0, 0, 3, 255],
            _ => vec![5, 0, 1, 1],
        };
        reply.push(i);
        reply.extend(rng.bytes(8));
        assert!(read_reply(&mut reply.as_slice()).is_err(), "SOCKS case {i}");
        assert!(inputs.insert(reply));
    }
    println!("LUMA_FUZZ proxy {}", inputs.len());
}

#[test]
fn dashboard_is_local_only_and_never_forwarded_as_an_ordinary_request() -> io::Result<()> {
    let good = format!("GET /dashboard.html?t=one HTTP/1.1\r\nHost: localhost:{OWN}\r\n");
    let head = |raw: &str| Head::read(&mut raw.as_bytes());
    assert!(match_local_dashboard_request(&head(&format!("{good}\r\n"))?, OWN).is_some());
    for input in [
        format!("{good}Host: localhost:{OWN}\r\n\r\n"),
        format!("{good}Transfer-Encoding: chunked\r\n\r\n"),
        format!("{good}Content-Length: 1\r\n\r\n"),
        "GET /dashboard.html HTTP/1.1\r\n\r\n".to_owned(),
        format!(
            "GET http://127.0.0.1:{OWN}/dashboard.html HTTP/1.1\r\nHost: outside.invalid\r\n\r\n"
        ),
    ] {
        assert!(match_local_dashboard_request(&head(&input)?, OWN).is_none());
        assert!(parse(input.as_bytes()).is_err());
    }
    assert_eq!(extract_query_param("t=one&t=two", "t"), None);
    for host in ["127.0.0.1", "localhost.", "[::1]", "[::ffff:127.0.0.1]"] {
        let raw = format!("CONNECT {host}:{OWN} HTTP/1.1\r\nHost: {host}:{OWN}\r\n\r\n");
        assert!(parse(raw.as_bytes()).is_err());
    }
    for ip in [
        "127.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "0.0.0.0",
        "169.254.1.1",
        "fe80::1",
    ] {
        assert!(!allowed_address("outside.invalid", ip.parse().unwrap()));
    }
    Ok(())
}
