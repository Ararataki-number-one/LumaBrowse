//! Comprehensive unit & loopback HTTP integration tests for the roll-call engine.

use super::auth::{AuthOutcome, cookie_login_at, parse_cookie_bundle, start_sso_login_at};
use super::crypto::{
    compute_csrf_value, decrypt_params, encode_param, encrypt_ecb_block, encrypt_params, md5_hex,
    open_fzu_sealed, percent_encode, py_marshal,
};
use super::manager::RollCallManager;
use super::model::{
    RollCallConfig, RollCallConfigPatch, RollCallLocationItem, RollCallVacationRange,
    normalize_actual_location,
};
use super::protocol::{jitter_location, matched_vacation, parse_init, resolve_location};
use super::schedule::{Step, next_step};
use aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::NaiveDate;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::net::TcpListener;

#[test]
fn deadlines_use_beijing_time_and_do_not_replay_overlapping_slots() -> Result<(), chrono::ParseError>
{
    let mut cfg = RollCallConfig::default();
    cfg.schedule.time_jitter_minutes = 0.0;
    cfg.schedule.times = vec!["bad".into(), "21:35".into(), "21:40".into(), "22:15".into()];
    let mut state = super::model::RollCallRuntimeState::default();
    let now = |clock: &str| {
        chrono::NaiveDateTime::parse_from_str(
            &format!("2026-12-31 {clock}"),
            "%Y-%m-%d %H:%M:%S%.f",
        )
    };
    let wait = |seconds| Step::Sleep(Duration::from_secs(seconds));
    assert_eq!(
        next_step(&cfg, &state, now("12:34:59.750")?),
        Step::Sleep(Duration::from_millis(9 * 3_600_000 + 250))
    );
    assert_eq!(
        next_step(&cfg, &state, now("21:45:59")?),
        Step::Run("2026-12-31|21:35".into())
    );
    state.last_slot_key = "2026-12-31|21:35".into();
    assert_eq!(next_step(&cfg, &state, now("21:41:30")?), wait(270));
    assert_eq!(
        next_step(&cfg, &state, now("21:46:00")?),
        Step::Run("2026-12-31|21:40".into())
    );
    state.last_slot_key = "2026-12-31|21:40".into();
    assert_eq!(next_step(&cfg, &state, now("21:46:30")?), wait(1710));
    assert_eq!(
        next_step(&cfg, &state, now("23:59:59")?),
        wait(21 * 3600 + 1801)
    );
    state.last_success_date = "2026-12-31".into();
    assert_eq!(next_step(&cfg, &state, now("21:30:00")?), wait(86400));
    state.last_success_date.clear();
    cfg.skip_ranges.push(RollCallVacationRange {
        name: String::new(),
        start: "2026-12-30".into(),
        end: "2026-12-31".into(),
    });
    assert_eq!(next_step(&cfg, &state, now("21:30:00")?), wait(86400));
    cfg.schedule.times.clear();
    assert_eq!(next_step(&cfg, &state, now("21:30:00")?), Step::Paused);
    Ok(())
}

#[test]
fn crypto_aes_cbc_py_marshal_double_encode_and_md5() {
    // RFC 1321 standard MD5 vectors
    assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        md5_hex(b"message digest"),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );

    // Python ensure_ascii=True + compact separators
    let val = json!({"city": "福州", "ok": true});
    let marshaled = String::from_utf8(py_marshal(&val).unwrap()).unwrap();
    assert_eq!(marshaled, r#"{"city":"\u798f\u5dde","ok":true}"#);

    // AES-128-CBC round-trip
    let cipher = encrypt_params(&val).unwrap();
    let plain = decrypt_params(&cipher).unwrap();
    assert_eq!(plain, marshaled);

    // Double percent-encoding preserves RFC 3986 unreserved and encodes % -> %25
    assert_eq!(percent_encode("a+b/c="), "a%2Bb%2Fc%3D");
    assert_eq!(encode_param("a+b="), "a%252Bb%253D");

    // AES-128-ECB block length
    let ecb = encrypt_ecb_block(b"0123456789abcdef", b"hello").unwrap();
    assert_eq!(ecb.len(), 16);

    // CSRF value deterministic check
    let v1 = compute_csrf_value("AbCdEfGhIjKlMnOpQrStUvWxYz012345");
    assert_eq!(v1.len(), 32);
    assert_eq!(v1, compute_csrf_value("AbCdEfGhIjKlMnOpQrStUvWxYz012345"));
}

