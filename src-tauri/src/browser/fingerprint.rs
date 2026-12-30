//! 46-parameter anti-detect fingerprint configuration, OS-coherent randomizer, and kernel major-version alignment.
use crate::core::validation::label;
use crate::core::vault::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::LazyLock;

pub(crate) mod preset;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Presets {
    os_list: Vec<System>,
    browser_versions: Vec<String>,
    languages: Vec<Language>,
    gpus: std::collections::HashMap<String, Vec<Gpu>>,
    font_sets: std::collections::HashMap<String, Vec<String>>,
}
#[derive(Deserialize)]
struct System {
    id: String,
    versions: Vec<String>,
}
#[derive(Deserialize)]
struct Language {
    code: String,
    chain: Vec<String>,
}
#[derive(Deserialize)]
struct Gpu {
    vendor: String,
    renderer: String,
}
const SOURCE: &str = include_str!("fingerprint_presets.json");
fn decode_presets(raw: &str) -> Option<Presets> {
    let p: Presets = serde_json::from_str(raw).ok()?;
    let valid = p.os_list.iter().any(|s| s.id == "windows")
        && !p.browser_versions.is_empty()
        && p.os_list.iter().all(|s| {
            !s.versions.is_empty()
                && p.gpus.get(&s.id).is_some_and(|g| !g.is_empty())
                && p.font_sets.get(&s.id).is_some_and(|f| !f.is_empty())
        })
        && [
            "en-US", "en-GB", "de-DE", "fr-FR", "zh-CN", "ja-JP", "ko-KR",
        ]
        .iter()
        .all(|lang| {
            p.languages
                .iter()
                .any(|l| l.code == *lang && !l.chain.is_empty())
        });
    valid.then_some(p)
}
static PRESETS: LazyLock<Option<Presets>> = LazyLock::new(|| decode_presets(SOURCE));
pub(crate) fn valid_presets() -> bool {
    PRESETS.is_some()
}
pub fn ui_presets() -> &'static Value {
    static UI: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(SOURCE).unwrap_or_default());
    &UI
}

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

// SAFETY: ICU uses UTF-16 for time zones and NUL-terminated bytes for language
// tags. The calls supply i32 capacities and status, and an i8 UBool for zones.
#[link(name = "icu", kind = "raw-dylib")]
unsafe extern "C" {
    fn ucal_getCanonicalTimeZoneID(
        id: *const u16,
        len: i32,
        out: *mut u16,
        cap: i32,
        system: *mut i8,
        status: *mut i32,
    ) -> i32;
    fn uloc_forLanguageTag(
        tag: *const u8,
        out: *mut u8,
        cap: i32,
        parsed: *mut i32,
        status: *mut i32,
    ) -> i32;
}

pub fn valid_timezone(zone: &str) -> bool {
    if zone.is_empty() || zone.len() > 64 || !zone.is_ascii() || zone.contains('\0') {
        return false;
    }
    let id: Vec<u16> = zone.encode_utf16().collect();
    let mut out = [0; 128];
    let (mut system, mut status) = (0, 0);
    // SAFETY: ICU reads explicit UTF-16 length and writes to bounded stack buffer.
    unsafe {
        ucal_getCanonicalTimeZoneID(
            id.as_ptr(),
            id.len() as i32,
            out.as_mut_ptr(),
            out.len() as i32,
            &mut system,
            &mut status,
        );
    }
    status <= 0 && system != 0
}

pub fn valid_language(tag: &str) -> bool {
    if tag.is_empty()
        || tag.len() > 255
        || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return false;
    }
    let input = format!("{tag}\0");
    let mut out = [0; 512];
    let (mut parsed, mut status) = (0, 0);
    // SAFETY: input is NUL-terminated and output capacity is bounded.
    unsafe {
        uloc_forLanguageTag(
            input.as_ptr(),
            out.as_mut_ptr(),
            out.len() as i32,
            &mut parsed,
            &mut status,
        );
    }
    status <= 0 && parsed as usize == tag.len()
}

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
fn new_seed() -> u64 {
    (RandomState::new().hash_one(()) & MAX_SAFE_INTEGER).max(1)
}

struct SplitMix64(u64);
impl SplitMix64 {
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.next() as usize % items.len()]
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}

