use super::bookmarks::sync_chromium_bookmarks;
use super::camoucat::prepare_camoucat_profile;
use super::chromium::build_chromium_flags;
use super::resolve::resolve_executable;
use super::servo::prepare_servo_profile;
use super::types::{DetectedEngine, EngineKind, LaunchMode, LaunchSpec, SYSTEM_KERNEL_ID};
use crate::browser::engine_manager::InstalledKernel;
use crate::browser::fingerprint_script;
use crate::core::model::Profile;
use crate::core::vault::Result;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;

use std::path::PathBuf;

fn patched_chromium_spec() -> LaunchSpec {
    LaunchSpec {
        profile_id: 1,
        kind: EngineKind::Chromium,
        executable: PathBuf::from(r"C:\engines\fp-chromium-148\chrome.exe"),
        engine_version: "148.0.7778.215".into(),
        is_fingerprint_patched: true,
        profile_dir: PathBuf::from(r"C:\data\sessions\1"),
        proxy_url: Some("http://127.0.0.1:19001".into()),
        cdp_port: Some(19002),
        webdriver_port: None,
        extensions: vec![],
        urls: vec!["https://example.com/".into()],
        background: true,
        launch_mode: LaunchMode::Visible,
        dark: false,
        performance_mode: "eco".into(),
    }
}

#[test]
fn desktop_platform_flags_match_cdp_metadata() -> Result<()> {
    let spec = patched_chromium_spec();
    for (os, version) in [
        ("windows", "10"),
        ("windows", "11"),
        ("macos", "15.2"),
        ("linux", ""),
    ] {
        let mut profile = Profile::default();
        let fp = &mut profile.config.fingerprint;
        fp.os = os.into();
        fp.os_version = version.into();
        fp.update_ua();
        let metadata = &fingerprint_script::user_agent_override(fp)["userAgentMetadata"];
        let expected = metadata["platformVersion"].as_str().unwrap();
        let flags = build_chromium_flags(&profile, &spec)?;
        assert!(flags.contains(&format!("--fingerprint-platform={os}")));
        assert!(flags.contains(&format!("--fingerprint-platform-version={expected}")));
        assert!(!flags.iter().any(|arg| arg.starts_with("--user-agent=")));
    }
    Ok(())
}

#[test]
fn mobile_profiles_use_one_effective_ua_and_no_desktop_platform_flags() -> Result<()> {
    let spec = patched_chromium_spec();
    for (os, marker) in [("android", "Android"), ("ios", "iPhone")] {
        let mut profile = Profile::default();
        let fp = &mut profile.config.fingerprint;
        fp.os = os.into();
        fp.os_version = "15".into();
        fp.user_agent.clear();
        let generated = fp.effective_user_agent();
        assert!(generated.contains(marker));
        for (mode, ua, expected) in [
            ("auto", "", generated.as_str()),
            ("auto", "stale", generated.as_str()),
            ("custom", "Custom Mobile", "Custom Mobile"),
        ] {
            profile.config.fingerprint.user_agent_mode = mode.into();
            profile.config.fingerprint.user_agent = ua.into();
            let flags = build_chromium_flags(&profile, &spec)?;
            assert!(flags.iter().any(|flag| flag.starts_with("--fingerprint=")));
            assert!(
                !flags
                    .iter()
                    .any(|flag| flag.starts_with("--fingerprint-platform"))
            );
            let agents: Vec<_> = flags
                .iter()
                .filter_map(|flag| flag.strip_prefix("--user-agent="))
                .collect();
            assert_eq!(agents, [expected]);
        }
        profile.config.fingerprint.enabled = false;
        let flags = build_chromium_flags(&profile, &spec)?;
        assert!(!flags.iter().any(|arg| arg.starts_with("--user-agent=")));
    }
    Ok(())
}