#[test]
fn open_fzu_sealed_decrypts_aes_256_gcm_format() {
    let secret_key = b"0123456789abcdef0123456789abcdef";
    let mut h = Sha256::new();
    h.update(b"config");
    h.update([0u8]);
    h.update(secret_key);
    let key: [u8; 32] = h.finalize().into();
    let cipher = Aes256Gcm::new(&key.into());
    let nonce = Nonce::from([7u8; 12]);
    let ct = cipher
        .encrypt(
            &nonce,
            aead::Payload {
                msg: b"my-secret-token-1234567890",
                aad: b"enc:v1:",
            },
        )
        .unwrap();
    let mut blob = vec![7u8; 12];
    blob.extend_from_slice(&ct);
    let sealed = format!("enc:v1:{}", STANDARD.encode(blob));
    assert_eq!(
        open_fzu_sealed(&sealed, secret_key).unwrap(),
        "my-secret-token-1234567890"
    );
    assert_eq!(
        open_fzu_sealed("plain-value", secret_key).unwrap(),
        "plain-value"
    );
}

#[test]
fn normalize_actual_location_rules_and_idempotence() {
    let canonical = "旗山校区 福建省福州市闽侯县乌龙江北大道2号靠近福州大学旗山校区生活区X号楼";
    assert_eq!(normalize_actual_location(canonical), canonical);
    // Double mention deduplication
    let dup = "旗山校区 福建省福州市闽侯县上街镇福州大学旗山校区生活区X号楼靠近福州大学旗山校区生活区X号楼";
    assert_eq!(
        normalize_actual_location(dup),
        "旗山校区 福建省福州市闽侯县上街镇福州大学旗山校区生活区X号楼"
    );
    // Missing campus prefix when starting with admin prefix
    let no_prefix = "福建省福州市闽侯县学府南路28号\n靠近福州大学旗山校区生活区X号楼";
    assert_eq!(
        normalize_actual_location(no_prefix),
        "旗山校区 福建省福州市闽侯县学府南路28号 靠近福州大学旗山校区生活区X号楼"
            .replace(" 靠近", "靠近")
    );
    // Adjacent repeat collapse
    let adj = "旗山校区 福建省福州市闽侯县闽侯县乌龙江北大道2号";
    assert_eq!(
        normalize_actual_location(adj),
        "旗山校区 福建省福州市闽侯县乌龙江北大道2号"
    );
}

