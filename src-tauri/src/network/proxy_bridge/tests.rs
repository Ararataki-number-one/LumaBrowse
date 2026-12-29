use super::bridge::ProxyBridge;
use super::http_head::Head;
use super::limits::ESTABLISHED;
use super::limits::LOCAL;
use super::route::Upstream;
use super::system_proxy::TEST_SYS_PROXY_OVERRIDE;
use super::system_proxy::parse_system_proxy_server;
use super::system_proxy::resolve_system_proxy_from_config;
use crate::core::vault::Result;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Write;
use std::net::TcpListener;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;
use std::time::Instant;
use url::Url;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tunnel_budget_and_half_close() -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let full = std::env::var_os("LUMA_PERF_RUST").is_some();
    let listener = tokio::net::TcpListener::bind((LOCAL, 0)).await?;
    let port = listener.local_addr()?.port();
    let server = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut bytes = Vec::new();
                socket.read_to_end(&mut bytes).await.unwrap();
                socket.write_all(&bytes).await.unwrap();
                socket.shutdown().await.unwrap();
            });
        }
    });
    let bridges = (0..4)
        .map(|_| ProxyBridge::start(""))
        .collect::<Result<Vec<_>>>()?;
    let body = vec![0x5au8; 65536];
    for &count in if full { &[32, 128, 512][..] } else { &[8][..] } {
        let start = Instant::now();
        let mut streams = Vec::new();
        for i in 0..count {
            let mut s = tokio::net::TcpStream::connect((LOCAL, bridges[i % 4].port())).await?;
            s.write_all(
                format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
                    .as_bytes(),
            )
            .await?;
            let mut header = vec![0; ESTABLISHED.len()];
            s.read_exact(&mut header).await?;
            assert_eq!(header, ESTABLISHED);
            streams.push(s);
        }
        let peak: u64 = bridges.iter().map(|b| b.snapshot().active).sum();
        assert_eq!(peak, count as u64);
        let transfer = Instant::now();
        let jobs = streams.into_iter().map(|mut socket| {
            let body = &body;
            async move {
                socket.write_all(body).await.unwrap();
                socket.shutdown().await.unwrap();
                let mut echo = Vec::new();
                socket.read_to_end(&mut echo).await.unwrap();
                assert_eq!(&echo, body);
            }
        });
        tokio::time::timeout(
            Duration::from_secs(30),
            futures_util::future::join_all(jobs),
        )
        .await?;
        println!(
            "PERF bridge peak={peak} elapsed_ms={} duplex_MiB_s={:.1}",
            start.elapsed().as_millis(),
            count as f64 / 8. / transfer.elapsed().as_secs_f64()
        );
        for _ in 0..100 {
            if bridges.iter().all(|b| b.snapshot().active == 0) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(bridges.iter().all(|b| b.snapshot().active == 0));
    }
    if full {
        let prior = bridges[0].snapshot().connections;
        for i in 0..10000 {
            // Avoid consuming the host's dynamic ports in TIME_WAIT.
            // This phase exercises abrupt disconnects, after the FIN suite.
            let s = tokio::net::TcpSocket::new_v4()?;
            s.set_zero_linger()?;
            let connection = s.connect((LOCAL, bridges[0].port()).into()).await?;
            drop(connection);
            if i % 32 == 31 {
                tokio::time::sleep(Duration::from_millis(8)).await;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(bridges[0].snapshot().active, 0);
        assert_eq!(bridges[0].snapshot().connections - prior, 10000);
        println!("PERF short=10000 active=0");
    }
    server.abort();
    Ok(())
}
#[test]
fn saturated_bridge_rejects_before_spawning_and_recovers() {
    let bridge = ProxyBridge::start("").unwrap();
    let permits = bridge
        .state
        .slots
        .clone()
        .try_acquire_many_owned(128)
        .unwrap();
    let connect = || TcpStream::connect((LOCAL, bridge.port())).unwrap();
    let mut rejected = connect();
    rejected
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    match rejected.read(&mut [0]) {
        Ok(n) => assert_eq!(n, 0),
        Err(e) => assert!(matches!(
            e.kind(),
            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
        )),
    }
    assert_eq!(bridge.snapshot().connections, 0);
    drop(permits);
    let mut accepted = connect();
    accepted
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    accepted.write_all(b"invalid\r\n\r\n").unwrap();
    let mut reply = [0; 12];
    accepted.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"HTTP/1.1 502");
    bridge.shutdown();
}
fn mock(run: impl FnOnce(TcpStream) + Send + 'static) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind((LOCAL, 0)).unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    let worker = thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        run(s);
    });
    (endpoint, worker)
}

