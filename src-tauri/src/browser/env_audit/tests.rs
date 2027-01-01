use super::{
    audit_fleet_profiles, audit_profile_config, auto_fix_profile_config, live::live_check,
    plan_geo_alignment,
};
use crate::browser::{engines::DetectedEngine, page_automation::LiveFingerprintProbe};
use crate::core::{
    model::{Profile, ProfileConfig, Route},
    vault::Result,
};
use crate::network::geo_policy::ProbeResult;

#[test]
fn geo_alignment_respects_blocks_validates_input_and_preserves_stronger_rtc() -> Result<()> {
    let mut cfg = ProfileConfig::default();
    cfg.fingerprint.geolocation_mode = "block".into();
    let mut probe = ProbeResult {
        ok: true,
        ip: "192.0.2.1".into(),
        timezone: "Europe/Paris".into(),
        latitude: Some(48.86),
        longitude: Some(2.35),
        country_code: "FR".into(),
        languages: vec!["fr-CA".into(), "fr".into()],
        ..Default::default()
    };
    let result = plan_geo_alignment(7, &mut cfg, &probe, "live_probe")?;
    assert_eq!(result.languages, probe.languages);
    assert_eq!(result.webrtc_mode, "disabled");
    assert!(result.latitude.is_none() && result.longitude.is_none());
    assert_eq!(cfg.fingerprint.geolocation_mode, "block");
    let stable = cfg.clone();
    probe.timezone = "No/Such_City".into();
    assert!(plan_geo_alignment(7, &mut cfg, &probe, "live_probe").is_err());
    probe.timezone = "Asia/Tokyo".into();
    probe.languages = vec!["not a language".into()];
    assert!(plan_geo_alignment(7, &mut cfg, &probe, "live_probe").is_err());
    assert_eq!(cfg, stable);
    cfg.fingerprint.geolocation_mode = "prompt".into();
    cfg.fingerprint.webrtc.clear();
    probe.longitude = None;
    probe.languages.clear();
    let result = plan_geo_alignment(7, &mut cfg, &probe, "cached_route")?;
    assert_eq!(result.webrtc_mode, "proxy_only");
    assert_eq!(result.languages[0], "fr-FR");
    assert!(result.latitude.is_none() && result.longitude.is_none());
    assert_eq!(cfg.fingerprint.geolocation_mode, "prompt");
    Ok(())
}

fn test_engines() -> Vec<DetectedEngine> {
    vec![DetectedEngine {
        family: "chromium".into(),
        name: "FP".into(),
        available: true,
        version: "148.0.7778.215".into(),
        path: "chrome.exe".into(),
        custom_path: String::new(),
        detected_name: "Fingerprint-Chromium".into(),
        is_fingerprint_patched: true,
        capabilities: vec![],
        active_kernel_id: String::new(),
        system_path: String::new(),
        system_name: String::new(),
        system_version: String::new(),
        fallback_notice: String::new(),
    }]
}

fn matching_probe(cfg: &ProfileConfig) -> LiveFingerprintProbe {
    let fp = &cfg.fingerprint;
    LiveFingerprintProbe {
        user_agent_data_platform: "Windows".into(),
        intl_locale: fp.languages[0].clone(),
        number_locale: fp.languages[0].clone(),
        collator_locale: fp.languages[0].clone(),
        user_agent: fp.effective_user_agent(),
        platform: fp.platform.clone(),
        hardware_concurrency: fp.cpu_cores.into(),
        device_memory: Some(fp.device_memory),
        device_pixel_ratio: fp.device_pixel_ratio,
        languages: fp.languages.clone(),
        timezone: fp.timezone.clone(),
        screen_width: fp.screen_width.into(),
        screen_height: fp.screen_height.into(),
        avail_height: fp.avail_height().into(),
        webgl_vendor: fp.webgl_vendor.clone(),
        webgl_renderer: fp.webgl_renderer.clone(),
        iframe_available: true,
        iframe_consistent: true,
        worker_consistent: Some(true),
        ..Default::default()
    }
}