#[test]
fn cookie_bundle_parses_all_four_formats() {
    let (h1, n1) = parse_cookie_bundle("Cookie: foo=bar; SESSION=abc-123-def").unwrap();
    assert!(h1.starts_with("SESSION=abc-123-def"));
    assert_eq!(n1[0], "SESSION");

    let (h2, _) =
        parse_cookie_bundle(r#"[{"name":"a","value":"1"},{"name":"SESSION","value":"tok999"}]"#)
            .unwrap();
    assert!(h2.starts_with("SESSION=tok999"));

    let (h3, _) =
        parse_cookie_bundle("#HttpOnly_sso.fzu.edu.cn\tFALSE\t/\tTRUE\t0\tSESSION\tnetscape123")
            .unwrap();
    assert_eq!(h3, "SESSION=netscape123");

    let (h4, _) = parse_cookie_bundle("0f1e2d3c-4b5a-6789-abcd-ef0123456789").unwrap();
    assert_eq!(h4, "SESSION=0f1e2d3c-4b5a-6789-abcd-ef0123456789");
}

#[test]
fn vacation_and_location_pool_and_jitter() {
    let mut cfg = RollCallConfig::default();
    cfg.skip_ranges.push(RollCallVacationRange {
        name: "寒假".into(),
        start: "2026-01-15".into(),
        end: "2026-02-25".into(),
    });
    assert_eq!(
        matched_vacation(&cfg, NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()),
        Some("寒假".into())
    );
    assert_eq!(
        matched_vacation(&cfg, NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()),
        None
    );

    cfg.locations = vec![
        RollCallLocationItem {
            longitude: "119.20463".into(),
            latitude: "26.04920".into(),
            actual_location:
                "旗山校区 福建省福州市闽侯县乌龙江北大道2号靠近福州大学旗山校区生活区A楼".into(),
            weight: 1.0,
        },
        RollCallLocationItem {
            longitude: "119.20510".into(),
            latitude: "26.04880".into(),
            actual_location: "旗山校区 福建省福州市闽侯县乌龙江北大道2号靠近福州大学旗山校区教学楼"
                .into(),
            weight: 3.0,
        },
    ];
    let mut seq = [0.8_f64].into_iter();
    let p = resolve_location(&cfg, &mut || seq.next().unwrap_or(0.5)).unwrap();
    assert_eq!(p.label, "locations[1]");
    let (jlon, jlat) = jitter_location(p.lon, p.lat, 150.0, &mut || 0.25);
    assert!((jlon - p.lon).abs() < 0.005);
    assert!((jlat - p.lat).abs() < 0.005);
}

#[tokio::test]
async fn end_to_end_mock_sso_sms_probe_and_checkin() {
    let clock_in_hits = Arc::new(AtomicUsize::new(0));
    let clock_in_hits_srv = clock_in_hits.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");

    let server = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let hits = clock_in_hits_srv.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                    let hits = hits.clone();
                    async move {
                        let path = req.uri().path().to_owned();
                        let query = req.uri().query().unwrap_or("").to_owned();
                        let method = req.method().clone();
                        let csrf_key = req
                            .headers()
                            .get("Csrf-Key")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_owned);
                        let csrf_val = req
                            .headers()
                            .get("Csrf-Value")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_owned);
                        let cookie_hdr = req
                            .headers()
                            .get("cookie")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_owned();
                        let body_bytes = req
                            .into_body()
                            .collect()
                            .await
                            .map(|c| c.to_bytes())
                            .unwrap_or_default();
                        let body_str = String::from_utf8_lossy(&body_bytes).into_owned();

                        let resp = match (method.as_str(), path.as_str()) {
                            ("GET", "/login") => {
                                if cookie_hdr.contains("SESSION=valid-cookie-session") {
                                    Response::builder()
                                        .status(StatusCode::FOUND)
                                        .header(
                                            "Location",
                                            "/callback?token=TOKEN1234567890ABCDEFGHIJ",
                                        )
                                        .body(Full::new(Bytes::new()))
                                        .unwrap()
                                } else {
                                    let croypto = STANDARD.encode(b"0123456789abcdef");
                                    let html = format!(
                                        r#"<html><p id="login-croypto">{croypto}</p><p id="login-page-flowkey">flow-1</p></html>"#
                                    );
                                    Response::builder()
                                        .status(StatusCode::OK)
                                        .header("Set-Cookie", "SESSION=preauth-session; Path=/")
                                        .body(Full::new(Bytes::from(html)))
                                        .unwrap()
                                }
                            }
                            ("POST", "/login") => {
                                if body_str.contains("type=UsernamePassword") {
                                    let html = r#"<html><p id="sso-second">true</p><p id="second-auth-tip">非校内IP请短信验证</p><p id="phone-number">13800138000</p><p id="second-auth-user-id">2220001</p><p id="login-page-flowkey">flow-sms-2</p></html>"#;
                                    Response::builder()
                                        .status(StatusCode::OK)
                                        .body(Full::new(Bytes::from(html)))
                                        .unwrap()
                                } else if body_str.contains("type=smsLogin")
                                    && body_str.contains("password=654321")
                                {
                                    Response::builder()
                                        .status(StatusCode::FOUND)
                                        .header(
                                            "Location",
                                            "/authorize?token=SMSTOKEN9876543210ABCDEFG",
                                        )
                                        .body(Full::new(Bytes::new()))
                                        .unwrap()
                                } else {
                                    Response::builder()
                                        .status(StatusCode::UNAUTHORIZED)
                                        .body(Full::new(Bytes::from("bad")))
                                        .unwrap()
                                }
                            }
                            ("POST", "/api/protected/sms/publicNoToken/sendSmsCode") => {
                                let valid_csrf = csrf_key
                                    .as_deref()
                                    .zip(csrf_val.as_deref())
                                    .is_some_and(|(k, v)| compute_csrf_value(k) == v);
                                if !valid_csrf {
                                    Response::builder()
                                        .status(StatusCode::UNAUTHORIZED)
                                        .body(Full::new(Bytes::from(
                                            r#"{"code":401,"message":"Unauthorized"}"#,
                                        )))
                                        .unwrap()
                                } else {
                                    Response::builder()
                                        .status(StatusCode::OK)
                                        .body(Full::new(Bytes::from(
                                            r#"{"code":200,"data":{"result":true,"sendInterval":60,"expireTime":300}}"#,
                                        )))
                                        .unwrap()
                                }
                            }
                            ("POST", "/api/protected/sms/checkTokenResult") => {
                                if body_str.contains("654321") {
                                    Response::builder()
                                        .status(StatusCode::OK)
                                        .body(Full::new(Bytes::from(r#"{"code":200,"data":true}"#)))
                                        .unwrap()
                                } else {
                                    Response::builder()
                                        .status(StatusCode::OK)
                                        .body(Full::new(Bytes::from(
                                            r#"{"code":412,"data":{"errorCode":1320009}}"#,
                                        )))
                                        .unwrap()
                                }
                            }
                            ("POST", "/livecloud/project/fzu/attn/init.action") => {
                                let fpos =
                                    r#"{"range":[{"id":"c1","points":[]}],"mapType":"amap"}"#;
                                let payload = json!({
                                    "success": true,
                                    "code": 1,
                                    "data": {
                                        "userData": {"FState": "未签到", "FDefaultCampus": "c1", "FCollUnit": "u1", "FWay": 1},
                                        "paramsData": {"FStartTime": "21:30", "FEndTime": "23:59", "FLateTime": "23:59"},
                                        "schoolData": [{"FPosition": fpos}]
                                    }
                                });
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .body(Full::new(Bytes::from(payload.to_string())))
                                    .unwrap()
                            }
                            ("GET", "/livecloud/project/fzu/attn/check.action") => {
                                // Verify param decrypts cleanly and carries object-shaped range JSON
                                let encoded = query.strip_prefix("param=").unwrap_or("");
                                let once =
                                    url::form_urlencoded::parse(format!("p={encoded}").as_bytes())
                                        .next()
                                        .map(|(_, v)| v.into_owned())
                                        .unwrap_or_default();
                                let cipher =
                                    url::form_urlencoded::parse(format!("p={once}").as_bytes())
                                        .next()
                                        .map(|(_, v)| v.into_owned())
                                        .unwrap_or_default();
                                let plain = decrypt_params(&cipher).unwrap_or_default();
                                let obj: Value =
                                    serde_json::from_str(&plain).unwrap_or(Value::Null);
                                let range_str =
                                    obj.get("range").and_then(Value::as_str).unwrap_or("");
                                let ok_shape = range_str.starts_with('{')
                                    && range_str.contains(r#""mapType":"amap""#);
                                let body = if ok_shape {
                                    json!({"success": true, "code": 1, "data": [{"id": "c1", "name": "旗山校区"}]})
                                } else {
                                    json!({"success": false, "code": 0, "msg": "range shape mismatch"})
                                };
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .body(Full::new(Bytes::from(body.to_string())))
                                    .unwrap()
                            }
                            ("GET", "/livecloud/project/fzu/attn/currentTimestamp.action") => {
                                let body = json!({"success": true, "code": 1, "data": {"timestamp": 1_767_015_000_000i64}});
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .body(Full::new(Bytes::from(body.to_string())))
                                    .unwrap()
                            }
                            ("GET", "/livecloud/project/fzu/attn/clockIn.action") => {
                                hits.fetch_add(1, Ordering::SeqCst);
                                let body = json!({"success": true, "code": 1, "data": {"attn": {"ok": true}}});
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .body(Full::new(Bytes::from(body.to_string())))
                                    .unwrap()
                            }
                            _ => Response::builder()
                                .status(StatusCode::NOT_FOUND)
                                .body(Full::new(Bytes::new()))
                                .unwrap(),
                        };
                        Ok::<_, Infallible>(resp)
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });

    // 1. Cookie login test
    let tok_cookie = cookie_login_at(
        &format!("{base}/login"),
        &format!("{base}/cb"),
        "SESSION=valid-cookie-session",
    )
    .await
    .unwrap();
    assert_eq!(tok_cookie, "TOKEN1234567890ABCDEFGHIJ");

    // 2. Off-campus SSO -> SMS 2FA -> sendSmsCode (CSRF verified) -> verifyCode -> token
    let out = start_sso_login_at(
        &format!("{base}/login"),
        &format!("{base}/cb"),
        "2220001",
        "pw123",
    )
    .await
    .unwrap();
    let AuthOutcome::SecondAuthRequired(mut pending) = out else {
        panic!("expected second auth");
    };
    assert_eq!(pending.phone_masked(), "138****8000");
    let send_info = pending.send_code().await.unwrap();
    assert_eq!(send_info.interval_secs, 60);
    let sms_tok = pending.verify_code("654321").await.unwrap();
    assert_eq!(sms_tok, "SMSTOKEN9876543210ABCDEFG");

    // 3. Manager DPAPI persistence + dry-run probe (0 clockIn) + real check-in (1 clockIn)
    let tmp = std::env::temp_dir().join(format!("luma-rollcall-test-{}", uuid::Uuid::new_v4()));
    let mgr = RollCallManager::new_with_base_url(&tmp, base.clone());
    mgr.update_config(RollCallConfigPatch {
        token: Some(sms_tok.clone()),
        longitude: Some("119.20463".into()),
        latitude: Some("26.04920".into()),
        actual_location: Some(
            "福建省福州市闽侯县乌龙江北大道2号靠近福州大学旗山校区生活区X号楼".into(),
        ),
        location_jitter_m: Some(50.0),
        ..Default::default()
    })
    .unwrap();

    // Verify DPAPI encrypted on disk (raw file must NOT contain plaintext token)
    let raw_disk = std::fs::read_to_string(tmp.join("rollcall_config.json")).unwrap();
    assert!(!raw_disk.contains("SMSTOKEN9876543210ABCDEFG"));
    assert!(raw_disk.contains("dpapi:v1:"));

    // Reload from disk and verify decrypted state
    let mgr2 = RollCallManager::new_with_base_url(&tmp, base.clone());
    let snap = mgr2.status_snapshot();
    assert!(snap.has_credential);
    assert!(snap.has_location);
    assert!(snap.config.actual_location.starts_with("旗山校区 "));

    // Probe must NOT hit clockIn
    let probe = mgr2.run_now("probe", true, false).await.unwrap();
    assert!(probe.ok, "probe failed: {}", probe.message);
    assert_eq!(probe.run.as_ref().unwrap().status, "probe_ok");
    assert_eq!(clock_in_hits.load(Ordering::SeqCst), 0);

    // Real check-in MUST hit clockIn once and mark today_done
    let real = mgr2.run_now("manual", false, false).await.unwrap();
    assert!(real.ok, "checkin failed: {}", real.message);
    assert_eq!(real.run.as_ref().unwrap().status, "success");
    assert_eq!(clock_in_hits.load(Ordering::SeqCst), 1);
    assert!(mgr2.status_snapshot().today_done);

    // Parse init sanity
    let parsed = parse_init(&serde_json::Map::new()).unwrap();
    assert!(!parsed.has_plan);

    server.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}
