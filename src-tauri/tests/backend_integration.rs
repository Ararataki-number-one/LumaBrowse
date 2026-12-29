use lumabrowse_lib::core::state::AppState;
use lumabrowse_lib::extensions::hub::unique_id;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

// Run by the Windows drill in a disposable workspace after the packaged app
// exits. Neither decrypted records nor fixture commands enter the desktop IPC.
#[test]
fn golden_upgrade_verifier() -> lumabrowse_lib::core::vault::Result<()> {
    use lumabrowse_lib::{
        browser::{cookies, hibernation, snapshots},
        core::storage::Storage,
        updater,
    };
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};

    let dir = env::current_dir()?;
    let Some(operation) = env::var_os("LUMA_GOLDEN_CHECK") else {
        // A directory with a manifest but no payload must fail closed.
        let dir = env::temp_dir().join(unique_id("invalid-package"));
        fs::create_dir(&dir)?;
        fs::write(dir.join("SHA256SUMS.txt"), b"")?;
        assert!(updater::locate_and_verify_extracted_package(&dir).is_err());
        fs::remove_dir_all(dir)?;
        return Ok(());
    };
    assert!(
        dir.starts_with(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .ok_or("root")?
                .join("v50.tmp/install-test")
        )
    );
    assert_eq!(dir, env::temp_dir());
    if operation == "archive" {
        let archive = dir.join("candidate.zip");
        let stage = dir.join("stage");
        assert!(!stage.try_exists()?);
        updater::extract_update_zip_safe(&archive, &stage)?;
        let verified = updater::locate_and_verify_extracted_package(&stage)?;
        let portable = dir.join("portable");
        updater::apply_staged_files_atomic(&portable, &verified)?;
        assert_eq!(
            updater::sha256_file(&portable.join("LumaBrowse.exe"))?,
            updater::sha256_file(&verified.join("LumaBrowse.exe"))?
        );
        println!("verified={}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    assert_eq!(operation, "data");
    let data = dir.join("data");
    assert!(data.join("lumabrowse.redb").is_file());
    let storage = Storage::open(&data)?;
    let lib = storage.load_library()?;
    let (ok, checked, healthy, corrupt) = storage.verify_redb_dpapi_health();
    assert!(ok && checked > 0 && checked == healthy && corrupt == 0);
    assert!(!lib.prefs.api_token.is_empty());
    assert!(lib.routes.iter().all(|r| r.address.contains('@')));
    assert!(
        lib.accounts
            .iter()
            .all(|a| !a.password.is_empty() && !a.totp_secret.is_empty())
    );
    // Compare the full unmasked library, including credentials, instead of
    // comparing masked values or randomly salted ciphertext. Serialize through
    // Value for stable map key ordering across separate processes.
    let mut records = vec![
        serde_json::to_value(&lib)?,
        serde_json::to_value(hibernation::load_hibernated(&data))?,
    ];
    let mut restored = 0;
    for p in &lib.profiles {
        let mut metas = snapshots::list_snapshots(&data, p.id);
        metas.sort_by(|a, b| a.id.cmp(&b.id));
        for meta in metas {
            let snapshot = snapshots::load_snapshot_for_restore(&data, p.id, &meta.id)?;
            assert!(snapshot.config == p.config && snapshot.config.proxy.contains('@'));
            assert!(snapshot.urls == p.config.pages && !snapshot.urls.is_empty());
            let pending = cookies::read_pending(&data, p.id)?;
            assert!(snapshot.cookies == pending && !pending.is_empty());
            records.push(serde_json::to_value((
                snapshot.meta,
                snapshot.config,
                snapshot.urls,
                snapshot.cookies,
            ))?);
            restored += 1;
        }
    }
    assert_eq!(restored, 2);
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&records)?);
    println!("decoded={:x}", Sha256::digest(&*bytes));
    Ok(())
}

/// The packaged loopback suite also runs this test executable against its own
/// new temporary directory. No fixture injection is compiled into the client.
#[test]
fn cached_geo_route_roundtrip() {
    use lumabrowse_lib::core::{model::now, storage::Storage};
    use lumabrowse_lib::network::geo_policy::ProbeResult;
    let export = std::env::var_os("LUMA_ARENA_EXPORT").is_some_and(|v| v == "1");
    let parent = std::env::temp_dir();
    let dir = if export {
        assert!(
            parent
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("v450-")
        );
        parent.join("data")
    } else {
        parent.join(unique_id("geo-roundtrip"))
    };
    std::fs::create_dir(&dir).unwrap();
    let storage = Storage::open(&dir).unwrap();
    let mut lib = storage.load_library().unwrap();
    lib.prefs.auto_check_updates = false;
    lib.prefs.kernel_auto_check_updates = false;
    lib.prefs.show_startup_dashboard = false;
    let addr = "http://127.0.0.1:9";
    lib.save_route(None, "Loopback", addr, "", "").unwrap();
    let route = &mut lib.routes[0];
    let sample = ProbeResult {
        ok: true,
        ip: "203.0.113.42".into(),
        country_code: "JP".into(),
        timezone: "Asia/Tokyo".into(),
        latitude: Some(35.6762),
        longitude: Some(139.6503),
        at: now(),
        ..Default::default()
    };
    route.record_probe(&sample);
    let cfg = &mut lib.profiles[0].config;
    cfg.proxy = route.address.clone();
    cfg.fingerprint.webrtc = "real".into();
    cfg.fingerprint.timezone = "UTC".into();
    cfg.fingerprint.languages = vec!["en-US".into(), "en".into()];
    cfg.fingerprint.geolocation_mode = "prompt".into();
    storage.save_library(&lib).unwrap();
    drop(storage);
    let storage = Storage::open(&dir).unwrap();
    let saved = storage.load_library().unwrap();
    let probe = saved.routes[0].fresh_geo(now()).unwrap();
    assert_eq!(probe.ip, sample.ip);
    assert_eq!(probe.latitude, sample.latitude);
    assert_eq!(probe.longitude, sample.longitude);
    assert_eq!(saved.profiles[0].config.proxy, saved.routes[0].address);
    assert!(
        serde_json::to_value(saved.routes[0].view())
            .unwrap()
            .get("cachedProbe")
            .is_none()
    );
    drop(storage);
    if !export {
        std::fs::remove_dir_all(dir).unwrap();
    }
}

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
