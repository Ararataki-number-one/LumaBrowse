//! Seeded device variation and per-platform presets.
use super::{
    config::{FingerprintConfig, MAX_SAFE_INTEGER, new_seed},
    normalize::extract_major_version,
};
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Presets {
    os_list: Vec<System>,
    pub(super) browser_versions: Vec<String>,
    languages: Vec<Language>,
    pub(super) gpus: std::collections::HashMap<String, Vec<Gpu>>,
    pub(super) font_sets: std::collections::HashMap<String, Vec<String>>,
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
pub(super) struct Gpu {
    pub(super) vendor: String,
    pub(super) renderer: String,
}
pub(super) const SOURCE: &str = include_str!("../fingerprint_presets.json");
pub(super) fn decode_presets(raw: &str) -> Option<Presets> {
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
pub(super) static PRESETS: LazyLock<Option<Presets>> = LazyLock::new(|| decode_presets(SOURCE));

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

pub(super) fn screens_for(os: &str) -> &'static [(u32, u32, f64)] {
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

impl FingerprintConfig {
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
                fp.languages.clone_from(&l.chain);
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
            self.webgl_vendor.clone_from(&gpu.vendor);
            self.webgl_renderer.clone_from(&gpu.renderer);
        }
        if (scope == "all"
            || scope == "batch" && p.font_sets.values().any(|set| set == &self.fonts))
            && let Some(fonts) = p.font_sets.get(os)
        {
            self.fonts.clone_from(fonts);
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
}
