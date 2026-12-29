use super::camoucat::LaunchOptions;
use super::types::{LaunchMode, LaunchSpec};
use crate::browser::fingerprint_script;
use crate::core::model::Profile;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde_json::{Value, json};
use std::fs;

/// Prepares isolated `<profile_dir>/prefs.json`, document-start 46-item fingerprint userscript
/// (`<profile_dir>/userscripts/00-luma-fingerprint.js`), CLI arguments, and environment variables
/// for official Servo (`servoshell.exe` v0.9.0+), combining:
/// 1) Native Servo Rust prefs (`network_http_proxy_uri`, `intl_locale_override`, `dom_webrtc_enabled`,
///    `dom_geolocation_enabled` / test coordinates, `user_agent`)
/// 2) Native CLI flags (`--config-dir`, `--window-size`, `--screen-size`, `--device-pixel-ratio`,
///    `--user-agent`, `--layout-threads`, `--userscripts`, `--headless`)
/// 3) Document-start deterministic 46-item fingerprint script (Canvas/WebGL/Audio/Rects/Navigator/Timezone/Fonts/Ports).
pub fn prepare_servo_profile(profile: &Profile, spec: &LaunchSpec) -> Result<LaunchOptions> {
    let config = &profile.config;
    let fp = &config.fingerprint;
    let dir = spec.directory()?;
    if fp.enabled && !fp.user_agent.is_empty() {
        let ua = fp.effective_user_agent();
        if ua.trim_start().starts_with('-') || ua.chars().any(char::is_control) {
            return Err("User-Agent 参数无效".into());
        }
    }
    for file in ["prefs.json", "userscripts/00-luma-fingerprint.js"] {
        crate::core::paths::managed(&spec.profile_dir, std::path::Path::new(file))?;
    }

    fs::create_dir_all(&spec.profile_dir)?;
    let mut prefs_map = serde_json::Map::new();
    let mut env = Vec::new();
    if let Some(port) = spec.bridge_port()? {
        let proxy_uri = format!("http://127.0.0.1:{port}");
        prefs_map.insert("network_http_proxy_uri".into(), json!(proxy_uri));
        prefs_map.insert("network_https_proxy_uri".into(), json!(proxy_uri));
        prefs_map.insert("network_http_no_proxy".into(), json!(""));
        env.push(("HTTP_PROXY".into(), proxy_uri.clone()));
        env.push(("HTTPS_PROXY".into(), proxy_uri));
        env.push(("NO_PROXY".into(), String::new()));
    } else {
        prefs_map.insert("network_http_proxy_uri".into(), json!(""));
        prefs_map.insert("network_https_proxy_uri".into(), json!(""));
    }
    if fp.enabled {
        if !fp.user_agent.is_empty() {
            prefs_map.insert("user_agent".into(), json!(fp.effective_user_agent()));
        }
        if fp.language_mode != "system"
            && let Some(lang) = fp.languages.first()
            && !lang.trim().is_empty()
        {
            prefs_map.insert("intl_locale_override".into(), json!(lang.trim()));
        }
        if fp.webrtc == "disabled" {
            prefs_map.insert("dom_webrtc_enabled".into(), json!(false));
        }
        if config.restricted || fp.denies_location() {
            prefs_map.insert("dom_geolocation_enabled".into(), json!(false));
        } else if fp.emulates_location() {
            prefs_map.insert("dom_geolocation_enabled".into(), json!(true));
            prefs_map.insert("dom_geolocation_test_position_enabled".into(), json!(true));
            prefs_map.insert(
                "dom_geolocation_test_latitude".into(),
                json!(fp.geo_latitude),
            );
            prefs_map.insert(
                "dom_geolocation_test_longitude".into(),
                json!(fp.geo_longitude),
            );
            prefs_map.insert(
                "dom_geolocation_test_accuracy".into(),
                json!(fp.geo_accuracy),
            );
        }
    }
    fs::write(
        spec.profile_dir.join("prefs.json"),
        serde_json::to_vec_pretty(&Value::Object(prefs_map))?,
    )?;

    // Generate or remove document-start 46-item fingerprint userscript for Servo's `--userscripts`
    let userscripts_dir = spec.profile_dir.join("userscripts");
    let fp_script_path = userscripts_dir.join("00-luma-fingerprint.js");
    let mut use_userscripts = false;
    if let Some(script) = fingerprint_script::servo_script(fp, config.restricted) {
        fs::create_dir_all(&userscripts_dir)?;
        fs::write(&fp_script_path, script)?;
        use_userscripts = true;
    } else if fp_script_path.is_file() {
        let _ = fs::remove_file(&fp_script_path);
    }

    if fp.enabled && fp.timezone_mode != "system" && !fp.timezone.is_empty() {
        env.push(("TZ".into(), fp.timezone.clone()));
    }

    let mut args = vec![
        "--config-dir".into(),
        dir.into(),
        "--window-size".into(),
        format!(
            "{}x{}",
            config.width.clamp(320, 7680),
            config.height.clamp(240, 4320)
        ),
    ];
    if fp.enabled && fp.screen_mode == "custom" {
        args.push("--screen-size".into());
        args.push(format!("{}x{}", fp.screen_width, fp.screen_height));
    }
    if fp.enabled
        && fp.screen_mode == "custom"
        && fp.device_pixel_ratio > 0.0
        && fp.device_pixel_ratio.is_finite()
    {
        args.push("--device-pixel-ratio".into());
        args.push(fp.device_pixel_ratio.clamp(0.5, 4.0).to_string());
    }
    if fp.enabled && fp.cpu_cores > 0 {
        args.push("--layout-threads".into());
        args.push(fp.cpu_cores.clamp(1, 16).to_string());
    }
    if fp.enabled && !fp.user_agent.is_empty() {
        args.push("--user-agent".into());
        args.push(fp.effective_user_agent());
    }
    if use_userscripts
        && let Some(us_str) = userscripts_dir.to_str()
        && !us_str.is_empty()
    {
        args.push("--userscripts".into());
        args.push(us_str.to_owned());
    }
    if spec.launch_mode == LaunchMode::Headless {
        args.push("--headless".into());
    }
    if let Some(wd_port) = spec.webdriver_port.filter(|&p| p > 0) {
        args.push(format!("--webdriver={wd_port}"));
    }
    // `servoshell` accepts a single positional URL argument.
    let target_url = spec
        .urls
        .iter()
        .find(|u| !u.trim().is_empty())
        .map(String::as_str)
        .unwrap_or("about:blank");
    if target_url != "about:blank" && !valid(target_url) {
        return Err("启动页网址无效".into());
    }
    args.push(target_url.into());

    Ok((args, env))
}
