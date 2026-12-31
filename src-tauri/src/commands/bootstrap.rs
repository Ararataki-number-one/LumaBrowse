//! Renderer-only encoding. The ordinary IPC response and sync wire format
//! remain full objects. Never serialize Profile itself: it includes mobile data.
use crate::browser::fingerprint::{FingerprintConfig, device_memory_json};
use crate::core::model::{KEEP_PROXY_SENTINEL, Profile, ProfileConfig};
use crate::network::address::proxy_has_auth;
use serde::{Serialize, Serializer, ser::SerializeMap};

pub(super) struct Rows<'a> {
    pub authenticated: std::cell::Cell<usize>,
    pub profiles: &'a [Profile],
    pub base: Option<&'a ProfileConfig>,
}
impl Serialize for Rows<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.authenticated.set(0);
        s.collect_seq(self.profiles.iter().map(|p| {
            let auth = proxy_has_auth(&p.config.proxy);
            if auth {
                self.authenticated.set(self.authenticated.get() + 1);
            }
            p.view_with(Config(&p.config, self.base, auth), auth)
        }))
    }
}
struct Config<'a>(&'a ProfileConfig, Option<&'a ProfileConfig>, bool);
struct Fingerprint<'a>(&'a FingerprintConfig, &'a FingerprintConfig);

// Exhaustive destructuring forces new fields to be considered on schema changes.
// Arrays are emitted whole. In particular proxy is never inherited unmasked.
macro_rules! differences {
    ($out:ident,$ty:ident,$row:expr,$base:expr,[$($special:ident),*];$($field:ident=>$name:literal),* $(,)?)=>{
        let $ty { $($special:_,)* $($field,)* }=$row;
        $(if *$field != $base.$field {$out.serialize_entry($name,$field)?;})*
    };
}
impl Serialize for Config<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Self(row, base, auth) = *self;
        let Some(base) = base else {
            return if auth {
                row.masked().serialize(s)
            } else {
                row.serialize(s)
            };
        };
        let mut out = s.serialize_map(None)?;
        out.serialize_entry(
            "proxy",
            if auth {
                KEEP_PROXY_SENTINEL
            } else {
                row.proxy.as_str()
            },
        )?;
        out.serialize_entry(
            "fingerprint",
            &Fingerprint(&row.fingerprint, &base.fingerprint),
        )?;
        differences!(out, ProfileConfig, row, base, [proxy,fingerprint];
            runtime => "runtime",
            runtime_version => "runtimeVersion",
            extension_ids => "extensionIds",
            extensions => "extensions",
            bridge_always => "bridgeAlways",
            name => "name",
            group => "group",
            note => "note",
            tags => "tags",
            home => "home",
            pages => "pages",
            engine => "engine",
            restore => "restore",
            mute => "mute",
            restricted => "restricted",
            block_images => "blockImages",
            block_media => "blockMedia",
            zoom => "zoom",
            width => "width",
            height => "height",
            theme => "theme",
            placement => "placement",
            network_rules => "networkRules",
        );
        out.end()
    }
}
impl Serialize for Fingerprint<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Self(row, base) = *self;
        let mut out = s.serialize_map(None)?;
        if row.device_memory != base.device_memory {
            out.serialize_entry("deviceMemory", &device_memory_json(row.device_memory))?;
        }
        differences!(out, FingerprintConfig, row, base, [device_memory];
            enabled => "enabled",
            seed => "seed",
            os => "os",
            os_version => "osVersion",
            browser_version => "browserVersion",
            user_agent_mode => "userAgentMode",
            user_agent => "userAgent",
            platform => "platform",
            language_mode => "languageMode",
            languages => "languages",
            timezone_mode => "timezoneMode",
            timezone => "timezone",
            geolocation_mode => "geolocationMode",
            geo_latitude => "geoLatitude",
            geo_longitude => "geoLongitude",
            geo_accuracy => "geoAccuracy",
            webrtc => "webrtc",
            webrtc_public_ip => "webrtcPublicIp",
            webrtc_local_ip => "webrtcLocalIp",
            screen_mode => "screenMode",
            screen_width => "screenWidth",
            screen_height => "screenHeight",
            color_depth => "colorDepth",
            device_pixel_ratio => "devicePixelRatio",
            cpu_cores => "cpuCores",
            canvas => "canvas",
            webgl_image => "webglImage",
            webgl_metadata => "webglMetadata",
            webgl_vendor => "webglVendor",
            webgl_renderer => "webglRenderer",
            audio => "audio",
            client_rects => "clientRects",
            fonts_mode => "fontsMode",
            fonts => "fonts",
            media_devices => "mediaDevices",
            media_microphones => "mediaMicrophones",
            media_cameras => "mediaCameras",
            media_speakers => "mediaSpeakers",
            speech_voices => "speechVoices",
            do_not_track => "doNotTrack",
            port_scan_protection => "portScanProtection",
            port_scan_allowlist => "portScanAllowlist",
            hardware_acceleration => "hardwareAcceleration",
            device_name => "deviceName",
            mac_address => "macAddress",
        );
        out.end()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_and_full_views_agree_after_merge() {
        let base = ProfileConfig::default();
        let mut profile = Profile::default();
        profile.config.name = "example".into();
        profile.config.proxy = "http://demo:private-fixture@localhost:8000".into();
        profile.config.fingerprint = FingerprintConfig::generate(Some("macos"), None, "all", None);
        profile.config.fingerprint.device_memory = 4.;
        profile.config.fingerprint.languages = vec!["zh-CN".into()];
        profile.mobile_fingerprint = Some(serde_json::json!({"other":"private-mobile"}));
        let expected = serde_json::json!([profile.view()]);
        let rows = [profile];
        let full = serde_json::to_value(Rows {
            authenticated: Default::default(),
            profiles: &rows,
            base: None,
        })
        .unwrap();
        assert_eq!(full, expected);
        let mut compact = serde_json::to_value(Rows {
            authenticated: Default::default(),
            profiles: &rows,
            base: Some(&base),
        })
        .unwrap();
        assert!(!compact.to_string().contains("private-"));
        let mut decoded = serde_json::to_value(base).unwrap();
        let mut diff = compact[0]["config"].take();
        let fp = diff.as_object_mut().unwrap().remove("fingerprint").unwrap();
        decoded["fingerprint"]
            .as_object_mut()
            .unwrap()
            .extend(fp.as_object().unwrap().clone());
        decoded
            .as_object_mut()
            .unwrap()
            .extend(diff.as_object().unwrap().clone());
        compact[0]["config"] = decoded;
        assert_eq!(compact, expected);
    }
}