#[test]
fn authenticated_http_and_socks5_and_hot_swap() {
    let (http_ep, http_worker) = mock(|mut s| {
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET http://example.test/ok HTTP/1.1");
        assert!(
            h.headers
                .iter()
                .any(|f| f == b"Proxy-Authorization: Basic YWxpY2U6c2VjcmV0")
        );
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nHTTP")
            .unwrap();
    });
    let bridge = ProxyBridge::start(&format!("http://alice:secret@{http_ep}")).unwrap();
    let mut c = TcpStream::connect((LOCAL, bridge.port())).unwrap();
    c.write_all(b"GET http://example.test/ok HTTP/1.1\r\nHost: example.test\r\n\r\n")
        .unwrap();
    let mut resp = String::new();
    c.read_to_string(&mut resp).unwrap();
    assert!(resp.ends_with("HTTP"));
    http_worker.join().unwrap();

    let (socks_ep, socks_worker) = mock(|mut s| {
        let mut buf = [0; 4];
        s.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [5, 2, 0, 2]);
        s.write_all(&[5, 2]).unwrap();
        let mut auth = [0; 10];
        s.read_exact(&mut auth).unwrap();
        assert_eq!(&auth, b"\x01\x03bob\x04pass");
        s.write_all(&[1, 0]).unwrap();
        let mut req_head = [0; 5];
        s.read_exact(&mut req_head).unwrap();
        let mut domain = vec![0; req_head[4] as usize + 2];
        s.read_exact(&mut domain).unwrap();
        s.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80]).unwrap();
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET /s5 HTTP/1.1");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nS5")
            .unwrap();
    });
    bridge
        .set_upstream(&format!("socks5://bob:pass@{socks_ep}"))
        .unwrap();
    let mut c2 = TcpStream::connect((LOCAL, bridge.port())).unwrap();
    c2.write_all(b"GET http://example.test/s5 HTTP/1.1\r\nHost: example.test\r\n\r\n")
        .unwrap();
    let mut resp2 = String::new();
    c2.read_to_string(&mut resp2).unwrap();
    assert!(resp2.ends_with("S5"));
    socks_worker.join().unwrap();

    let snap = bridge.snapshot();
    assert_eq!(snap.mode, "socks5");
    assert!(snap.connections >= 2 && snap.bytes_up > 0 && snap.bytes_down > 0);
    assert!(!snap.target.contains("pass"));
    bridge.shutdown();
}

