use super::types::{LaunchMode, LaunchSpec};
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::Profile;
use crate::core::vault::Result;
use serde_json::{Value, json};
use std::fs;

fn camoucat_config(fp: &FingerprintConfig) -> Value {
    if !fp.enabled {
        return json!({});
    }
    let mut config = json!({
        "os": fp.os,
        "navigator.userAgent": fp.effective_user_agent(),
        "navigator.platform": fp.platform,
        "navigator.hardwareConcurrency": fp.cpu_cores,
        "navigator.deviceMemory": fp.device_memory,
        "webrtc": fp.webrtc,
    });
    if fp.language_mode != "system" {
        config["navigator.languages"] = json!(fp.languages);
        config["navigator.language"] = json!(fp.languages.first());
    }
    if fp.timezone_mode != "system" {
        config["timezone"] = json!(fp.timezone);
    }
    if fp.screen_mode != "real" {
        config["screen.width"] = json!(fp.screen_width);
        config["screen.height"] = json!(fp.screen_height);
    }
    if fp.webgl_metadata != "real" {
        config["webGl:vendor"] = json!(fp.webgl_vendor);
        config["webGl:renderer"] = json!(fp.webgl_renderer);
    }
    if fp.webrtc == "replace" && !fp.webrtc_public_ip.is_empty() {
        let key = if fp.webrtc_public_ip.contains(':') {
            "webrtc:ipv6"
        } else {
            "webrtc:ipv4"
        };
        config[key] = json!(fp.webrtc_public_ip);
    }
    config
}

pub type LaunchOptions = (Vec<String>, Vec<(String, String)>);

pub fn prepare_camoucat_profile(profile: &Profile, spec: &LaunchSpec) -> Result<LaunchOptions> {
    let mut args = vec![
        "-no-remote".into(),
        "-profile".into(),
        spec.directory()?.into(),
    ];
    if spec.launch_mode == LaunchMode::Headless {
        args.push("-headless".into());
    }
    spec.append_urls(&mut args)?;
    let fp = &profile.config.fingerprint;
    let mut prefs = if let Some(port) = spec.bridge_port()? {
        format!(
            r#"user_pref("network.proxy.type", 1);
user_pref("network.proxy.http", "127.0.0.1");
user_pref("network.proxy.http_port", {port});
user_pref("network.proxy.ssl", "127.0.0.1");
user_pref("network.proxy.ssl_port", {port});
user_pref("network.proxy.no_proxies_on", "");
user_pref("network.proxy.allow_hijacking_localhost", true);
"#
        )
    } else {
        "user_pref(\"network.proxy.type\", 0);\n".into()
    };
    let rtc = !fp.enabled || !matches!(fp.webrtc.as_str(), "disable" | "disabled");
    let proxy_only = fp.enabled && fp.webrtc == "proxy_only";
    let dnt = fp.enabled && fp.do_not_track == "on";
    let theme = i32::from(!spec.dark);
    prefs.push_str(&format!(
        r#"user_pref("media.peerconnection.enabled", {rtc});
user_pref("media.peerconnection.ice.proxy_only", {proxy_only});
user_pref("privacy.donottrackheader.enabled", {dnt});
user_pref("layout.css.prefers-color-scheme.content-override", {theme});
"#
    ));
    fs::create_dir_all(&spec.profile_dir)?;
    let file = crate::core::paths::managed(&spec.profile_dir, std::path::Path::new("user.js"))?;
    fs::write(file, prefs)?;
    let config = camoucat_config(fp);
    let config_str = serde_json::to_string(&config)?;
    let mut env = vec![
        ("CAMOU_CONFIG".into(), config_str.clone()),
        ("CAMOUFOX_CONFIG".into(), config_str),
    ];
    if let Some(tz) = config["timezone"].as_str() {
        env.push(("TZ".into(), tz.into()));
    }
    Ok((args, env))
}
