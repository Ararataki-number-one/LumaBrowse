//! Deterministic repairs applied to the editable profile copy.
use super::geo::default_geo_for_country;
use crate::browser::{engines::DetectedEngine, fingerprint::validate_fingerprint_coherence};
use crate::core::model::{ProfileConfig, Route, now};

/// Applies safe deterministic fixes to all auto-fixable audit items on a `ProfileConfig`.
pub fn auto_fix_profile_config(
    config: &mut ProfileConfig,
    linked_route: Option<&Route>,
    detected: &[DetectedEngine],
) -> usize {
    let mut fixed = 0usize;
    let fp = &mut config.fingerprint;
    let has_proxy = !config.proxy.trim().is_empty() || linked_route.is_some();

    if !fp.enabled {
        fp.enabled = true;
        fixed += 1;
    }
    if fp.seed == 0 {
        fp.seed = now().max(100_000_007);
        fixed += 1;
    }
    if has_proxy && !config.bridge_always {
        config.bridge_always = true;
        fixed += 1;
    }
    if fp.webrtc == "real" {
        fp.webrtc = "disabled".into();
        fixed += 1;
    }
    if config.runtime == "chromium"
        && let Some(maj) = detected
            .iter()
            .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
            .and_then(|e| e.version.split('.').next())
        && fp.browser_version != maj
    {
        fp.browser_version = maj.to_owned();
        fixed += 1;
    }
    for issue in validate_fingerprint_coherence(fp) {
        fp.repair(issue);
        fixed += 1;
    }
    if let Some(route) = linked_route {
        let cc = route.country_code.to_ascii_uppercase();
        let geo = default_geo_for_country(&cc);
        let want_tz = if !route.timezone.is_empty() {
            Some(route.timezone.as_str())
        } else {
            geo.map(|(tz, _)| tz)
        };
        if let Some(tz) = want_tz
            && fp.timezone != tz
        {
            fp.timezone_mode = "custom".into();
            fp.timezone = tz.into();
            fixed += 1;
        }
        if let Some((_, langs)) = geo
            && fp.languages.first().map(String::as_str) != Some(langs[0])
        {
            fp.language_mode = "custom".into();
            fp.languages = langs.iter().map(|s| (*s).to_owned()).collect();
            fixed += 1;
        }
    }
    if fp.canvas == "real" && fp.webgl_image == "real" && fp.audio == "real" {
        fp.canvas = "noise".into();
        fp.webgl_image = "noise".into();
        fp.audio = "noise".into();
        fixed += 1;
    }
    if !fp.port_scan_protection {
        fp.port_scan_protection = true;
        fixed += 1;
    }
    fixed
}
