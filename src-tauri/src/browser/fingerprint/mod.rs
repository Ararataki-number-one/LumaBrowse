//! 46-parameter anti-detect fingerprint configuration, OS-coherent randomizer, and kernel major-version alignment.
use serde_json::Value;
use std::sync::LazyLock;

mod coherence;
mod config;
mod generate;
mod normalize;
pub(crate) mod preset;
#[cfg(test)]
mod tests;

pub use coherence::{CoherenceIssue, validate_fingerprint_coherence};
pub use config::FingerprintConfig;
use config::MAX_SAFE_INTEGER;
pub(crate) use config::device_memory_json;
use generate::{PRESETS, SOURCE};
pub use normalize::{extract_major_version, valid_language, valid_timezone};

pub(crate) fn valid_presets() -> bool {
    PRESETS.is_some()
}
pub fn ui_presets() -> &'static Value {
    static UI: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(SOURCE).unwrap_or_default());
    &UI
}

impl Default for FingerprintConfig {
    fn default() -> Self {
        let default_ua = concat!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 ",
            "(KHTML, like Gecko) Chrome/150.0.0.0 Safari/537.36"
        );
        Self {
            enabled: true,
            seed: 0,
            os: "windows".into(),
            os_version: "11".into(),
            browser_version: "150".into(),
            user_agent_mode: "auto".into(),
            user_agent: default_ua.into(),
            platform: "Win32".into(),
            language_mode: "custom".into(),
            languages: vec!["en-US".into(), "en".into()],
            timezone_mode: "custom".into(),
            timezone: "America/New_York".into(),
            geolocation_mode: "prompt".into(),
            geo_latitude: 40.7128,
            geo_longitude: -74.0060,
            geo_accuracy: 35,
            webrtc: "disabled".into(),
            webrtc_public_ip: String::new(),
            webrtc_local_ip: String::new(),
            screen_mode: "custom".into(),
            screen_width: 1920,
            screen_height: 1080,
            color_depth: 24,
            device_pixel_ratio: 1.0,
            cpu_cores: 8,
            device_memory: 8.0,
            canvas: "noise".into(),
            webgl_image: "noise".into(),
            webgl_metadata: "custom".into(),
            webgl_vendor: "Google Inc. (NVIDIA)".into(),
            webgl_renderer:
                "ANGLE (NVIDIA, NVIDIA GeForce RTX 4070 Direct3D11 vs_5_0 ps_5_0, D3D11)".into(),
            audio: "noise".into(),
            client_rects: "noise".into(),
            fonts_mode: "custom".into(),
            fonts: PRESETS
                .as_ref()
                .and_then(|p| p.font_sets.get("windows"))
                .cloned()
                .unwrap_or_default(),
            media_devices: "noise".into(),
            media_microphones: 1,
            media_cameras: 1,
            media_speakers: 1,
            speech_voices: "noise".into(),
            do_not_track: "default".into(),
            port_scan_protection: true,
            port_scan_allowlist: vec![],
            hardware_acceleration: true,
            device_name: String::new(),
            mac_address: String::new(),
        }
    }
}

impl FingerprintConfig {
    pub fn mobile(&self) -> bool {
        matches!(self.os.as_str(), "android" | "ios")
    }

    pub fn avail_height(&self) -> u32 {
        let reserved = match self.os.as_str() {
            "windows" => 40,
            "macos" => 25,
            "linux" => 28,
            _ => 0,
        };
        self.screen_height
            .saturating_sub(reserved.min(self.screen_height / 10))
    }

    pub fn denies_location(&self) -> bool {
        self.enabled && self.geolocation_mode == "block"
    }

    pub fn emulates_location(&self) -> bool {
        self.enabled && matches!(self.geolocation_mode.as_str(), "ip" | "custom")
    }

    pub fn clear_ips(&mut self) {
        self.webrtc_public_ip.clear();
        self.webrtc_local_ip.clear();
    }

    pub fn clear_identifiers(&mut self) {
        self.clear_ips();
        self.seed = 0;
        self.device_name.clear();
        self.mac_address.clear();
    }
}
