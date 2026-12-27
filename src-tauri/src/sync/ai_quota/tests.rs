use super::account::clean_filter;
use super::account::clear_cooldown;
use super::authorization::request_model;
use super::cooldown::AccountOutcome;
use super::guide::guide;
use super::headers::failure;
use super::headers::rate;
use super::headers::until;
use super::http::client;
use super::meter::Phase;
use super::meter::RequestMeter;
use super::persistence::METRIC_BATCH;
use super::provider::probe;
use super::selector::choices;
use super::test_support::record_attempt;
use super::test_support::record_tokens;
use super::test_support::seed_for_tests;
use super::types::AiAccountEntry;
use super::types::Pool;
use super::types::Radar;
use super::types::STORE;
use super::types::Usage;
use super::usage::TokenCounter;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use serde_json::Value;
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::TcpListener;

#[test]
fn metrics_batch_threshold_timer_and_shutdown() -> crate::sync::node::SyncResult<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let id = seed_for_tests(&state, "quota-batch-fixture", "")?;
    let disk = || {
        let radar = Radar::default();
        radar.init(&state);
        radar.pool.lock().or_recover().usage.tokens
    };
    for _ in 1..METRIC_BATCH {
        record_tokens(&state, &id, 1);
    }
    assert_eq!(disk(), 0);
    record_tokens(&state, &id, 1);
    assert_eq!(disk(), u64::from(METRIC_BATCH));
    record_tokens(&state, &id, 2);
    let start = std::time::Instant::now();
    while state.sync.ai.pool.lock().or_recover().pending > 0
        && start.elapsed() < Duration::from_secs(6)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(disk(), u64::from(METRIC_BATCH) + 2);
    record_tokens(&state, &id, 3);
    state.stop_and_flush();
    assert_eq!(disk(), u64::from(METRIC_BATCH) + 5);
    record_tokens(&state, &id, 4);
    assert_eq!(disk(), u64::from(METRIC_BATCH) + 9);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}
