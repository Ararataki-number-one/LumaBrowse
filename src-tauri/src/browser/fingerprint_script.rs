//! Render one policy for CDP emulation, document-start scripts and worker realms.
use crate::browser::fingerprint::FingerprintConfig;
use serde_json::{Value, json};

fn metadata(fp: &FingerprintConfig) -> Value {
    let mobile = fp.mobile();
    let platform = match fp.os.as_str() {
        "android" => "Android",
        "ios" => "iOS",
        "macos" => "macOS",
        "linux" => "Linux",
        _ => "Windows",
    };
    let arm = mobile
        || (fp.os == "macos"
            && [&fp.webgl_vendor, &fp.webgl_renderer]
                .iter()
                .any(|field| field.to_ascii_lowercase().contains("apple")));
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

fn shared_policy(fp: &FingerprintConfig) -> Value {
    json!({
        "seed": fp.seed.to_string(),
        "hints": metadata(fp),
        "ua": fp.effective_user_agent(),
        "platform": fp.platform,
        "languages": (fp.language_mode != "system").then_some(&fp.languages),
        "timezone": (fp.timezone_mode != "system" && !fp.timezone.is_empty()).then_some(&fp.timezone),
        "cores": fp.cpu_cores,
        "memory": fp.device_memory,
        "canvas": fp.canvas,
        "glNoise": fp.webgl_image == "noise",
        "gpu": (fp.webgl_metadata == "custom").then_some([&fp.webgl_vendor, &fp.webgl_renderer]),
    })
}

fn render_script(policy: Value, entry: &str) -> String {
    let escaped = policy
        .to_string()
        .replace('<', r"\u003c")
        .replace('>', r"\u003e")
        .replace('&', r"\u0026")
        .replace('\u{2028}', r"\u2028")
        .replace('\u{2029}', r"\u2029");
    let controls = include_str!("content_privacy.js");
    let shared = include_str!("privacy_shared.js");
    format!("((policy) => {{\n    'use strict';\n{controls}\n{shared}\n{entry}\n}})({escaped});")
}

// Workers do not need location, device lists, ICE addresses or local port exceptions.
pub fn worker_script(fp: &FingerprintConfig) -> String {
    render_script(shared_policy(fp), "    installShared(self);")
}

pub fn privacy_script(fp: &FingerprintConfig, restricted: bool) -> Option<String> {
    document_script(fp, restricted, false)
}

pub fn servo_script(fp: &FingerprintConfig, restricted: bool) -> Option<String> {
    document_script(fp, restricted, true)
}

fn document_script(fp: &FingerprintConfig, restricted: bool, userscript: bool) -> Option<String> {
    if !fp.enabled {
        return None;
    }
    let replace = fp.webrtc == "replace";
    let mut policy = shared_policy(fp);
    let mut document = json!({
        "workerFallback": userscript,
        "touchPoints": if fp.mobile() { 5 } else { 0 },
        "denyRtc": fp.webrtc == "disabled" || (replace && fp.webrtc_public_ip.is_empty() && fp.webrtc_local_ip.is_empty()),
        "relayOnly": fp.webrtc == "proxy_only",
        "screen": (fp.screen_mode == "custom").then(|| json!({
            "width": fp.screen_width,
            "height": fp.screen_height,
            "availHeight": fp.avail_height(),
            "depth": fp.color_depth,
            "dpr": fp.device_pixel_ratio
        })),
        "denyLocation": restricted || fp.denies_location(),
        "dnt": match fp.do_not_track.as_str() { "on" => Some("1"), "off" => Some("0"), _ => None },
        "media": fp.media_devices,
        "devices": {
            "audioinput": fp.media_microphones,
            "videoinput": fp.media_cameras,
            "audiooutput": fp.media_speakers
        },
        "voices": fp.speech_voices == "noise",
        "audio": fp.audio == "noise",
        "rects": fp.client_rects == "noise",
        "fonts": (fp.fonts_mode == "custom").then_some(&fp.fonts),
        "rtc": replace.then(|| json!({"public": fp.webrtc_public_ip, "local": fp.webrtc_local_ip})),
        "protectLocal": fp.port_scan_protection,
        "ports": fp.port_scan_allowlist
    });
    policy.as_object_mut()?.append(document.as_object_mut()?);
    Some(render_script(policy, include_str!("privacy.js")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_and_worker_share_identity_without_exposing_coordinates() {
        let mut fp = FingerprintConfig {
            webrtc: "proxy_only".into(),
            geolocation_mode: "custom".into(),
            seed: u64::MAX,
            ..Default::default()
        };
        let window = privacy_script(&fp, false).unwrap();
        let worker = worker_script(&fp);
        for script in [&window, &worker] {
            assert!(script.contains(include_str!("privacy_shared.js")));
            assert!(script.contains(&u64::MAX.to_string()));
            assert!(script.contains(&fp.webgl_renderer));
            assert!(script.contains(&user_agent_override(&fp)["userAgentMetadata"].to_string()));
        }
        assert!(window.contains(r#""relayOnly":true"#));
        assert!(window.contains(r#""availHeight":1040"#));
        assert_eq!(coordinates(&fp)["latitude"], 40.7128);
        let servo = servo_script(&fp, false).unwrap();
        for script in [&window, &worker, &servo] {
            assert!(!script.contains("40.7128"));
            assert!(!script.contains("-74.006"));
            assert!(!script.contains("policy.location"));
        }
        assert!(window.contains(r#""denyLocation":false"#));
        let restricted = privacy_script(&fp, true).unwrap();
        assert!(!restricted.contains("40.7128"));
        assert!(restricted.contains(r#""denyLocation":true"#));
        fp.enabled = false;
        assert!(privacy_script(&fp, false).is_none());
        assert!(servo_script(&fp, false).is_none());
    }
}