#[test]
fn live_probe_accepts_older_payloads_and_decodes_optional_readings() -> Result<()> {
    let cfg = ProfileConfig::default();
    let mut payload = serde_json::to_value(matching_probe(&cfg))?;
    let fields = [
        "dateStringOffsetOk",
        "stealthToStringOk",
        "uaChPlatformVersion",
        "webgpuVendor",
    ];
    for field in fields {
        assert_eq!(
            payload.as_object_mut().unwrap().remove(field),
            Some(serde_json::Value::Null)
        );
    }
    let legacy: LiveFingerprintProbe = serde_json::from_value(payload.clone())?;
    assert_eq!(live_check(&cfg, &legacy).1, "pass");
    assert_eq!(legacy.date_string_offset_ok, None);
    assert_eq!(legacy.stealth_to_string_ok, None);
    assert_eq!(legacy.ua_ch_platform_version, None);
    assert_eq!(legacy.webgpu_vendor, None);

    payload["dateStringOffsetOk"] = true.into();
    payload["stealthToStringOk"] = false.into();
    payload["uaChPlatformVersion"] = "15.2.0".into();
    payload["webgpuVendor"] = "intel".into();
    let sample: LiveFingerprintProbe = serde_json::from_value(payload)?;
    assert_eq!(sample.date_string_offset_ok, Some(true));
    assert_eq!(sample.stealth_to_string_ok, Some(false));
    assert_eq!(sample.ua_ch_platform_version.as_deref(), Some("15.2.0"));
    assert_eq!(sample.webgpu_vendor.as_deref(), Some("intel"));
    Ok(())
}

#[test]
fn platform_version_drift_only_costs_one_live_point_when_reported_and_enabled() {
    let mut cfg = ProfileConfig::default();
    let mut live = matching_probe(&cfg);
    for (os, expected, other) in [
        ("10", "10.0.19045", "15.0.0"),
        ("11", "15.0.0", "10.0.19045"),
    ] {
        cfg.fingerprint.os_version = os.into();
        for version in [None, Some(""), Some(expected)] {
            live.ua_ch_platform_version = version.map(str::to_owned);
            assert_eq!(live_check(&cfg, &live).0, 4);
        }
        live.ua_ch_platform_version = Some(other.into());
        let (score, status, detail) = live_check(&cfg, &live);
        assert_eq!((score, status), (3, "fail"));
        assert!(detail.contains("UA-CH 平台版本"));
    }
    cfg.fingerprint.enabled = false;
    assert_eq!(live_check(&cfg, &live).0, 4);
}

#[test]
fn date_and_function_checks_share_the_existing_four_points() {
    let cfg = ProfileConfig::default();
    let mut sample = matching_probe(&cfg);
    for (date, native, expected) in [
        (Some(true), Some(true), 4),
        (Some(false), None, 3),
        (None, Some(false), 3),
        (Some(false), Some(false), 2),
    ] {
        sample.date_string_offset_ok = date;
        sample.stealth_to_string_ok = native;
        let report = audit_profile_config(&cfg, None, &[], Some(&sample));
        let check = report.checks.last().unwrap();
        assert_eq!((check.score, check.max_score), (expected, 4));
        assert_eq!(check.status, if expected == 4 { "pass" } else { "fail" });
        assert_eq!(
            check.detail.contains("Date.toString()"),
            date == Some(false)
        );
        assert_eq!(
            check.detail.contains("Function.prototype.toString"),
            native == Some(false)
        );
    }
    sample.webdriver = true;
    sample.iframe_consistent = false;
    sample.worker_consistent = Some(false);
    assert_eq!(live_check(&cfg, &sample).0, 0);
}

