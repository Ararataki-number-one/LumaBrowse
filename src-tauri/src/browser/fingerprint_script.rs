//! Shared readback and transport privacy controls, plus Servo's userscript.
use crate::browser::fingerprint::FingerprintConfig;
use serde_json::{Value, json};

fn metadata(fp: &FingerprintConfig) -> Value {
    let mobile = matches!(fp.os.as_str(), "android" | "ios");
    let platform = match fp.os.as_str() {
        "android" => "Android",
        "ios" => "iOS",
        "macos" => "macOS",
        "linux" => "Linux",
        _ => "Windows",
    };
    let arm = mobile || (fp.os == "macos" && fp.webgl_renderer.contains("Apple"));
    let version = match (fp.os.as_str(), fp.os_version.as_str()) {
        ("windows", "11") => "15.0.0".into(),
        ("windows", _) => "10.0.0".into(),
        ("linux", _) => "6.8.0".into(),
        (_, v) => format!("{v}.0.0")
            .split('.')
            .take(3)
            .collect::<Vec<_>>()
            .join("."),
    };
    let brands = |suffix: &str| {
        vec![
            json!({"brand": "Not(A:Brand", "version": if suffix.is_empty() { "99".to_owned() } else { format!("99{suffix}") }}),
            json!({"brand": "Chromium", "version": format!("{}{suffix}", fp.browser_version)}),
            json!({"brand": "Google Chrome", "version": format!("{}{suffix}", fp.browser_version)}),
        ]
    };
    json!({
        "brands": brands(""),
        "fullVersionList": brands(".0.0.0"),
        "fullVersion": format!("{}.0.0.0", fp.browser_version),
        "platform": platform,
        "platformVersion": version,
        "mobile": mobile,
        "architecture": if arm { "arm" } else { "x86" },
        "bitness": "64",
        "wow64": false,
        "model": match fp.os.as_str() { "ios" => "iPhone", "android" => "K", _ => "" }
    })
}

pub fn user_agent_override(fp: &FingerprintConfig) -> Value {
    let mut params = json!({
        "userAgent": fp.effective_user_agent(),
        "platform": fp.platform,
        "userAgentMetadata": metadata(fp),
    });
    if fp.language_mode != "system" {
        params["acceptLanguage"] = fp.languages.join(",").into();
    }
    params
}

pub fn coordinates(fp: &FingerprintConfig) -> Value {
    json!({
        "latitude": fp.geo_latitude,
        "longitude": fp.geo_longitude,
        "accuracy": fp.geo_accuracy
    })
}

fn render_script(fp: &FingerprintConfig, mut policy: Value, entry: &str) -> String {
    policy["seed"] = fp.seed.to_string().into();
    policy["canvas"] = fp.canvas.clone().into();
    policy["glNoise"] = (fp.webgl_image == "noise").into();
    policy["denyRtc"] = (fp.webrtc == "disabled"
        || (fp.webrtc == "replace"
            && fp.webrtc_public_ip.is_empty()
            && fp.webrtc_local_ip.is_empty()))
    .into();
    policy["relayOnly"] = (fp.webrtc == "proxy_only").into();
    let escaped = policy
        .to_string()
        .replace('<', r"\u003c")
        .replace('>', r"\u003e")
        .replace('&', r"\u0026")
        .replace('\u{2028}', r"\u2028")
        .replace('\u{2029}', r"\u2029");
    let controls = include_str!("content_privacy.js");
    format!("((policy) => {{\n    'use strict';\n{controls}\n{entry}\n}})({escaped});")
}

pub fn content_privacy_script(fp: &FingerprintConfig) -> Option<String> {
    fp.enabled.then(|| {
        render_script(
            fp,
            json!({}),
            "    protectConnections(window);\n    protectCanvas(window);",
        )
    })
}

pub fn privacy_script(fp: &FingerprintConfig, restricted: bool) -> Option<String> {
    if !fp.enabled {
        return None;
    }
    let replace = fp.webrtc == "replace";
    let policy = json!({
        "hints": metadata(fp),
        "platform": fp.platform,
        "languages": (fp.language_mode != "system").then_some(&fp.languages),
        "timezone": (fp.timezone_mode != "system" && !fp.timezone.is_empty()).then_some(&fp.timezone),
        "cores": fp.cpu_cores,
        "memory": fp.device_memory,
        "screen": (fp.screen_mode == "custom").then(|| json!({
            "width": fp.screen_width,
            "height": fp.screen_height,
            "depth": fp.color_depth,
            "dpr": fp.device_pixel_ratio
        })),
        "denyLocation": restricted || fp.denies_location(),
        "location": (!restricted && fp.emulates_location()).then(|| coordinates(fp)),
        "dnt": match fp.do_not_track.as_str() { "on" => Some("1"), "off" => Some("0"), _ => None },
        "media": fp.media_devices,
        "devices": {
            "audioinput": fp.media_microphones,
            "videoinput": fp.media_cameras,
            "audiooutput": fp.media_speakers
        },
        "voices": fp.speech_voices == "noise",
        "gpu": (fp.webgl_metadata == "custom").then_some([&fp.webgl_vendor, &fp.webgl_renderer]),
        "audio": fp.audio == "noise",
        "rects": fp.client_rects == "noise",
        "fonts": (fp.fonts_mode == "custom").then_some(&fp.fonts),
        "rtc": replace.then(|| json!({"public": fp.webrtc_public_ip, "local": fp.webrtc_local_ip})),
        "protectLocal": fp.port_scan_protection,
        "ports": fp.port_scan_allowlist
    });
    Some(render_script(fp, policy, include_str!("privacy.js")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_privacy_controls_are_shared_and_minimize_profile_data() {
        let mut fp = FingerprintConfig {
            webrtc: "proxy_only".into(),
            seed: u64::MAX,
            ..Default::default()
        };
        let content = content_privacy_script(&fp).unwrap();
        let servo = privacy_script(&fp, false).unwrap();
        for script in [&content, &servo] {
            assert!(script.contains(include_str!("content_privacy.js")));
            assert!(script.contains(r#""relayOnly":true"#));
            assert!(script.contains(&u64::MAX.to_string()));
            assert!(!script.contains("__POLICY__"));
        }
        assert!(!content.contains("navigator"));
        assert!(!content.contains("Function.prototype"));
        assert!(!content.contains(&fp.timezone));
        assert!(!content.contains(&fp.webgl_renderer));
        fp.enabled = false;
        assert!(content_privacy_script(&fp).is_none());
        assert!(privacy_script(&fp, false).is_none());
    }
}
