use crate::core::model::normalize_runtime;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    #[default]
    Visible,
    Headless,
    Stealth,
}

impl LaunchMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "headless" | "ai" | "background" => Self::Headless,
            "stealth" | "hidden" => Self::Stealth,
            _ => Self::Visible,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Headless => "headless",
            Self::Stealth => "stealth",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Chromium,
    Camoucat,
    Servo,
}

impl EngineKind {
    pub fn parse(s: &str) -> Self {
        match normalize_runtime(s).as_str() {
            "camoucat" => Self::Camoucat,
            "servo" => Self::Servo,
            _ => Self::Chromium,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chromium => "chromium",
            Self::Camoucat => "camoucat",
            Self::Servo => "servo",
        }
    }
}

pub const SYSTEM_KERNEL_ID: &str = "__system__";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedEngine {
    pub family: String,
    pub name: String,
    pub available: bool,
    pub version: String,
    pub path: String,
    pub custom_path: String,
    pub detected_name: String,
    pub is_fingerprint_patched: bool,
    pub capabilities: Vec<&'static str>,
    #[serde(default)]
    pub active_kernel_id: String,
    #[serde(default)]
    pub system_path: String,
    #[serde(default)]
    pub system_name: String,
    #[serde(default)]
    pub system_version: String,
    #[serde(default)]
    pub fallback_notice: String,
}

#[derive(Clone)]
pub struct LaunchSpec {
    pub profile_id: u32,
    pub kind: EngineKind,
    pub executable: PathBuf,
    pub engine_version: String,
    pub is_fingerprint_patched: bool,
    pub profile_dir: PathBuf,
    pub proxy_url: Option<String>,
    pub cdp_port: Option<u16>,
    pub webdriver_port: Option<u16>,
    pub extensions: Vec<String>,
    pub urls: Vec<String>,
    pub background: bool,
    pub launch_mode: LaunchMode,
    pub dark: bool,
    pub performance_mode: String,
}

impl LaunchSpec {
    pub(super) fn directory(&self) -> Result<&str> {
        self.profile_dir
            .to_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "环境目录无效".into())
    }

    pub(super) fn bridge_port(&self) -> Result<Option<u16>> {
        self.proxy_url
            .as_deref()
            .map(|url| {
                url.strip_prefix("http://127.0.0.1:")
                    .filter(|port| port.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|port| port.parse().ok())
                    .filter(|&port| port != 0)
                    .ok_or_else(|| "本地代理桥地址无效".into())
            })
            .transpose()
    }

    pub(super) fn append_urls(&self, args: &mut Vec<String>) -> Result<()> {
        if self.urls.is_empty() {
            args.push("about:blank".into());
        } else {
            for url in &self.urls {
                if url != "about:blank" && !valid(url) {
                    return Err("启动页网址无效".into());
                }
                args.push(url.clone());
            }
        }
        Ok(())
    }
}
