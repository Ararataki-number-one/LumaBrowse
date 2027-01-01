//! SYNC_PROTOCOL_V2 wire schema and shared validation bounds.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::hash::{BuildHasher, RandomState};

// Snapshot verification reserializes the typed payload before hashing it.
// Keep the v5.0 integer spelling for whole GiB in both full and compact JSON.
pub(crate) fn device_memory_json(memory: f64) -> Value {
    let whole = memory as u16;
    if f64::from(whole) == memory {
        whole.into()
    } else {
        memory.into()
    }
}

fn serialize_device_memory<S: serde::Serializer>(
    memory: &f64,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    device_memory_json(*memory).serialize(serializer)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FingerprintConfig {
    pub enabled: bool,
    pub seed: u64,
    pub os: String,
    pub os_version: String,
    pub browser_version: String,
    pub user_agent_mode: String,
    pub user_agent: String,
    pub platform: String,
    pub language_mode: String,
    pub languages: Vec<String>,
    pub timezone_mode: String,
    pub timezone: String,
    pub geolocation_mode: String,
    pub geo_latitude: f64,
    pub geo_longitude: f64,
    pub geo_accuracy: u32,
    pub webrtc: String,
    pub webrtc_public_ip: String,
    pub webrtc_local_ip: String,
    pub screen_mode: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub color_depth: u8,
    pub device_pixel_ratio: f64,
    pub cpu_cores: u16,
    #[serde(serialize_with = "serialize_device_memory")]
    pub device_memory: f64,
    pub canvas: String,
    pub webgl_image: String,
    pub webgl_metadata: String,
    pub webgl_vendor: String,
    pub webgl_renderer: String,
    pub audio: String,
    pub client_rects: String,
    pub fonts_mode: String,
    pub fonts: Vec<String>,
    pub media_devices: String,
    pub media_microphones: u8,
    pub media_cameras: u8,
    pub media_speakers: u8,
    pub speech_voices: String,
    pub do_not_track: String,
    pub port_scan_protection: bool,
    pub port_scan_allowlist: Vec<u16>,
    pub hardware_acceleration: bool,
    pub device_name: String,
    pub mac_address: String,
}

pub(super) const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
pub(super) fn new_seed() -> u64 {
    (RandomState::new().hash_one(()) & MAX_SAFE_INTEGER).max(1)
}

pub(super) const MEMORY: [f64; 6] = [0.25, 0.5, 1., 2., 4., 8.];
pub(super) const CPU_CORES: [u16; 10] = [2, 4, 6, 8, 10, 12, 16, 20, 24, 32];

pub(super) fn platform_for(os: &str) -> &'static str {
    match os {
        "macos" => "MacIntel",
        "android" => "Linux armv8l",
        "ios" => "iPhone",
        "linux" => "Linux x86_64",
        _ => "Win32",
    }
}