pub fn extract_major_version(raw: &str) -> Option<String> {
    let major = raw.trim().split('.').next()?;
    if major.len() == 3 && matches!(major.parse::<u16>(), Ok(130..=180)) {
        Some(major.to_owned())
    } else {
        None
    }
}

const MEMORY: [f64; 6] = [0.25, 0.5, 1., 2., 4., 8.];
const CPU_CORES: [u16; 10] = [2, 4, 6, 8, 10, 12, 16, 20, 24, 32];

fn platform_for(os: &str) -> &'static str {
    match os {
        "macos" => "MacIntel",
        "android" => "Linux armv8l",
        "ios" => "iPhone",
        "linux" => "Linux x86_64",
        _ => "Win32",
    }
}

fn screens_for(os: &str) -> &'static [(u32, u32, f64)] {
    match os {
        "ios" => &[
            (390, 844, 3.),
            (393, 852, 3.),
            (430, 932, 3.),
            (375, 667, 2.),
        ],
        "android" => &[(412, 915, 3.), (360, 800, 3.), (384, 854, 2.)],
        "macos" => &[
            (1440, 900, 2.),
            (1680, 1050, 2.),
            (1512, 982, 2.),
            (1728, 1117, 2.),
        ],
        _ => &[
            (1920, 1080, 1.),
            (2560, 1440, 1.),
            (1536, 864, 1.25),
            (1440, 900, 1.),
            (2560, 1440, 1.5),
            (1920, 1080, 2.),
        ],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoherenceIssue {
    Platform,
    UserAgent,
    Gpu,
    Fonts,
    Cores,
    Memory,
    Screen,
}

fn gpu_conflict(fp: &FingerprintConfig) -> bool {
    let vendor = fp.webgl_vendor.trim().to_ascii_lowercase();
    let renderer = fp.webgl_renderer.trim().to_ascii_lowercase();
    if vendor.is_empty() || renderer.is_empty() {
        return true;
    }
    let brand = |s: &str| {
        [
            &["nvidia", "geforce"][..],
            &["amd", "radeon"],
            &["intel"],
            &["apple"],
            &["qualcomm", "adreno"],
            &["arm", "mali"],
        ]
        .iter()
        .position(|keys| keys.iter().any(|k| s.contains(k)))
    };
    if let (Some(a), Some(b)) = (brand(&vendor), brand(&renderer))
        && a != b
    {
        return true;
    }
    let has = |s: &str| vendor.contains(s) || renderer.contains(s);
    let d3d = has("direct3d") || has("d3d");
    let apple = has("apple") || has("metal");
    let android = has("adreno") || has("qualcomm") || has("mali") || vendor == "arm";
    match fp.os.as_str() {
        "windows" => apple || android || has("mesa") || has("radeonsi"),
        "macos" => d3d || android || has("mesa"),
        "linux" => d3d || apple || android,
        "android" => d3d || apple || !android,
        "ios" => d3d || android || !has("apple gpu"),
        _ => true,
    }
}

pub fn validate_fingerprint_coherence(fp: &FingerprintConfig) -> Vec<CoherenceIssue> {
    use CoherenceIssue::*;
    let mut issues = Vec::new();
    let os = fp.os.as_str();
    if fp.platform != platform_for(os) {
        issues.push(Platform);
    }
    let ua = fp.user_agent.to_ascii_lowercase();
    let mobile = ua.contains("mobile");
    let matches_os = match os {
        "windows" => ua.contains("windows nt") && !mobile,
        "macos" => ua.contains("macintosh") && !mobile,
        "linux" => ua.contains("linux") && !ua.contains("android") && !mobile,
        "android" => ua.contains("android") && mobile,
        "ios" => (ua.contains("iphone") || ua.contains("ipad")) && mobile,
        _ => false,
    };
    let major = ["chrome/", "crios/"]
        .iter()
        .find_map(|token| ua.split_once(token).and_then(|(_, v)| v.split('.').next()));
    if !matches_os || major.is_some_and(|v| v != fp.browser_version) {
        issues.push(UserAgent);
    }
    if fp.webgl_metadata == "custom" && gpu_conflict(fp) {
        issues.push(Gpu);
    }
    if fp.fonts_mode == "custom"
        && (fp.fonts.is_empty()
            || fp
                .fonts
                .iter()
                .any(|font| match font.trim().to_ascii_lowercase().as_str() {
                    "segoe ui" | "microsoft yahei" | "consolas" | "tahoma" | "cambria"
                    | "calibri" => os != "windows",
                    "sf pro text" | "sf pro display" | "pingfang sc" | "helvetica neue"
                    | "menlo" | "applegothic" | "hiragino sans" | "san francisco" => {
                        !matches!(os, "macos" | "ios")
                    }
                    "ubuntu" | "ubuntu mono" | "liberation sans" | "dejavu sans" => os != "linux",
                    "droid sans" => os != "android",
                    _ => false,
                }))
    {
        issues.push(Fonts);
    }
    if !CPU_CORES.contains(&fp.cpu_cores) || (fp.mobile() && fp.cpu_cores > 12) {
        issues.push(Cores);
    }
    if !MEMORY.contains(&fp.device_memory) {
        issues.push(Memory);
    }
    let (w, h, dpr) = (fp.screen_width, fp.screen_height, fp.device_pixel_ratio);
    let screen_ok = if fp.mobile() {
        (360..=1024).contains(&w) && (640..=1600).contains(&h) && (2.0..=4.0).contains(&dpr)
    } else {
        (800..=7680).contains(&w) && (640..=4320).contains(&h) && (1.0..=4.0).contains(&dpr)
    };
    if fp.screen_mode == "custom" && (!screen_ok || !matches!(fp.color_depth, 24 | 30 | 32)) {
        issues.push(Screen);
    }
    issues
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

    pub fn repair(&mut self, issue: CoherenceIssue) {
        use CoherenceIssue::*;
        match issue {
            Platform => self.platform = platform_for(&self.os).into(),
            UserAgent => self.user_agent = self.default_user_agent(),
            Gpu => {
                if let Some(gpu) = PRESETS.as_ref().and_then(|p| p.gpus.get(&self.os)?.first()) {
                    self.webgl_vendor = gpu.vendor.clone();
                    self.webgl_renderer = gpu.renderer.clone();
                }
            }
            Fonts => {
                if let Some(fonts) = PRESETS.as_ref().and_then(|p| p.font_sets.get(&self.os)) {
                    self.fonts.clone_from(fonts);
                }
            }
            Cores => self.cpu_cores = if self.os == "ios" { 6 } else { 8 },
            Memory => self.device_memory = 8.,
            Screen => {
                (
                    self.screen_width,
                    self.screen_height,
                    self.device_pixel_ratio,
                ) = screens_for(&self.os)[0];
                self.color_depth = 24;
            }
        }
    }

    pub fn denies_location(&self) -> bool {
        self.enabled && self.geolocation_mode == "block"
    }

    pub fn emulates_location(&self) -> bool {
        self.enabled && matches!(self.geolocation_mode.as_str(), "ip" | "custom")
    }

    pub fn effective_user_agent(&self) -> String {
        if self.user_agent_mode == "auto" || self.user_agent.is_empty() {
            self.default_user_agent()
        } else {
            self.user_agent.clone()
        }
    }

    pub fn align_to_kernel_major(&mut self, kernel_version: &str) {
        if let Some(major) = extract_major_version(kernel_version) {
            self.browser_version = major;
            if self.user_agent_mode == "auto" {
                self.update_ua();
            }
        }
    }

    pub fn generate(
        os: Option<&str>,
        current: Option<&Self>,
        scope: &str,
        align_kernel_major: Option<&str>,
    ) -> Self {
        let mut fp = current.cloned().unwrap_or_default();
        let mut seed = new_seed();
        while seed == fp.seed {
            seed = new_seed();
        }
        let mut rng = SplitMix64(seed);
        let Some(p) = PRESETS.as_ref() else { return fp };
        let systems = &p.os_list;
        let target = os.filter(|s| !s.is_empty()).unwrap_or(&fp.os);
        let system = systems
            .iter()
            .find(|s| s.id == target)
            .unwrap_or(&systems[0]);
        let id = system.id.as_str();
        let all = scope == "all" || id != fp.os;
        if all || scope == "ua" {
            fp.os = id.into();
            fp.os_version = rng.pick(&system.versions).clone();
            if let Some(major) = align_kernel_major.and_then(extract_major_version) {
                fp.browser_version = major;
            } else {
                fp.browser_version = rng.pick(&p.browser_versions).clone();
            }
            fp.user_agent_mode = "auto".into();
            fp.update_ua();
        }
        if all || scope == "noise" || fp.seed == 0 {
            fp.seed = seed;
        }
        if all || scope == "network" {
            let &(zone, lang, lat, lon) = rng.pick(&[
                ("America/New_York", "en-US", 40.7128, -74.006),
                ("America/Los_Angeles", "en-US", 34.0522, -118.2437),
                ("Europe/London", "en-GB", 51.5074, -0.1278),
                ("Europe/Berlin", "de-DE", 52.52, 13.405),
                ("Europe/Paris", "fr-FR", 48.8566, 2.3522),
                ("Asia/Shanghai", "zh-CN", 31.2304, 121.4737),
                ("Asia/Tokyo", "ja-JP", 35.6762, 139.6503),
                ("Asia/Seoul", "ko-KR", 37.5665, 126.978),
            ]);
            if let Some(l) = p.languages.iter().find(|l| l.code == lang) {
                fp.languages = l.chain.clone();
            }
            fp.timezone = zone.into();
            (fp.geo_latitude, fp.geo_longitude) = (lat, lon);
        }
        fp.vary_device(&mut rng, if all { "all" } else { scope });
        fp
    }

    fn vary_device(&mut self, rng: &mut SplitMix64, scope: &str) {
        let os = self.os.as_str();
        let all = matches!(scope, "all" | "batch");
        let Some(p) = PRESETS.as_ref() else { return };
        if (all || scope == "webgl")
            && let Some(options) = p.gpus.get(os).filter(|v| !v.is_empty())
        {
            let gpu = rng.pick(options);
            self.webgl_vendor = gpu.vendor.clone();
            self.webgl_renderer = gpu.renderer.clone();
        }
        if (scope == "all"
            || scope == "batch" && p.font_sets.values().any(|set| set == &self.fonts))
            && let Some(fonts) = p.font_sets.get(os)
        {
            self.fonts = fonts.clone();
        }
        if all || scope == "hardware" {
            let pairs: &[(u16, f64)] = match os {
                "ios" => &[(6, 4.), (6, 8.)],
                "android" => &[(8, 4.), (8, 8.)],
                "macos" if self.webgl_renderer.contains("M2 Pro") => &[(10, 8.), (12, 8.)],
                "macos" if self.webgl_vendor.contains("Apple") => &[(8, 8.)],
                "macos" => &[(8, 8.), (12, 8.), (16, 8.)],
                _ => &[(4, 4.), (4, 8.), (8, 8.), (12, 8.), (16, 8.)],
            };
            (self.cpu_cores, self.device_memory) = *rng.pick(pairs);
        }
        if all || scope == "screen" {
            let screens = screens_for(os);
            (
                self.screen_width,
                self.screen_height,
                self.device_pixel_ratio,
            ) = *rng.pick(screens);
        }
        if all || scope == "device" {
            let prefix = match os {
                "macos" => "MacBook",
                "ios" => "iPhone",
                "android" => "Android",
                "linux" => "linux",
                _ => "DESKTOP",
            };
            self.device_name = format!("{prefix}-{:07X}", rng.next() & 0xfffffff);
            let bytes = rng.next().to_le_bytes();
            self.mac_address = format!(
                "02:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4]
            );
        }
    }

    pub fn randomize_for_batch(&self, index: usize) -> Self {
        let mut copy = self.clone();
        let base = if self.seed == 0 {
            new_seed()
        } else {
            self.seed
        };
        let mut rng = SplitMix64(base.wrapping_add(index as u64));
        copy.seed = (rng.next() & MAX_SAFE_INTEGER).max(1);
        copy.update_ua();
        copy.vary_device(&mut rng, "batch");
        copy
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

    pub fn normalize(&mut self) -> Result<()> {
        if !matches!(
            self.os.as_str(),
            "windows" | "macos" | "linux" | "android" | "ios"
        ) || !matches!(self.user_agent_mode.as_str(), "auto" | "custom")
            || !matches!(
                self.platform.as_str(),
                "Win32" | "MacIntel" | "Linux x86_64" | "Linux armv8l" | "iPhone"
            )
            || !matches!(self.language_mode.as_str(), "ip" | "custom" | "system")
            || !matches!(self.timezone_mode.as_str(), "ip" | "custom" | "system")
            || !matches!(
                self.geolocation_mode.as_str(),
                "ip" | "custom" | "block" | "prompt"
            )
            || !matches!(
                self.webrtc.as_str(),
                "disabled" | "replace" | "proxy_only" | "real"
            )
            || !matches!(self.screen_mode.as_str(), "custom" | "real")
            || !matches!(self.canvas.as_str(), "noise" | "real" | "block")
            || !matches!(self.webgl_image.as_str(), "noise" | "real")
            || !matches!(self.webgl_metadata.as_str(), "custom" | "real")
            || !matches!(self.audio.as_str(), "noise" | "real")
            || !matches!(self.client_rects.as_str(), "noise" | "real")
            || !matches!(self.fonts_mode.as_str(), "custom" | "real")
            || !matches!(self.media_devices.as_str(), "noise" | "real" | "block")
            || !matches!(self.speech_voices.as_str(), "noise" | "real")
            || !matches!(self.do_not_track.as_str(), "default" | "on" | "off")
        {
            return Err("存在无效的指纹模式选项".into());
        }

        self.os_version = label(&self.os_version, 24, true)?;
        if self.browser_version.len() != 3
            || !matches!(self.browser_version.parse::<u16>(), Ok(130..=180))
        {
            return Err("浏览器版本应为 130～180".into());
        }
        self.user_agent = label(&self.user_agent, 400, false)?;
        self.update_ua();

        if !(1..=6).contains(&self.languages.len())
            || !self.languages.iter().all(|v| valid_language(v))
            || !valid_timezone(&self.timezone)
        {
            return Err("请检查语言列表和时区".into());
        }
        if !(-90.0..=90.0).contains(&self.geo_latitude)
            || !(-180.0..=180.0).contains(&self.geo_longitude)
            || !(1..=5000).contains(&self.geo_accuracy)
        {
            return Err("地理位置或精度超出范围".into());
        }
        if (!self.webrtc_public_ip.is_empty() && self.webrtc_public_ip.parse::<IpAddr>().is_err())
            || (!self.webrtc_local_ip.is_empty()
                && self.webrtc_local_ip.parse::<Ipv4Addr>().is_err())
        {
            return Err("请检查 WebRTC IP 地址".into());
        }
        if !(360..=7680).contains(&self.screen_width)
            || !(640..=4320).contains(&self.screen_height)
            || !matches!(self.color_depth, 24 | 30 | 32)
            || !(1.0..=4.0).contains(&self.device_pixel_ratio)
            || (self.cpu_cores != 0 && !CPU_CORES.contains(&self.cpu_cores))
            // Keep legacy "system"/physical RAM values editable until explicit audit repair.
            || (!MEMORY.contains(&self.device_memory) && !matches!(self.device_memory, 0. | 16. | 32.))
        {
            return Err("屏幕或硬件参数超出范围".into());
        }
        self.webgl_vendor = label(&self.webgl_vendor, 120, false)?;
        self.webgl_renderer = label(&self.webgl_renderer, 240, false)?;
        if self.fonts.len() > 64 {
            return Err("最多 64 种字体".into());
        }
        for font in &mut self.fonts {
            *font = label(font, 64, true)?;
        }
        if self.media_microphones > 4 || self.media_cameras > 4 || self.media_speakers > 4 {
            return Err("每类媒体设备最多 4 台".into());
        }
        if self.port_scan_allowlist.len() > 32 || self.port_scan_allowlist.contains(&0) {
            return Err("最多允许 32 个端口，范围 1～65535".into());
        }
        self.device_name = label(&self.device_name, 40, false)?;
        if !self.mac_address.is_empty()
            && !(self.mac_address.len() == 17
                && self
                    .mac_address
                    .split(':')
                    .all(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_hexdigit())))
        {
            return Err("MAC 地址格式无效".into());
        }
        if self.seed == 0 {
            self.seed = new_seed();
        }
        Ok(())
    }

    pub fn update_ua(&mut self) {
        if self.user_agent_mode == "auto" || self.user_agent.is_empty() {
            self.user_agent = self.default_user_agent();
            self.platform = platform_for(&self.os).into();
        }
    }

    fn default_user_agent(&self) -> String {
        let v = &self.browser_version;
        let platform = match self.os.as_str() {
            "macos" => "Macintosh; Intel Mac OS X 10_15_7".into(),
            "linux" => "X11; Linux x86_64".into(),
            "android" => format!("Linux; Android {}; K", self.os_version),
            "ios" => {
                return format!(
                    "Mozilla/5.0 (iPhone; CPU iPhone OS {} like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/{v}.0.0.0 Mobile/15E148 Safari/604.1",
                    self.os_version.replace('.', "_")
                );
            }
            _ => "Windows NT 10.0; Win64; x64".into(),
        };
        let mobile = if self.os == "android" { " Mobile" } else { "" };
        format!(
            "Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v}.0.0.0{mobile} Safari/537.36"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_presets_and_batches_validate_and_reserve_desktop_space() -> Result<()> {
        let presets = PRESETS.as_ref().ok_or("missing presets")?;
        for (os, reserve) in [
            ("windows", 40),
            ("macos", 25),
            ("linux", 28),
            ("android", 0),
            ("ios", 0),
        ] {
            let mut fp = FingerprintConfig::generate(Some(os), None, "all", Some("159"));
            for gpu in &presets.gpus[os] {
                fp.webgl_vendor.clone_from(&gpu.vendor);
                fp.webgl_renderer.clone_from(&gpu.renderer);
                assert_eq!(
                    validate_fingerprint_coherence(&fp),
                    [],
                    "{os}: {}",
                    gpu.renderer
                );
            }
            for i in 0..32 {
                let mut batch = fp.randomize_for_batch(i);
                batch.normalize()?;
                assert_eq!(
                    validate_fingerprint_coherence(&batch),
                    [],
                    "{os}: {batch:?}"
                );
                assert_eq!(batch.screen_height - batch.avail_height(), reserve);
                assert_eq!(batch.user_agent.contains("Mobile"), batch.mobile());
            }
            fp.screen_height = 12;
            assert!((1..=12).contains(&fp.avail_height()));
        }
        Ok(())
    }

    #[test]
    fn cross_dimension_conflicts_are_repairable_without_changing_valid_options() -> Result<()> {
        use CoherenceIssue::*;
        let mut fp = FingerprintConfig {
            os: "macos".into(),
            cpu_cores: 0,
            device_memory: 3.,
            screen_width: 412,
            fonts: vec!["Microsoft YaHei".into()],
            ..Default::default()
        };
        let issues = validate_fingerprint_coherence(&fp);
        assert_eq!(
            issues,
            [Platform, UserAgent, Gpu, Fonts, Cores, Memory, Screen]
        );
        for issue in issues {
            fp.repair(issue);
        }
        assert!(validate_fingerprint_coherence(&fp).is_empty());
        for memory in MEMORY {
            fp.device_memory = memory;
            fp.normalize()?;
            assert!(validate_fingerprint_coherence(&fp).is_empty());
        }
        fp.device_memory = 16.;
        fp.webgl_vendor = "Google Inc. (NVIDIA)".into();
        assert_eq!(validate_fingerprint_coherence(&fp), [Gpu, Memory]);
        fp.webgl_metadata = "real".into();
        fp.fonts_mode = "real".into();
        fp.fonts.clear();
        assert_eq!(validate_fingerprint_coherence(&fp), [Memory]);
        Ok(())
    }

    #[test]
    fn generates_os_coherent_and_kernel_aligned_fingerprint() {
        let mut fp =
            FingerprintConfig::generate(Some("macos"), None, "all", Some("150.0.7871.186"));
        fp.normalize().unwrap();
        assert_eq!(fp.os, "macos");
        assert_eq!(fp.platform, "MacIntel");
        assert_eq!(fp.browser_version, "150");
        assert!(fp.user_agent.contains("Chrome/150.0.0.0"));
        assert!(valid_timezone(&fp.timezone));
        assert!(valid_language(&fp.languages[0]));

        fp.align_to_kernel_major("159.0.8154.108");
        assert_eq!(fp.browser_version, "159");
        assert!(fp.user_agent.contains("Chrome/159.0.0.0"));
    }
}

#[cfg(test)]
mod preset_validation {
    use super::*;
    #[test]
    fn missing_fields_fail_closed() {
        assert!(valid_presets());
        assert!(decode_presets("{}").is_none());
    }
}