fn fixture() -> AiAccountEntry {
    AiAccountEntry {
        model_filter: String::new(),
        usage: Usage::default(),
        retry_until: 0,
        generation: 0,
        recovery: false,
        id: "one".into(),
        name: "First".into(),
        provider: "openai".into(),
        mode: "api_key".into(),
        key: "test-fixture-credential".into(),
        base: "http://127.0.0.1".into(),
        group: "one".into(),
        profile: 0,
        uuid: String::new(),
        priority: 1,
        threshold: 20.,
        enabled: true,
        window: 18000,
        status: "ready".into(),
        remaining: Some(12.),
        balance: String::new(),
        reset: 0,
        cooldown: 0,
        checked: 0,
        error: String::new(),
    }
}
#[test]
fn projected_request_and_sse_preserve_bytes() {
    let mut bytes = br#"{"model":"test","input":""#.to_vec();
    bytes.resize(8 * 1024 * 1024 - 2, b'x');
    bytes.extend_from_slice(b"\"}");
    assert_eq!(request_model(&bytes).unwrap(), "test");
    assert!(request_model(b"[]").is_err());
    assert_eq!(bytes.len(), 8 * 1024 * 1024);
    let frame=b"data: {\"choices\":[{\"delta\":{\"content\":\"sample\"}}],\"usage\":{\"total_tokens\":42}}\n\n";
    let loops = if std::env::var_os("LUMA_PERF_RUST").is_some() {
        30
    } else {
        1
    };
    let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for _ in 0..loops {
        let t = std::time::Instant::now();
        let old: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(old["model"], "test");
        times[0].push(t.elapsed().as_micros());
        drop(old);
        let t = std::time::Instant::now();
        assert_eq!(request_model(&bytes).unwrap(), "test");
        times[1].push(t.elapsed().as_micros());
        let mut before = TokenCounter::default();
        let t = std::time::Instant::now();
        for _ in 0..10000 {
            let parsed = serde_json::from_slice(&frame[5..]).unwrap();
            before.read(&parsed)
        }
        times[2].push(t.elapsed().as_micros());
        let t = std::time::Instant::now();
        let mut after = TokenCounter::default();
        for _ in 0..10000 {
            after.feed(frame);
        }
        times[3].push(t.elapsed().as_micros());
        assert_eq!((before.tokens(), after.tokens()), (42, 42));
    }
    for t in &mut times {
        t.sort_unstable()
    }
    println!(
        "PERF ai_us request_full,request_projection,sse_full,sse_projection p50={:?}",
        times.map(|t| t[(loops - 1) / 2])
    );
}
#[test]
fn out_of_order_outcomes_respect_provider_deadlines() {
    let account = Mutex::new(fixture());
    let barrier = std::sync::Barrier::new(2);
    let now = now_ms();
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut long = fixture();
            long.retry_until = now + 90000;
            long.cool(long.retry_until);
            AccountOutcome {
                observed: &long,
                probe: false,
            }
            .merge(&mut account.lock().unwrap());
            barrier.wait();
        });
        let mut short = fixture();
        short.retry_until = now + 10000;
        short.cool(short.retry_until);
        barrier.wait();
        let mut a = account.lock().unwrap();
        AccountOutcome {
            observed: &short,
            probe: false,
        }
        .merge(&mut a);
        AccountOutcome {
            observed: &fixture(),
            probe: true,
        }
        .merge(&mut a);
        assert_eq!(a.retry_until, now + 90000);
        assert_eq!(a.cooldown, now + 90000);
        for (status, expected) in [(402, "exhausted"), (401, "error")] {
            let mut failed = fixture();
            failure(&mut failed, status, &Default::default(), &Value::Null);
            AccountOutcome {
                observed: &failed,
                probe: false,
            }
            .merge(&mut a);
            AccountOutcome {
                observed: &short,
                probe: false,
            }
            .merge(&mut a);
            assert_eq!(a.status, expected);
            assert_eq!(a.retry_until, now + 90000);
        }
    });
    let r = Radar::default();
    let lease = r.claim("one").unwrap();
    assert!(r.claim("one").is_none());
    assert!(r.claim("two").is_some());
    drop(lease);
    assert!(r.claim("one").is_some());
}
#[test]
fn multiline_sse_utf8_cancellation_and_midnight() -> crate::sync::node::SyncResult<()> {
    let event =
        "data: {\"text\":\"你好\",\r\ndata: \"usage\":{\"total_tokens\":42}}\r\n\r\n".as_bytes();
    for boundary in 0..=event.len() {
        let mut meter = TokenCounter::default();
        meter.feed(&event[..boundary]);
        meter.feed(&event[boundary..]);
        assert_eq!(meter.tokens(), 42);
        assert_eq!(meter.feed(event), 0);
    }
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let id = seed_for_tests(&state, "day-boundary-fixture", "")?;
    {
        let mut m = RequestMeter::new(state.clone(), id.clone(), false);
        m.started_day -= 1;
        m.phase = Phase::Streaming;
        m.usage.feed(event);
    }
    {
        let mut m = RequestMeter::new(state.clone(), id, false);
        m.finish(true);
    }
    let pool = state.sync.ai.pool.lock().unwrap();
    let prev = pool.usage.previous.as_ref().unwrap();
    assert_eq!((prev.interrupted, prev.tokens), (1, 42));
    assert_eq!(
        (
            pool.usage.tokens,
            pool.usage.completed,
            pool.usage.unreported
        ),
        (0, 1, 1)
    );
    drop(pool);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}