#[test]
fn parses_windows_proxy_server_overrides_and_blocks_self_loop() {
    // 1. Simple Clash/Mihomo host:port format + standard Windows ProxyOverride
    let cfg = parse_system_proxy_server(
        "127.0.0.1:7897",
        "localhost;127.*;10.*;192.168.*;*.local;<local>",
    )
    .unwrap();
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "chatgpt.com", 443, true, 19999),
        Some(Upstream::Http {
            host_port: "127.0.0.1:7897".into(),
            credentials: None,
        })
    );
    // Loopback, wildcard, and <local> must bypass system proxy
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "127.0.0.1", 8080, false, 19999),
        None
    );
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "localhost", 3000, false, 19999),
        None
    );
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "192.168.1.10", 80, false, 19999),
        None
    );
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "printer.local", 80, false, 19999),
        None
    );
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "intranet", 80, false, 19999),
        None
    );
    // Self-loop prevention: if system proxy points at our own bridge port, MUST return None!
    assert_eq!(
        resolve_system_proxy_from_config(&cfg, "chatgpt.com", 443, true, 7897),
        None
    );

    // 2. Per-protocol Windows format: http=...;https=...;socks=...
    let multi = parse_system_proxy_server(
        "http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:7892",
        "*.cn",
    )
    .unwrap();
    assert_eq!(
        resolve_system_proxy_from_config(&multi, "example.com", 80, false, 19999),
        Some(Upstream::Http {
            host_port: "127.0.0.1:7890".into(),
            credentials: None,
        })
    );
    assert_eq!(
        resolve_system_proxy_from_config(&multi, "example.com", 443, true, 19999),
        Some(Upstream::Http {
            host_port: "127.0.0.1:7891".into(),
            credentials: None,
        })
    );
    assert_eq!(
        resolve_system_proxy_from_config(&multi, "baidu.cn", 443, true, 19999),
        None
    );

    // 3. Explicit socks5:// system proxy
    let s5 = parse_system_proxy_server("socks5://127.0.0.1:10808", "").unwrap();
    assert_eq!(
        resolve_system_proxy_from_config(&s5, "openai.com", 443, true, 19999),
        Some(Upstream::Socks5 {
            host_port: "127.0.0.1:10808".into(),
            credentials: None,
        })
    );
}

#[test]
fn direct_mode_follows_system_proxy_and_explicit_proxy_stays_isolated() {
    let _lock = TEST_SYS_PROXY_OVERRIDE.get_or_init(|| Mutex::new(None));
    struct ResetGuard;
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            if let Some(m) = TEST_SYS_PROXY_OVERRIDE.get() {
                *m.lock().unwrap() = None;
            }
        }
    }
    let _reset = ResetGuard;

    // 1. Mock system proxy (simulating Clash 127.0.0.1:7897)
    let (sys_ep, sys_worker) = mock(|mut s| {
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET http://chatgpt.com/test HTTP/1.1");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nSYS_PROXY")
            .unwrap();
    });
    *TEST_SYS_PROXY_OVERRIDE.get().unwrap().lock().unwrap() = Some(parse_system_proxy_server(
        &sys_ep,
        "localhost;127.*;<local>",
    ));

    // 2. Direct-mode ProxyBridge MUST automatically forward external host via system proxy
    let direct_bridge = ProxyBridge::start("").unwrap();
    let mut c1 = TcpStream::connect((LOCAL, direct_bridge.port())).unwrap();
    c1.write_all(b"GET http://chatgpt.com/test HTTP/1.1\r\nHost: chatgpt.com\r\n\r\n")
        .unwrap();
    let mut resp1 = String::new();
    c1.read_to_string(&mut resp1).unwrap();
    assert!(resp1.ends_with("SYS_PROXY"), "got: {resp1}");
    sys_worker.join().unwrap();

    // 3. Direct-mode ProxyBridge MUST bypass system proxy for loopback targets
    let (local_ep, local_worker) = mock(|mut s| {
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET /local-hit HTTP/1.1");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nLOCAL")
            .unwrap();
    });
    let mut c2 = TcpStream::connect((LOCAL, direct_bridge.port())).unwrap();
    c2.write_all(
        format!("GET http://{local_ep}/local-hit HTTP/1.1\r\nHost: {local_ep}\r\n\r\n").as_bytes(),
    )
    .unwrap();
    let mut resp2 = String::new();
    c2.read_to_string(&mut resp2).unwrap();
    assert!(resp2.ends_with("LOCAL"), "got: {resp2}");
    local_worker.join().unwrap();

    // 4. Profile with EXPLICIT independent proxy MUST strictly hit ONLY its own proxy (zero leak to system proxy!)
    let (own_ep, own_worker) = mock(|mut s| {
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET http://chatgpt.com/isolated HTTP/1.1");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nOWN_PROXY")
            .unwrap();
    });
    let isolated_bridge = ProxyBridge::start(&format!("http://{own_ep}")).unwrap();
    let mut c3 = TcpStream::connect((LOCAL, isolated_bridge.port())).unwrap();
    c3.write_all(b"GET http://chatgpt.com/isolated HTTP/1.1\r\nHost: chatgpt.com\r\n\r\n")
        .unwrap();
    let mut resp3 = String::new();
    c3.read_to_string(&mut resp3).unwrap();
    assert!(resp3.ends_with("OWN_PROXY"), "got: {resp3}");
    own_worker.join().unwrap();

    // 5. Bare single-label keyword HTTP GET returns friendly Chinese guidance HTML with status 502
    let mut c4 = TcpStream::connect((LOCAL, direct_bridge.port())).unwrap();
    c4.write_all(
        b"GET http://nonexistentkeywordxyz/ HTTP/1.1\r\nHost: nonexistentkeywordxyz\r\n\r\n",
    )
    .unwrap();
    let mut resp4 = String::new();
    c4.read_to_string(&mut resp4).unwrap();
    assert!(resp4.starts_with("HTTP/1.1 502 Bad Gateway"));
    assert!(resp4.contains("chrome://settings/search"));

    direct_bridge.shutdown();
    isolated_bridge.shutdown();
}

