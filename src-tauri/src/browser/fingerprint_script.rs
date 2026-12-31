//! Render one policy for CDP emulation, document-start scripts and worker realms.
use crate::browser::fingerprint::FingerprintConfig;
use serde_json::{Value, json};

const GREASE_CHARS: [&str; 11] = [" ", "(", ":", "-", ".", "/", ")", ";", "=", "?", "_"];
const GREASE_VERSIONS: [&str; 3] = ["8", "99", "24"];
const PERMUTATIONS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

pub fn platform_version(os: &str, os_version: &str) -> String {
    let version = match (os, os_version.trim()) {
        ("windows", "11" | "11.0" | "11.0.0") => "15.0.0",
        ("windows", "" | "10" | "10.0" | "10.0.0") => "10.0.19045",
        ("linux", _) => "6.8.0",
        ("macos", "") => "15.2.0",
        (_, "") => "15.0.0",
        (_, value) => value,
    };
    let mut parts = version.split('.');
    let mut next = || parts.next().filter(|s| !s.is_empty()).unwrap_or("0");
    format!("{}.{}.{}", next(), next(), next())
}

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
    let major = fp.browser_version.trim().parse::<usize>().unwrap_or(150);
    let version = major.to_string();
    let index = major % GREASE_CHARS.len();
    let grease = format!(
        "Not{}A{}Brand",
        GREASE_CHARS[index],
        GREASE_CHARS[(index + 1) % GREASE_CHARS.len()]
    );
    // Chromium assigns a destination slot to each brand, shared by both lists.
    let [g, chromium, chrome] = PERMUTATIONS[major % PERMUTATIONS.len()];
    let mut rows = [("", ""); 3];
    rows[g] = (
        grease.as_str(),
        GREASE_VERSIONS[major % GREASE_VERSIONS.len()],
    );
    rows[chromium] = ("Chromium", version.as_str());
    rows[chrome] = ("Google Chrome", version.as_str());
    let brands = |suffix: &str| {
        rows.map(
            |(brand, version)| json!({"brand": brand, "version": format!("{version}{suffix}")}),
        )
    };
    json!({
        "brands": brands(""),
        "fullVersionList": brands(".0.0.0"),
        "fullVersion": format!("{major}.0.0.0"),
        "platform": platform,
        "platformVersion": platform_version(&fp.os, &fp.os_version),
        "formFactors": [if mobile { "Mobile" } else { "Desktop" }],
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
    fn client_hint_lists_use_the_same_version_specific_brand_order() {
        for (major, grease, grease_version, names) in [
            (
                "134",
                "Not:A-Brand",
                "24",
                ["Chromium", "Not:A-Brand", "Google Chrome"],
            ),
            (
                "148",
                "Not/A)Brand",
                "99",
                ["Chromium", "Google Chrome", "Not/A)Brand"],
            ),
            (
                "150",
                "Not;A=Brand",
                "8",
                ["Not;A=Brand", "Chromium", "Google Chrome"],
            ),
            (
                "158",
                "Not.A/Brand",
                "24",
                ["Chromium", "Not.A/Brand", "Google Chrome"],
            ),
            (
                "159",
                "Not/A)Brand",
                "8",
                ["Google Chrome", "Not/A)Brand", "Chromium"],
            ),
        ] {
            let fp = FingerprintConfig {
                browser_version: major.into(),
                ..Default::default()
            };
            let hints = metadata(&fp);
            assert_eq!(hints, metadata(&fp));
            assert_eq!(hints["fullVersion"], format!("{major}.0.0.0"));
            for (list, suffix) in [("brands", ""), ("fullVersionList", ".0.0.0")] {
                let expected = names.map(|brand| {
                    let version = if brand == grease {
                        grease_version
                    } else {
                        major
                    };
                    json!({"brand": brand, "version": format!("{version}{suffix}")})
                });
                assert_eq!(hints[list], json!(expected), "Chrome {major} {list}");
            }
        }
    }

    #[test]
    fn invalid_browser_major_defaults_to_150_for_both_lists() {
        let mut fp = FingerprintConfig {
            browser_version: "150".into(),
            ..Default::default()
        };
        let expected = metadata(&fp);
        for invalid in ["", "invalid", "99999999999999999999999999999"] {
            fp.browser_version = invalid.into();
            assert_eq!(metadata(&fp), expected);
        }
    }

    #[test]
    fn platform_versions_and_form_factors_are_shared_by_all_script_entries() {
        for (os, version, expected, form) in [
            ("windows", "11", "15.0.0", "Desktop"),
            ("windows", "10", "10.0.19045", "Desktop"),
            ("windows", "10.0.19044", "10.0.19044", "Desktop"),
            ("macos", "15.2", "15.2.0", "Desktop"),
            ("macos", " 14 ", "14.0.0", "Desktop"),
            ("macos", "14.2.1", "14.2.1", "Desktop"),
            ("linux", "Ubuntu", "6.8.0", "Desktop"),
            ("android", "15", "15.0.0", "Mobile"),
            ("ios", "18.2", "18.2.0", "Mobile"),
            ("ios", "18.2.3.4", "18.2.3", "Mobile"),
        ] {
            let mut fp = FingerprintConfig {
                os: os.into(),
                os_version: version.into(),
                ..Default::default()
            };
            fp.update_ua();
            assert_eq!(platform_version(os, version), expected);
            let hints = &user_agent_override(&fp)["userAgentMetadata"];
            assert_eq!(hints["platformVersion"], expected);
            assert_eq!(hints["formFactors"], json!([form]));
            assert_eq!(hints["mobile"], form == "Mobile");
            for script in [
                privacy_script(&fp, false).unwrap(),
                servo_script(&fp, false).unwrap(),
                worker_script(&fp),
            ] {
                let policy = script
                    .rsplit_once("})(")
                    .unwrap()
                    .1
                    .strip_suffix(");")
                    .unwrap();
                let policy: Value = serde_json::from_str(policy).unwrap();
                assert_eq!(&policy["hints"], hints);
            }
        }
    }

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
