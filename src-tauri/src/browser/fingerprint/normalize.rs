//! Input validation and user-agent normalization.
use super::config::{CPU_CORES, FingerprintConfig, MEMORY, new_seed, platform_for};
use crate::core::{validation::label, vault::Result};
use std::net::{IpAddr, Ipv4Addr};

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
    let mut id = [0u16; 64];
    for (unit, byte) in id.iter_mut().zip(zone.bytes()) {
        *unit = u16::from(byte);
    }
    let mut out = [0; 128];
    let (mut system, mut status) = (0, 0);
    // SAFETY: ICU reads explicit UTF-16 length and writes to bounded stack buffer.
    unsafe {
        ucal_getCanonicalTimeZoneID(
            id.as_ptr(),
            zone.len() as i32,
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
    let mut input = [0u8; 256];
    input[..tag.len()].copy_from_slice(tag.as_bytes());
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

pub fn extract_major_version(raw: &str) -> Option<String> {
    let major = raw.trim().split('.').next()?;
    if major.len() == 3 && matches!(major.parse::<u16>(), Ok(130..=180)) {
        Some(major.to_owned())
    } else {
        None
    }
}

impl FingerprintConfig {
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

    pub(super) fn default_user_agent(&self) -> String {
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
