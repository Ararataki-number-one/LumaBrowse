//! Validate geolocation input before applying it to a private configuration.
use super::types::GeoAlignReport;
use crate::browser::fingerprint::{valid_language, valid_timezone};
use crate::core::{model::ProfileConfig, vault::Result};
use crate::network::geo_policy::{ProbeResult, languages_for_country};

/// Plan changes on a private copy. Untrusted probe data must never partially
/// change a profile, nor enable location access after the user blocked it.
pub(crate) fn plan_geo_alignment(
    profile_id: u32,
    cfg: &mut ProfileConfig,
    probe: &ProbeResult,
    source: &str,
) -> Result<GeoAlignReport> {
    if !probe.ok || probe.ip.parse::<std::net::IpAddr>().is_err() {
        return Err("代理出口探测失败，请检查代理连接".into());
    }
    if !valid_timezone(&probe.timezone) {
        return Err("代理出口未返回有效时区，未修改窗口".into());
    }
    let languages = if probe.languages.is_empty() {
        languages_for_country(&probe.country_code)
    } else {
        probe.languages.clone()
    };
    if !(1..=6).contains(&languages.len()) || !languages.iter().all(|v| valid_language(v)) {
        return Err("代理出口语言信息无效，未修改窗口".into());
    }
    let fp = &mut cfg.fingerprint;
    let coords = probe.latitude.zip(probe.longitude).filter(|(lat, lon)| {
        !cfg.restricted
            && fp.geolocation_mode != "block"
            && (-90.0..=90.0).contains(lat)
            && (-180.0..=180.0).contains(lon)
    });
    let mut changed_fields = Vec::new();
    macro_rules! update {
        ($field:ident, $key:literal, $value:expr) => {{
            let next = $value;
            if fp.$field != next {
                fp.$field = next;
                changed_fields.push($key.to_owned());
            }
        }};
    }
    update!(timezone_mode, "timezoneMode", String::from("custom"));
    update!(timezone, "timezone", probe.timezone.clone());
    update!(language_mode, "languageMode", String::from("custom"));
    update!(languages, "languages", languages);
    if let Some((lat, lon)) = coords {
        update!(geolocation_mode, "geolocationMode", String::from("custom"));
        update!(geo_latitude, "geoLatitude", lat);
        update!(geo_longitude, "geoLongitude", lon);
    }
    if matches!(fp.webrtc.as_str(), "real" | "") {
        update!(webrtc, "webrtc", String::from("proxy_only"));
    }
    Ok(GeoAlignReport {
        profile_id,
        source: source.into(),
        exit_ip: probe.ip.clone(),
        country_code: probe.country_code.clone(),
        timezone: fp.timezone.clone(),
        languages: fp.languages.clone(),
        latitude: coords.map(|c| c.0),
        longitude: coords.map(|c| c.1),
        webrtc_mode: fp.webrtc.clone(),
        snapshot_id: None,
        changed_fields,
    })
}

pub(super) fn default_geo_for_country(cc: &str) -> Option<(&'static str, &'static [&'static str])> {
    match cc {
        "JP" => Some(("Asia/Tokyo", &["ja-JP", "ja", "en-US"])),
        "US" => Some(("America/New_York", &["en-US", "en"])),
        "GB" => Some(("Europe/London", &["en-GB", "en"])),
        "DE" => Some(("Europe/Berlin", &["de-DE", "de", "en-US"])),
        "FR" => Some(("Europe/Paris", &["fr-FR", "fr", "en-US"])),
        "NL" => Some(("Europe/Amsterdam", &["nl-NL", "nl", "en-US"])),
        "SG" => Some(("Asia/Singapore", &["en-SG", "en", "zh-SG"])),
        "HK" => Some(("Asia/Hong_Kong", &["zh-HK", "zh", "en-US"])),
        "CN" => Some(("Asia/Shanghai", &["zh-CN", "zh"])),
        "KR" => Some(("Asia/Seoul", &["ko-KR", "ko", "en-US"])),
        "CA" => Some(("America/Toronto", &["en-CA", "en"])),
        "AU" => Some(("Australia/Sydney", &["en-AU", "en"])),
        _ => None,
    }
}