#[test]
fn live_probe_keeps_the_hundred_point_scale_and_reports_unavailable_capabilities() {
    let cfg = ProfileConfig::default();
    let fp = &cfg.fingerprint;
    let mut live = matching_probe(&cfg);
    let baseline = audit_profile_config(&cfg, None, &[], Some(&live));
    assert!(baseline.live_verified);
    assert_eq!(
        baseline
            .checks
            .iter()
            .map(|c| u16::from(c.max_score))
            .sum::<u16>(),
        100
    );
    assert_eq!(live_check(&cfg, &live).1, "pass");
    let mut system = test_engines();
    system[0].is_fingerprint_patched = false;
    system[0].version.clone_from(&fp.browser_version);
    let mut routed = cfg.clone();
    routed.fingerprint.seed = 42;
    routed.proxy = "http://127.0.0.1:30001".into();
    routed.bridge_always = true;
    let score = |sample: Option<&LiveFingerprintProbe>| {
        audit_profile_config(&routed, None, &system, sample).score
    };
    assert_eq!(score(None), 96);
    assert_eq!(score(Some(&live)), 100);
    live.hardware_concurrency += 1;
    assert!(score(Some(&live)) < 100);
    live.hardware_concurrency -= 1;
    live.device_memory = Some(0.5);
    assert!(score(Some(&live)) < 100);
    live.device_memory = Some(fp.device_memory);
    live.worker_consistent = None;
    assert!(score(Some(&live)) < 100);
    let skipped = live_check(&cfg, &live);
    assert_eq!((skipped.0, skipped.1), (4, "warn"));
    assert!(skipped.2.contains("未验证 Worker"));
    live.worker_consistent = Some(false);
    assert_eq!(live_check(&cfg, &live).0, 3);
    live.iframe_consistent = false;
    live.intl_locale = "zh-CN".into();
    live.avail_height = live.screen_height + 1;
    live.user_agent_data_platform = "Android".into();
    live.webgl_vendor = "other".into();
    let bad = audit_profile_config(&cfg, None, &[], Some(&live));
    assert_eq!(bad.score + 4, baseline.score);
    let item = bad.checks.last().unwrap();
    assert_eq!(item.status, "fail");
    for term in ["iframe", "Worker", "Intl", "UA-CH", "屏幕", "WebGL"] {
        assert!(item.detail.contains(term));
    }
    assert!(!audit_profile_config(&cfg, None, &[], None).live_verified);
}

#[test]
fn audit_detects_conflicts_and_auto_fix_raises_score_to_a_plus() {
    let mut cfg = ProfileConfig {
        proxy: "http://127.0.0.1:8080".into(),
        ..Default::default()
    };
    cfg.fingerprint.os = "windows".into();
    cfg.fingerprint.platform = "MacIntel".into();
    cfg.fingerprint.user_agent =
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/120.0.0.0".into();
    cfg.fingerprint.webrtc = "real".into();
    cfg.fingerprint.port_scan_protection = false;
    cfg.fingerprint.fonts_mode = "custom".into();
    cfg.fingerprint.fonts = vec!["SF Pro Text".into(), "PingFang SC".into()];
    cfg.fingerprint.webgl_renderer = "ANGLE (Apple, Apple M3)".into();

    let route = Route {
        id: "r1".into(),
        name: "Tokyo".into(),
        address: "http://127.0.0.1:8080".into(),
        country_code: "JP".into(),
        timezone: "Asia/Tokyo".into(),
        ..Default::default()
    };
    let detected = test_engines();

    let before = audit_profile_config(&cfg, Some(&route), &detected, None);
    assert!(
        before.score < 60,
        "expected low score before fix: {before:?}"
    );
    assert!(before.fixable_count >= 5);

    let fixed = auto_fix_profile_config(&mut cfg, Some(&route), &detected);
    assert!(fixed >= 5);
    let after = audit_profile_config(&cfg, Some(&route), &detected, None);
    assert_eq!(after.score, 100, "expected 100 after auto-fix: {after:?}");
    assert_eq!(after.grade, "A+");
    assert_eq!(after.fixable_count, 0);

    let fleet = audit_fleet_profiles(
        &[Profile {
            id: 1,
            config: after_cfg_clone(cfg),
            ..Default::default()
        }],
        &[route],
        &detected,
    );
    assert_eq!(fleet.total_profiles, 1);
    assert_eq!(fleet.average_score, 100);
    assert_eq!(fleet.a_plus_count, 1);
    assert_eq!(fleet.needs_fix_count, 0);
}

fn after_cfg_clone(c: ProfileConfig) -> ProfileConfig {
    c
}