#[test]
fn independent_groups_protocol_and_selection() {
    let mut one = fixture();
    let mut second = one.clone();
    second.id = "two".into();
    second.priority = 2;
    second.remaining = Some(86.);
    let mut third = one.clone();
    third.group = "other".into();
    third.priority = 0;
    let mut anthropic = one.clone();
    anthropic.provider = "anthropic".into();
    let mut p = Pool::default();
    p.accounts = vec![second, one.clone(), third, anthropic];
    p.active = one.id.clone();
    let path = "/v1/chat/completions";
    let list = choices(&mut p, path, None);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "one");
    assert_eq!(choices(&mut p, "/v1/messages", None).len(), 1);
    p.strategy = "highest_quota".into();
    assert_eq!(choices(&mut p, path, None)[0].id, "two");
    p.strategy = "round_robin".into();
    assert_eq!(choices(&mut p, path, None)[0].id, "one");
    assert_eq!(choices(&mut p, path, None)[0].id, "two");
    one.cool(now_ms() - 1);
    assert!(one.revive());
    assert!(one.ready());
    assert_eq!(one.cooldown, 0);
}
#[test]
fn provider_failure_reset_and_mask() {
    let mut a = fixture();
    assert!(!a.masked().contains(&a.key));
    let mut h = reqwest::header::HeaderMap::new();
    h.insert("retry-after", "34".parse().unwrap());
    let before = now_ms();
    assert!(failure(&mut a, 429, &h, &json!({})).is_some());
    assert!(a.cooldown >= before + 34000);
    assert!(!a.ready());
    assert!(!a.revive());
    assert!(failure(&mut a, 402, &h, &Value::Null).is_some());
    assert_eq!(a.status, "exhausted");
    assert!(failure(&mut a, 401, &h, &Value::Null).is_some());
    assert_eq!(a.status, "error");
    for code in ["insufficient_quota", "rate_limit_exceeded"] {
        assert!(failure(&mut a, 400, &h, &json!({"error":{"code":code}})).is_some())
    }
    let expected = chrono::DateTime::parse_from_rfc3339("2035-12-25T00:00:00Z")
        .unwrap()
        .timestamp_millis();
    assert_eq!(until("2035-12-25T00:00:00Z"), Some(expected));
    assert!(until("1m2s30ms").unwrap() >= before + 62030);
    let mut a = fixture();
    a.provider = "anthropic".into();
    h.insert(
        "anthropic-ratelimit-requests-remaining",
        "5".parse().unwrap(),
    );
    h.insert("anthropic-ratelimit-requests-limit", "100".parse().unwrap());
    h.insert(
        "anthropic-ratelimit-requests-reset",
        "2035-12-25T00:00:00Z".parse().unwrap(),
    );
    rate(&mut a, &h);
    assert_eq!(a.status, "low");
    assert_eq!(a.remaining, Some(5.));
    assert_eq!(a.reset, expected);
}
#[tokio::test]
async fn provider_fixtures() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for (provider, replies, expected) in [
        (
            "openrouter",
            vec![
                ("/api/v1/key", 404, "{}"),
                (
                    "/api/v1/auth/key",
                    200,
                    r#"{"data":{"limit_remaining":16.5,"limit":20}}"#,
                ),
            ],
            "16.50",
        ),
        (
            "openrouter",
            vec![(
                "/api/v1/key",
                200,
                r#"{"data":{"limit_remaining":null,"limit":null,"usage":15}}"#,
            )],
            "15.00",
        ),
        (
            "deepseek",
            vec![(
                "/user/balance",
                200,
                r#"{"balance_infos":[{"currency":"CNY","total_balance":"2.50"}]}"#,
            )],
            "CNY 2.50",
        ),
        (
            "new_api",
            vec![
                (
                    "/v1/dashboard/billing/subscription",
                    200,
                    r#"{"hard_limit_usd":15}"#,
                ),
                (
                    "/v1/dashboard/billing/usage?",
                    200,
                    r#"{"total_usage":275}"#,
                ),
            ],
            "12.25",
        ),
        (
            "gemini",
            vec![("/v1beta/models", 200, r#"{"models":[]}"#)],
            "未提供额度",
        ),
        (
            "siliconflow",
            vec![("/v1/models", 200, r#"{"data":[]}"#)],
            "未提供额度",
        ),
    ] {
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let mut a = fixture();
        a.provider = provider.into();
        a.base = format!("http://{}", server.local_addr().unwrap());
        let handler = tokio::spawn(async move {
            for (path, code, body) in replies {
                let (mut c, _) = server.accept().await.unwrap();
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).await.unwrap();
                let req = String::from_utf8_lossy(&b[..n]);
                assert!(req.starts_with(&format!("GET {path}")));
                let reply = format!(
                    "HTTP/1.1 {code} OK\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{body}",
                    body.len()
                );
                c.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        probe(&client().unwrap(), &mut a).await.unwrap();
        handler.await.unwrap();
        assert!(a.balance.contains(expected));
        assert!(a.ready());
        if expected == "16.50" {
            assert_eq!(a.remaining, Some(82.5))
        }
        if expected == "15.00" {
            assert_eq!(a.remaining, None)
        }
    }
}
#[tokio::test]
async fn reject_local_urls() {
    for raw in [
        "javascript:alert(0)",
        "http://127.1/",
        "http://[::1]",
        "http://169.254.169.254",
        "https://user:pass@example.com/",
        "file:///tmp/x",
        "http://10.0.0.1/",
        "http://localhost/",
    ] {
        assert!(
            crate::network::target_policy::public_url(raw)
                .await
                .is_none()
        );
    }
}

#[test]
fn usage_frames_and_local_day_rollover() {
    let mut m = TokenCounter::default();
    assert_eq!(
        m.feed(b"data: {\"message\":{\"usage\":{\"input_tokens\":7}}}\r\n"),
        7
    );
    assert_eq!(m.feed(b"data: {\"usage\":{\"output_"), 0);
    assert_eq!(m.feed(b"tokens\":5}}\n"), 5);
    assert_eq!(m.feed(b"data: {\"usage\":{\"output_tokens\":5}}\n"), 0);
    assert_eq!(
        m.feed(b"data: {\"response\":{\"usage\":{\"total_tokens\":12}}}\n"),
        0
    );
    assert_eq!(m.tokens(), 12);
    let mut chat = TokenCounter::default();
    chat.read(&json!({"usage":{"prompt_tokens":8,"completion_tokens":12}}));
    assert_eq!(chat.tokens(), 20);
    let mut p = Pool::default();
    p.accounts = vec![fixture()];
    p.rollover();
    p.usage.requests = 7;
    p.usage.failovers = 1;
    p.usage.tokens = 500;
    p.accounts[0].usage.tokens = 500;
    p.accounts[0].usage.requests = 2;
    p.accounts[0].usage.latency_sum = 31;
    assert_eq!(p.accounts[0].usage.average(), 15);
    p.rollover();
    assert_eq!(p.usage.tokens, 500);
    p.usage.day -= 1;
    p.accounts[0].usage.day -= 1;
    p.rollover();
    assert_eq!(
        p.usage.tokens + p.usage.requests + p.usage.failovers + p.accounts[0].usage.tokens,
        0
    );
}
#[test]
fn model_prefix_before_strategy_and_provider_retry() {
    let mut first = fixture();
    first.model_filter = clean_filter("gpt-, o3-,gpt-").unwrap();
    assert_eq!(first.model_filter, "gpt-,o3-");
    let mut next = first.clone();
    next.id = "second".into();
    next.model_filter = "deepseek-".into();
    let mut p = Pool::default();
    p.accounts = vec![first, next];
    for strategy in ["priority", "round_robin", "highest_quota"] {
        p.strategy = strategy.into();
        let list = choices(&mut p, "/v1/chat/completions", Some("deepseek-chat"));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "second");
        assert!(choices(&mut p, "/v1/chat/completions", Some("other")).is_empty());
    }
    p.accounts[1].retry_until = now_ms() + 5000;
    assert!(choices(&mut p, "/v1/chat/completions", Some("deepseek-chat")).is_empty());
    assert!(clean_filter("sk-hidden-key").is_err());
}
#[test]
fn local_guide_only_escapes_shell_and_keeps_token_out_of_toml() {
    let secret = "fixture'only;$(literal)";
    let conf = guide("codex", 17892, secret).unwrap();
    assert!(
        conf.contains("wire_api = \"responses\"")
            && conf.contains("env_key = \"OPENAI_API_KEY\"")
            && !conf.contains(secret)
    );
    assert!(
        guide("openai", 17892, secret)
            .unwrap()
            .contains("fixture''only;$(literal)")
    );
    assert!(
        guide("curl", 17892, secret)
            .unwrap()
            .contains("http://127.0.0.1:17892/v1/models")
    );
    assert!(!guide("anthropic", 17892, secret).unwrap().contains("/v1"));
}
#[tokio::test]
async fn pool_dpapi_usage_and_clear_cooldown_are_persistent() -> crate::sync::node::SyncResult<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let id = seed_for_tests(&state, "demo-random-key-0001", "")?;
    record_attempt(&state, &id, false, std::time::Instant::now());
    record_tokens(&state, &id, 55);
    state.sync.ai.change(&state, "quota_updated", |p| {
        let a = &mut p.accounts[0];
        a.cool(now_ms() + 60_000);
        clear_cooldown(a)?;
        assert!(a.ready());
        a.retry_until = now_ms() + 90_000;
        a.cool(a.retry_until);
        clear_cooldown(a)?;
        assert_eq!(a.status, "ready");
        assert!(!a.ready());
        Ok(())
    })?;
    let stored = std::fs::read_to_string(root.join(STORE))?;
    assert!(!stored.contains("demo-random-key-0001"));
    let fresh = Radar::default();
    fresh.init(&state);
    let v = fresh.view(&state, false);
    assert_eq!(v["todayRequests"], 1);
    assert_eq!(v["accounts"][0]["todayTokens"], 55);
    assert_eq!(v["accounts"][0]["status"], "ready");
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}