#[test]
fn dashboard_routes_enforce_token_hide_secrets_and_preserve_proxying() {
    use crate::browser::dashboard::{DashboardServerContext, build_dashboard_snapshot};
    use crate::core::model::{Profile, ProfileConfig};
    use crate::network::probe::ProbeResult;

    let (http_ep, http_worker) = mock(|mut s| {
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET http://example.test/still-proxied HTTP/1.1");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nPROXIED")
            .unwrap();
    });

    let secret_pass = "UltraSecretBridgePass!42";
    let bridge = ProxyBridge::start(&format!("http://alice:{secret_pass}@{http_ep}")).unwrap();

    let profile = Profile {
        id: 3,
        config: ProfileConfig {
            name: "东京旗舰店铺".into(),
            group: "跨境主力".into(),
            note: "高优运营窗口".into(),
            tags: vec!["JP".into(), "核心".into()],
            proxy: format!("http://alice:{secret_pass}@{http_ep}"),
            ..Default::default()
        },
        ..Default::default()
    };
    let snap = build_dashboard_snapshot(
        &profile,
        "Fingerprint-Chromium 148",
        "148.0.6778.0",
        true,
        None,
    );
    let ctx = DashboardServerContext::new(
        snap,
        Arc::new(|| {
            (
                ProbeResult {
                    ok: true,
                    ip: "203.0.113.88".into(),
                    country: "Japan".into(),
                    country_code: "JP".into(),
                    region: "Tokyo".into(),
                    city: "Tokyo".into(),
                    timezone: "Asia/Tokyo".into(),
                    isp: "KDDI Corporation".into(),
                    asn: "AS2516".into(),
                    risk_score: 4,
                    ip_type_label: "原生 IP · 家庭宽带".into(),
                    source: "mock-test".into(),
                    ms: 82,
                    ..Default::default()
                },
                None,
            )
        }),
    );
    let dash_url = bridge.attach_dashboard(ctx);
    let parsed = Url::parse(&dash_url).unwrap();
    let token = parsed
        .query_pairs()
        .find(|(k, _)| k == "t")
        .map(|(_, v)| v.into_owned())
        .unwrap();
    let port = bridge.port();

    // 1. Missing token -> 403 Forbidden
    let mut c_no_tok = TcpStream::connect((LOCAL, port)).unwrap();
    c_no_tok
        .write_all(
            format!("GET /dashboard.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
        )
        .unwrap();
    let mut r_no_tok = String::new();
    c_no_tok.read_to_string(&mut r_no_tok).unwrap();
    assert!(
        r_no_tok.starts_with("HTTP/1.1 403 Forbidden"),
        "got: {r_no_tok}"
    );

    // 2. Wrong token -> 403 Forbidden
    let mut c_bad_tok = TcpStream::connect((LOCAL, port)).unwrap();
    c_bad_tok
        .write_all(
            format!(
                "GET /dashboard/api/info?t=wrongtoken HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let mut r_bad_tok = String::new();
    c_bad_tok.read_to_string(&mut r_bad_tok).unwrap();
    assert!(r_bad_tok.starts_with("HTTP/1.1 403 Forbidden"));

    // 3. Valid token (origin-form) -> 200 text/html with Chinese dashboard sections & zero secret leakage
    let mut c_html = TcpStream::connect((LOCAL, port)).unwrap();
    c_html
        .write_all(
            format!("GET /dashboard.html?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
                .as_bytes(),
        )
        .unwrap();
    let mut r_html = String::new();
    c_html.read_to_string(&mut r_html).unwrap();
    assert!(r_html.starts_with("HTTP/1.1 200 OK"));
    assert!(r_html.contains("Content-Type: text/html; charset=utf-8"));
    assert!(r_html.contains("窗口信息"));
    assert!(r_html.contains("IP 信息"));
    assert!(r_html.contains("指纹信息"));
    assert!(!r_html.contains(secret_pass));

    // 4. Valid token (absolute-form proxy request) on /dashboard/api/info -> 200 JSON, zero password leak
    let mut c_info = TcpStream::connect((LOCAL, port)).unwrap();
    c_info
        .write_all(
            format!(
                "GET http://127.0.0.1:{port}/dashboard/api/info?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let mut r_info = String::new();
    c_info.read_to_string(&mut r_info).unwrap();
    assert!(r_info.starts_with("HTTP/1.1 200 OK"));
    assert!(r_info.contains("application/json"));
    assert!(r_info.contains("LB-003"));
    assert!(r_info.contains("东京旗舰店铺"));
    assert!(!r_info.contains(secret_pass));
    assert!(!r_info.contains("alice:"));

    // 5. POST /dashboard/api/probe -> 200 JSON with probe IP
    let mut c_probe = TcpStream::connect((LOCAL, port)).unwrap();
    c_probe
        .write_all(
            format!(
                "POST /dashboard/api/probe?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let mut r_probe = String::new();
    c_probe.read_to_string(&mut r_probe).unwrap();
    assert!(r_probe.starts_with("HTTP/1.1 200 OK"));
    assert!(r_probe.contains("203.0.113.88"));
    assert!(!r_probe.contains(secret_pass));

    // 6. Normal external HTTP proxy request still works cleanly!
    let mut c_ext = TcpStream::connect((LOCAL, port)).unwrap();
    c_ext
        .write_all(b"GET http://example.test/still-proxied HTTP/1.1\r\nHost: example.test\r\n\r\n")
        .unwrap();
    let mut r_ext = String::new();
    c_ext.read_to_string(&mut r_ext).unwrap();
    assert!(r_ext.ends_with("PROXIED"), "got: {r_ext}");
    http_worker.join().unwrap();

    bridge.shutdown();
}

#[test]
fn per_profile_rules_block_mock_remap_hosts_and_capture_logs() {
    use super::rules::{HostRule, HttpMockRule, RuleSet};

    // Local mock server representing a remapped host IP (127.0.0.1)
    let (target_ep, target_worker) = mock(|mut s| {
        let mut r = BufReader::new(&s);
        let h = Head::read(&mut r).unwrap();
        assert_eq!(h.line, "GET /mapped-ok HTTP/1.1");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nHOST_HIT!")
            .unwrap();
    });
    let target_port: u16 = target_ep.rsplit_once(':').unwrap().1.parse().unwrap();

    let bridge = ProxyBridge::start("").unwrap();
    bridge.set_rules(RuleSet {
        enabled: true,
        block_trackers: true,
        block_domains: vec!["blocked.example".into()],
        hosts: vec![HostRule {
            host: "custom.internal.test".into(),
            target: "127.0.0.1".into(),
            enabled: true,
        }],
        mocks: vec![HttpMockRule {
            url_pattern: "api.mock.test/v1/flag".into(),
            status: 201,
            content_type: "application/json".into(),
            body: r#"{"mocked":true}"#.into(),
            enabled: true,
        }],
        capture_requests: true,
    });

    // 1. Custom domain blocked on CONNECT (HTTPS)
    let mut c1 = TcpStream::connect((LOCAL, bridge.port())).unwrap();
    c1.write_all(
        b"CONNECT sub.blocked.example:443 HTTP/1.1\r\nHost: sub.blocked.example:443\r\n\r\n",
    )
    .unwrap();
    let mut r1 = String::new();
    c1.read_to_string(&mut r1).unwrap();
    assert!(r1.starts_with("HTTP/1.1 403 Forbidden"), "got: {r1}");
    assert!(r1.contains("X-LumaBrowse-Rule: blocked"));

    // 2. Built-in tracker blocked on HTTP
    let mut c2 = TcpStream::connect((LOCAL, bridge.port())).unwrap();
    c2.write_all(
        b"GET http://www.google-analytics.com/collect HTTP/1.1\r\nHost: www.google-analytics.com\r\n\r\n",
    )
    .unwrap();
    let mut r2 = String::new();
    c2.read_to_string(&mut r2).unwrap();
    assert!(r2.starts_with("HTTP/1.1 403 Forbidden"), "got: {r2}");

    // 3. HTTP response mocked directly inside ProxyBridge
    let mut c3 = TcpStream::connect((LOCAL, bridge.port())).unwrap();
    c3.write_all(b"GET http://api.mock.test/v1/flag?k=1 HTTP/1.1\r\nHost: api.mock.test\r\n\r\n")
        .unwrap();
    let mut r3 = String::new();
    c3.read_to_string(&mut r3).unwrap();
    assert!(r3.starts_with("HTTP/1.1 201 Created"), "got: {r3}");
    assert!(r3.contains("X-LumaBrowse-Rule: mocked"));
    assert!(r3.ends_with(r#"{"mocked":true}"#));

    // 4. Custom Hosts remaps non-existent domain to 127.0.0.1 without touching OS hosts
    let mut c4 = TcpStream::connect((LOCAL, bridge.port())).unwrap();
    c4.write_all(
        format!(
            "GET http://custom.internal.test:{target_port}/mapped-ok HTTP/1.1\r\nHost: custom.internal.test:{target_port}\r\n\r\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let mut r4 = String::new();
    c4.read_to_string(&mut r4).unwrap();
    assert!(r4.ends_with("HOST_HIT!"), "got: {r4}");
    target_worker.join().unwrap();

    let snap = bridge.snapshot();
    assert_eq!(snap.blocked_count, 2);
    assert_eq!(snap.mocked_count, 1);
    assert_eq!(snap.host_mapped_count, 1);

    let logs = bridge.network_logs();
    assert_eq!(logs.len(), 4);
    assert!(
        logs.iter()
            .any(|l| l.action == "blocked" && l.host == "sub.blocked.example")
    );
    assert!(
        logs.iter()
            .any(|l| l.action == "mocked" && l.host == "api.mock.test")
    );
    assert!(
        logs.iter()
            .any(|l| l.action == "host_mapped" && l.host == "custom.internal.test")
    );

    bridge.clear_network_logs();
    assert!(bridge.network_logs().is_empty());
    bridge.shutdown();
}

#[test]
fn direct_dns_answers_cannot_redirect_to_loopback() {
    use super::connect::allowed_address;
    for addr in [
        "127.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "169.254.169.254",
        "0.0.0.0",
    ] {
        assert!(!allowed_address("external.example", addr.parse().unwrap()));
    }
    assert!(allowed_address("127.0.0.1", LOCAL.into()));
    assert!(allowed_address("localhost", LOCAL.into()));
}
#[test]
fn bridge_logs_drop_queries_and_shutdown_releases_port() -> Result<()> {
    let b = ProxyBridge::start("")?;
    b.state.record_log(
        "GET",
        "example.org",
        80,
        "/p?token=private",
        "mocked",
        "/p?key=private",
    );
    let logs = b.network_logs();
    assert_eq!(logs[0].path, "/p");
    assert!(!serde_json::to_string(&logs)?.contains("private"));
    b.shutdown();
    assert!(TcpListener::bind((LOCAL, b.port())).is_ok());
    Ok(())
}
