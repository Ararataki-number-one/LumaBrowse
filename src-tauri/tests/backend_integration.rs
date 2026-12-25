use lumabrowse_lib::core::state::AppState;
use lumabrowse_lib::extensions::hub::unique_id;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

fn http_get(port: u16, path: &str, token: &str) -> (u16, serde_json::Value) {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    let code = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, serde_json::from_str(body).unwrap())
}

#[test]
fn app_state_control_api_http_and_token_rotation() {
    let dir = std::env::temp_dir().join(unique_id("luma-v2-int"));
    std::fs::create_dir_all(&dir).unwrap();
    let state = AppState::init(dir.clone(), dir.clone()).unwrap();

    assert_eq!(state.library.read().unwrap().profiles.len(), 1);
    assert!(!state.control_api_status().enabled);

    let status = state
        .start_or_stop_control_api(None, true, Some(19877))
        .unwrap();
    assert!(status.enabled && status.running && status.has_token);
    assert!(state.dpapi_status().encrypted_api_token);

    let rt: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("control_api.json")).unwrap())
            .unwrap();
    let port = rt["port"].as_u64().unwrap() as u16;
    let tok1 = rt["token"].as_str().unwrap().to_owned();

    let (code, body) = http_get(port, "/api/v1/health", &tok1);
    assert_eq!(code, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));

    // Rotate token: old token returns 401, new token returns 200
    state.rotate_control_api_token(None).unwrap();
    assert_eq!(http_get(port, "/api/v1/health", &tok1).0, 401);
    let rt2: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("control_api.json")).unwrap())
            .unwrap();
    let tok2 = rt2["token"].as_str().unwrap();
    assert_eq!(http_get(port, "/api/v1/profiles", tok2).0, 200);

    // v2.14.0: Verify /api/tabs, /api/v1/tabs, /api/system/integrity & /api/v1/system/integrity
    // enforce Bearer auth (401 without valid token) and leak zero secrets when authorized (200)
    assert_eq!(http_get(port, "/api/tabs", "").0, 401);
    assert_eq!(http_get(port, "/api/v1/tabs", "wrong-tok").0, 401);
    assert_eq!(http_get(port, "/api/system/integrity", "").0, 401);
    assert_eq!(http_get(port, "/api/v1/system/integrity", &tok1).0, 401);

    let (code_tabs, body_tabs) = http_get(port, "/api/tabs", tok2);
    assert_eq!(code_tabs, 200);
    assert_eq!(body_tabs["count"], 0);
    assert!(body_tabs["tabs"].is_array());
    assert_eq!(http_get(port, "/api/v1/tabs", tok2).0, 200);

    let (code_int, body_int) = http_get(port, "/api/system/integrity", tok2);
    assert_eq!(code_int, 200);
    assert_eq!(body_int["healthy"], true);
    assert_eq!(body_int["redbOk"], true);
    assert_eq!(body_int["dpapiCorrupted"], 0);
    let raw_int = body_int.to_string();
    assert!(!raw_int.contains(tok2));
    assert!(!raw_int.contains("dpapi:v1:"));
    assert_eq!(http_get(port, "/api/v1/system/integrity", tok2).0, 200);

    state.shutdown_all();
    assert!(!dir.join("control_api.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