#[test]
fn prefers_installed_fingerprint_chromium_and_emits_cpp_flags() {
    let mut profile = Profile {
        id: 1,
        ..Default::default()
    };
    profile.config.fingerprint.seed = 424242;
    profile.config.fingerprint.os = "macos".into();
    profile.config.fingerprint.os_version = "15.2".into();
    profile.config.fingerprint.browser_version = "148".into();
    profile.config.fingerprint.timezone = "Asia/Tokyo".into();
    profile.config.fingerprint.languages = vec!["ja-JP".into(), "ja".into(), "en-US".into()];
    let spec = patched_chromium_spec();
    let flags = build_chromium_flags(&profile, &spec).unwrap();
    assert!(flags.iter().any(|a| a.starts_with("--fingerprint=")));
    assert!(!flags.contains(&"--force_low_power_gpu".into()));
    assert!(flags.contains(&"--use-angle=d3d11".into()));
    assert!(flags.contains(&"--disk-cache-size=134217728".into()));
    assert!(flags.contains(&"--media-cache-size=33554432".into()));
    let balanced = build_chromium_flags(
        &profile,
        &LaunchSpec {
            performance_mode: "balanced".into(),
            ..spec.clone()
        },
    )
    .unwrap();
    assert!(
        !balanced
            .iter()
            .any(|arg| arg.starts_with("--disk-cache-size="))
    );
    for arg in flags.iter().chain(&balanced) {
        for forbidden in [
            "--optimize-for-size",
            "max-old-space-size=512",
            "--disable-gpu-shader-disk-cache",
            "--enable-zero-copy",
        ] {
            assert!(!arg.contains(forbidden), "unexpected Chromium flag: {arg}");
        }
    }
    assert!(
        flags
            .iter()
            .any(|a| a.contains("HighEfficiencyModeAvailable"))
    );
    assert!(
        flags
            .iter()
            .any(|a| a.contains("SpareRendererForSitePerProcess"))
    );
    assert!(flags.contains(&"--enable-gpu-rasterization".into()));
    let ultra_headless_spec = LaunchSpec {
        launch_mode: LaunchMode::Headless,
        performance_mode: "ultra".into(),
        ..spec.clone()
    };
    let headless_flags = build_chromium_flags(&profile, &ultra_headless_spec).unwrap();
    let eco = build_chromium_flags(
        &profile,
        &LaunchSpec {
            performance_mode: "eco".into(),
            ..ultra_headless_spec.clone()
        },
    )
    .unwrap_or_default();
    for background in [&headless_flags, &eco] {
        assert!(background.iter().any(|a| a.contains("Prewarm")));
        assert!(!background.iter().any(|a| a == "--disable-extensions"));
    }
    assert!(eco.iter().any(|a| a == "--enable-gpu-rasterization"));
    assert!(!flags.iter().any(|a| a.contains("Prewarm")));
    assert!(headless_flags.contains(&"--disable-gpu".into()));
    assert!(headless_flags.contains(&"--renderer-process-limit=3".into()));
    let ultra_spec = LaunchSpec {
        performance_mode: "ultra".into(),
        ..spec.clone()
    };
    let ultra_flags = build_chromium_flags(&profile, &ultra_spec).unwrap();
    assert!(!ultra_flags.contains(&"--force_low_power_gpu".into()));
    assert!(ultra_flags.contains(&"--use-angle=d3d11".into()));
    assert!(ultra_flags.contains(&"--renderer-process-limit=3".into()));
    assert!(ultra_flags.contains(&"--process-per-site".into()));
    assert!(ultra_flags.contains(&"--disk-cache-size=33554432".into()));
    assert!(ultra_flags.contains(&"--media-cache-size=8388608".into()));
    for mode in [&flags, &ultra_flags, &balanced] {
        assert!(!mode.iter().any(|x| x == "--disable-gpu"
            || x == "--disable-gpu-compositing"
            || x == "--force_low_power_gpu"));
    }
    assert!(flags.contains(&"--fingerprint-platform=macos".into()));
    assert!(flags.contains(&"--fingerprint-brand=Chrome".into()));
    assert!(flags.contains(&"--fingerprint-brand-version=148.0.7778.215".into()));
    assert!(flags.contains(&"--accept-lang=ja-JP,ja,en-US".into()));
    assert!(!flags.contains(&"--disable-blink-features=AutomationControlled".into()));
    assert!(flags.contains(&"--timezone=Asia/Tokyo".into()));
    assert!(flags.contains(&"--proxy-server=http://127.0.0.1:19001".into()));
    assert!(!flags.iter().any(|a| a == "--headless=new"));
    assert!(!flags.iter().any(|a| a.starts_with("--user-agent=")));
    assert!(!flags.iter().any(|a| a.starts_with("--disable-spoofing=")));

    // Non-FP system Chrome fallback keeps --disable-blink-features=AutomationControlled
    let mut sys_spec = spec.clone();
    sys_spec.is_fingerprint_patched = false;
    sys_spec.executable = PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
    let sys_flags = build_chromium_flags(&profile, &sys_spec).unwrap();
    assert!(sys_flags.contains(&"--disable-blink-features=AutomationControlled".into()));

    // Verify automatic canvas crash guard for upstream regression 150.0.7871.186
    let mut reg_spec = spec;
    reg_spec.engine_version = "150.0.7871.186".into();
    let reg_flags = build_chromium_flags(&profile, &reg_spec).unwrap();
    assert!(reg_flags.contains(&"--disable-spoofing=canvas".into()));
}

