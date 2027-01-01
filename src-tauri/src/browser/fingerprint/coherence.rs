//! Cross-field checks and targeted repairs for previously saved configurations.
use super::{
    config::{CPU_CORES, FingerprintConfig, MEMORY, platform_for},
    generate::{PRESETS, screens_for},
};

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
    pub fn repair(&mut self, issue: CoherenceIssue) {
        use CoherenceIssue::*;
        match issue {
            Platform => self.platform = platform_for(&self.os).into(),
            UserAgent => self.user_agent = self.default_user_agent(),
            Gpu => {
                if let Some(gpu) = PRESETS.as_ref().and_then(|p| p.gpus.get(&self.os)?.first()) {
                    self.webgl_vendor.clone_from(&gpu.vendor);
                    self.webgl_renderer.clone_from(&gpu.renderer);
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
}