#[test]
fn resolves_fingerprint_chromium_over_system_chrome_and_prepares_camoucat() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("luma-v2-eng-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let fp_exe = dir.join("fp_chrome.exe");
    let sys_exe = dir.join("sys_chrome.exe");
    fs::write(&fp_exe, b"fp")?;
    fs::write(&sys_exe, b"sys")?;

    let installed = vec![InstalledKernel {
        id: "fp-chromium-150.0.7871.186".into(),
        family: "chromium".into(),
        name: "Fingerprint-Chromium".into(),
        version: "150.0.7871.186".into(),
        executable: fp_exe.display().to_string(),
        sha256: String::new(),
        is_fingerprint_patched: true,
        installed_at: 1,
        disk_size_bytes: 0,
    }];
    let detected = vec![DetectedEngine {
        family: "chromium".into(),
        name: "Chrome".into(),
        available: true,
        version: "159.0.0.0".into(),
        path: sys_exe.display().to_string(),
        custom_path: String::new(),
        detected_name: "Google Chrome".into(),
        is_fingerprint_patched: false,
        capabilities: vec![],
        active_kernel_id: SYSTEM_KERNEL_ID.into(),
        system_path: sys_exe.display().to_string(),
        system_name: "Google Chrome".into(),
        system_version: "159.0.0.0".into(),
        fallback_notice: String::new(),
    }];
    let resolved = resolve_executable(
        EngineKind::Chromium,
        "",
        &BTreeMap::new(),
        &installed,
        &detected,
    )?;
    assert_eq!(resolved.executable, fp_exe);
    assert!(resolved.is_fingerprint_patched);

    // Missing pinned kernel smoothly falls back to Fingerprint-Chromium with a clear notice
    let resolved_missing_pin = resolve_executable(
        EngineKind::Chromium,
        "deleted-kernel-v999",
        &BTreeMap::new(),
        &installed,
        &detected,
    )?;
    assert_eq!(resolved_missing_pin.executable, fp_exe);
    assert!(
        resolved_missing_pin
            .fallback_notice
            .as_deref()
            .is_some_and(|m| m.contains("deleted-kernel-v999"))
    );

    // Switching active kernel explicitly to SYSTEM_KERNEL_ID selects system Google Chrome
    let mut active_sys = BTreeMap::new();
    active_sys.insert("chromium".into(), SYSTEM_KERNEL_ID.into());
    let resolved_sys =
        resolve_executable(EngineKind::Chromium, "", &active_sys, &installed, &detected)?;
    assert_eq!(resolved_sys.executable, sys_exe);
    assert!(!resolved_sys.is_fingerprint_patched);

    let mut profile = Profile {
        id: 2,
        ..Default::default()
    };
    profile.config.fingerprint.timezone = "Asia/Tokyo".into();
    profile.config.fingerprint.webrtc = "replace".into();
    profile.config.fingerprint.webrtc_public_ip = "203.0.113.42".into();
    profile.config.fingerprint.do_not_track = "on".into();
    let spec = LaunchSpec {
        profile_id: 2,
        kind: EngineKind::Camoucat,
        executable: dir.join("camoucat.exe"),
        engine_version: "159.0".into(),
        is_fingerprint_patched: true,
        profile_dir: dir.join("camou_prof"),
        proxy_url: Some("http://127.0.0.1:19010".into()),
        cdp_port: None,
        webdriver_port: None,
        extensions: vec![],
        urls: vec!["https://example.com/".into()],
        background: true,
        launch_mode: LaunchMode::Visible,
        dark: true,
        performance_mode: "eco".into(),
    };
    let (args, env) = prepare_camoucat_profile(&profile, &spec)?;
    assert!(args.contains(&"-no-remote".into()));
    assert!(args.contains(&"https://example.com/".into()));
    let camou_cfg_str = env
        .iter()
        .find(|(k, _)| k == "CAMOU_CONFIG")
        .map(|(_, v)| v.as_str())
        .expect("CAMOU_CONFIG missing");
    let camou_cfg: Value = serde_json::from_str(camou_cfg_str)?;
    assert_eq!(camou_cfg["timezone"], "Asia/Tokyo");
    assert_eq!(camou_cfg["webrtc:ipv4"], "203.0.113.42");
    assert!(camou_cfg["navigator.userAgent"].as_str().is_some());
    assert!(camou_cfg["webGl:renderer"].as_str().is_some());
    assert!(env.iter().any(|(k, _)| k == "CAMOUFOX_CONFIG"));
    assert!(env.iter().any(|(k, v)| k == "TZ" && v == "Asia/Tokyo"));
    let user_js = fs::read_to_string(spec.profile_dir.join("user.js"))?;
    assert!(user_js.contains("network.proxy.http_port\", 19010"));
    assert!(user_js.contains("privacy.donottrackheader.enabled\", true"));
    assert!(user_js.contains("layout.css.prefers-color-scheme.content-override\", 0"));

    // Verify Chromium Default/Bookmarks lossless merge preserves user's own bookmarks
    let bm_dir = dir.join("cr_bm_prof");
    fs::create_dir_all(bm_dir.join("Default"))?;
    fs::write(
        bm_dir.join("Default").join("Bookmarks"),
        json!({
            "checksum": "old",
            "roots": {
                "bookmark_bar": {
                    "children": [{
                        "date_added": "1",
                        "id": "5",
                        "name": "Existing User Bookmark",
                        "type": "url",
                        "url": "https://user-kept.example.test/"
                    }],
                    "id": "1",
                    "name": "Bookmarks bar",
                    "type": "folder"
                }
            },
            "version": 1
        })
        .to_string(),
    )?;
    profile.set_bookmarks(vec![
        crate::core::model::BookmarkItem {
            title: "Amazon Seller".into(),
            url: "https://sellercentral.amazon.com/".into(),
        },
        crate::core::model::BookmarkItem {
            title: "Existing User Bookmark".into(),
            url: "https://user-kept.example.test/".into(),
        },
    ])?;
    sync_chromium_bookmarks(&bm_dir, &profile)?;
    let merged: Value =
        serde_json::from_slice(&fs::read(bm_dir.join("Default").join("Bookmarks"))?)?;
    let bar_children = merged["roots"]["bookmark_bar"]["children"]
        .as_array()
        .unwrap();
    assert_eq!(bar_children.len(), 2);
    assert!(
        bar_children
            .iter()
            .any(|c| c["url"] == "https://user-kept.example.test/")
    );
    assert!(
        bar_children
            .iter()
            .any(|c| c["url"] == "https://sellercentral.amazon.com/")
    );
    let cr_prefs: Value =
        serde_json::from_slice(&fs::read(bm_dir.join("Default").join("Preferences"))?)?;
    assert_eq!(cr_prefs["bookmark_bar"]["show_on_all_tabs"], true);

    // Verify zero-noise passthrough emits all 5 --disable-spoofing tokens while preserving --fingerprint & --timezone
    let mut zero_noise_profile = profile.clone();
    zero_noise_profile.config.fingerprint.enabled = true;
    zero_noise_profile.config.fingerprint.os = "windows".into();
    zero_noise_profile.config.fingerprint.os_version = "11".into();
    zero_noise_profile.config.fingerprint.timezone_mode = "custom".into();
    zero_noise_profile.config.fingerprint.timezone = "Asia/Tokyo".into();
    zero_noise_profile.config.fingerprint.fonts_mode = "real".into();
    zero_noise_profile.config.fingerprint.audio = "real".into();
    zero_noise_profile.config.fingerprint.canvas = "real".into();
    zero_noise_profile.config.fingerprint.client_rects = "real".into();
    zero_noise_profile.config.fingerprint.webgl_image = "real".into();
    zero_noise_profile.config.fingerprint.webgl_metadata = "real".into();
    let zero_spec = LaunchSpec {
        profile_id: 9,
        kind: EngineKind::Chromium,
        executable: dir.join("fp-chromium").join("chrome.exe"),
        engine_version: "148.0.7778.215".into(),
        is_fingerprint_patched: true,
        profile_dir: dir.join("zero_noise_prof"),
        proxy_url: None,
        cdp_port: Some(19222),
        webdriver_port: None,
        extensions: vec![],
        urls: vec![],
        background: true,
        launch_mode: LaunchMode::Visible,
        dark: false,
        performance_mode: "eco".into(),
    };
    let zero_flags = build_chromium_flags(&zero_noise_profile, &zero_spec)?;
    assert!(
        zero_flags
            .iter()
            .any(|f| f == "--disable-spoofing=font,audio,canvas,clientrects,gpu"),
        "expected all 5 disable-spoofing tokens, got: {zero_flags:?}"
    );
    assert!(zero_flags.iter().any(|f| f.starts_with("--fingerprint=")));
    assert!(zero_flags.iter().any(|f| f == "--timezone=Asia/Tokyo"));

    // Verify AI Headless & Stealth flags preserve full fingerprint + proxy isolation
    let mut headless_spec = zero_spec.clone();
    headless_spec.launch_mode = LaunchMode::Headless;
    let headless_flags = build_chromium_flags(&zero_noise_profile, &headless_spec)?;
    assert!(headless_flags.contains(&"--headless=new".into()));
    assert!(headless_flags.contains(&"--disable-backgrounding-occluded-windows".into()));
    assert!(
        headless_flags
            .iter()
            .any(|f| f.starts_with("--fingerprint="))
    );

    let mut stealth_spec = zero_spec;
    stealth_spec.background = false;
    stealth_spec.launch_mode = LaunchMode::Stealth;
    let stealth_flags = build_chromium_flags(&zero_noise_profile, &stealth_spec)?;
    assert!(!stealth_flags.contains(&"--headless=new".into()));
    assert!(stealth_flags.contains(&"--disable-backgrounding-occluded-windows".into()));
    assert!(
        stealth_flags
            .iter()
            .any(|f| f.starts_with("--window-position=-24000,-24000"))
    );

    // Verify Servo (Rust parallel rendering engine) profile preparation, prefs.json proxy wiring & headless flag
    assert_eq!(EngineKind::parse("servo"), EngineKind::Servo);
    assert_eq!(EngineKind::parse("servoshell"), EngineKind::Servo);
    let servo_dir = dir.join("servo_prof");
    let servo_spec = LaunchSpec {
        profile_id: 10,
        kind: EngineKind::Servo,
        executable: dir.join("servo-0.9.0").join("servoshell.exe"),
        engine_version: "0.9.0".into(),
        is_fingerprint_patched: false,
        profile_dir: servo_dir.clone(),
        proxy_url: Some("http://127.0.0.1:19888".into()),
        cdp_port: None,
        webdriver_port: Some(19444),
        extensions: vec![],
        urls: vec![
            "https://servo.org/".into(),
            "https://ignored-second.example/".into(),
        ],
        background: true,
        launch_mode: LaunchMode::Headless,
        dark: false,
        performance_mode: "eco".into(),
    };
    let (sv_args, sv_env) = prepare_servo_profile(&zero_noise_profile, &servo_spec)?;
    assert!(sv_args.contains(&"--config-dir".into()));
    assert!(sv_args.contains(&"--headless".into()));
    assert!(sv_args.contains(&"--window-size".into()));
    assert!(sv_args.contains(&"--userscripts".into()));
    assert!(sv_args.contains(&"--layout-threads".into()));
    assert!(sv_args.contains(&"--webdriver=19444".into()));
    assert_eq!(
        sv_args.last().map(String::as_str),
        Some("https://servo.org/")
    );
    assert!(!sv_args.iter().any(|a| a.contains("ignored-second")));
    assert!(
        sv_env
            .iter()
            .any(|(k, v)| k == "HTTP_PROXY" && v == "http://127.0.0.1:19888")
    );
    assert!(
        sv_env
            .iter()
            .any(|(k, v)| k == "HTTPS_PROXY" && v == "http://127.0.0.1:19888")
    );
    assert!(sv_env.iter().any(|(k, v)| k == "TZ" && v == "Asia/Tokyo"));
    let sv_prefs: Value = serde_json::from_slice(&fs::read(servo_dir.join("prefs.json"))?)?;
    assert_eq!(sv_prefs["network_http_proxy_uri"], "http://127.0.0.1:19888");
    assert_eq!(
        sv_prefs["network_https_proxy_uri"],
        "http://127.0.0.1:19888"
    );
    assert_eq!(sv_prefs["network_http_no_proxy"], "");
    assert_eq!(
        sv_prefs["intl_locale_override"],
        zero_noise_profile.config.fingerprint.languages[0]
    );
    let sv_script =
        fs::read_to_string(servo_dir.join("userscripts").join("00-luma-fingerprint.js"))?;
    assert_eq!(
        Some(sv_script.as_str()),
        fingerprint_script::servo_script(
            &zero_noise_profile.config.fingerprint,
            zero_noise_profile.config.restricted,
        )
        .as_deref()
    );
    assert!(sv_script.contains("Asia/Tokyo"));
    assert!(sv_script.contains(&zero_noise_profile.config.fingerprint.seed.to_string()));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn servo_profile_keeps_cli_prefs_and_worker_policy_in_sync() -> Result<()> {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut profile = Profile::default();
    let fp = &mut profile.config.fingerprint;
    fp.os = "macos".into();
    fp.os_version = "15.2".into();
    fp.languages = vec!["ja-JP".into(), "ja".into()];
    fp.timezone = "Asia/Tokyo".into();
    fp.device_pixel_ratio = 2.;
    fp.screen_width = 1440;
    fp.screen_height = 900;
    fp.update_ua();
    for issue in crate::browser::fingerprint::validate_fingerprint_coherence(fp) {
        fp.repair(issue);
    }
    let spec = LaunchSpec {
        profile_id: 1,
        kind: EngineKind::Servo,
        executable: dir.join("servoshell.exe"),
        engine_version: "0.9.0".into(),
        is_fingerprint_patched: false,
        profile_dir: dir.clone(),
        proxy_url: None,
        cdp_port: None,
        webdriver_port: Some(19444),
        extensions: vec![],
        urls: vec![],
        background: true,
        launch_mode: LaunchMode::Headless,
        dark: false,
        performance_mode: "eco".into(),
    };
    let (args, env) = prepare_servo_profile(&profile, &spec)?;
    let fp = &profile.config.fingerprint;
    let prefs: Value = serde_json::from_slice(&fs::read(dir.join("prefs.json"))?)?;
    assert_eq!(prefs["user_agent"], fp.effective_user_agent());
    assert_eq!(prefs["dom_webrtc_enabled"], false);
    assert_eq!(prefs["intl_locale_override"], "ja-JP");
    for pair in [
        ["--user-agent", &fp.effective_user_agent()],
        ["--screen-size", "1440x900"],
        ["--device-pixel-ratio", "2"],
        ["--layout-threads", "8"],
    ] {
        assert!(args.windows(2).any(|a| a == pair));
    }
    assert!(env.contains(&("TZ".into(), "Asia/Tokyo".into())));
    let file = dir.join("userscripts/00-luma-fingerprint.js");
    let js = fs::read_to_string(&file)?;
    for term in [
        "WebGLRenderingContext",
        "WebGL2RenderingContext",
        "OffscreenCanvas",
        "buildWorkerPrelude",
        "SharedWorker",
        "installIntl",
        "DateTimeFormat",
        "NumberFormat",
        "Collator",
        "getTimezoneOffset",
        "ja-JP",
        "Asia/Tokyo",
        r#""availHeight":875"#,
        r#""denyRtc":true"#,
        "iceTransportPolicy",
        "RTCPeerConnection",
        &fp.webgl_renderer,
    ] {
        assert!(js.contains(term), "{term}");
    }
    profile.config.fingerprint.enabled = false;
    let (args, env) = prepare_servo_profile(&profile, &spec)?;
    assert!(!file.exists() && !args.contains(&"--userscripts".into()));
    assert!(!env.iter().any(|(key, _)| key == "TZ"));
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn engine_paths_must_be_local_and_unambiguous() {
    use super::process::local_path;
    use std::path::Path;
    for path in [
        r"chrome.exe",
        r"C:browser.exe",
        r"\\remote\share\chrome.exe",
        r"C:\dir\..\untrusted.exe",
        r"C:\data:other.exe",
        r"\\.\pipe\x.exe",
    ] {
        assert!(!local_path(Path::new(path)));
    }
    assert!(local_path(Path::new(
        r"C:\Program Files\Browser\chrome.exe"
    )));
}

#[test]
fn launch_rejects_invalid_bridge_and_positional_flags() {
    let mut spec = LaunchSpec {
        profile_id: 1,
        kind: EngineKind::Chromium,
        executable: "chrome.exe".into(),
        engine_version: String::new(),
        is_fingerprint_patched: false,
        profile_dir: "unused".into(),
        proxy_url: None,
        cdp_port: None,
        webdriver_port: None,
        extensions: vec![],
        urls: vec!["--invalid".into()],
        background: true,
        launch_mode: LaunchMode::Headless,
        dark: false,
        performance_mode: String::new(),
    };
    assert!(spec.append_urls(&mut vec![]).is_err());
    for url in [
        "http://localhost:20",
        "http://127.0.0.1:0",
        "http://127.0.0.1:23/",
        "http://127.0.0.1:65536",
    ] {
        spec.proxy_url = Some(url.into());
        assert!(spec.bridge_port().is_err());
    }
}

#[test]
fn chromium_keeps_minimized_renderers_active() -> Result<()> {
    for mode in [
        LaunchMode::Visible,
        LaunchMode::Stealth,
        LaunchMode::Headless,
    ] {
        for perf in ["balanced", "eco", "ultra"] {
            let flags = build_chromium_flags(
                &Profile::default(),
                &LaunchSpec {
                    launch_mode: mode,
                    performance_mode: perf.into(),
                    ..patched_chromium_spec()
                },
            )?;
            for arg in [
                "--disable-backgrounding-occluded-windows",
                "--disable-renderer-backgrounding",
                "--disable-background-timer-throttling",
                "--disable-ipc-flooding-protection",
            ] {
                assert_eq!(flags.iter().filter(|v| *v == arg).count(), 1);
            }
            for feature in ["CalculateNativeWinOcclusion", "IntensiveWakeUpThrottling"] {
                assert_eq!(
                    flags
                        .iter()
                        .filter_map(|v| v.strip_prefix("--disable-features="))
                        .flat_map(|v| v.split(','))
                        .filter(|v| *v == feature)
                        .count(),
                    1
                );
            }
        }
    }
    Ok(())
}
