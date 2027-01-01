use crate::core::model::now;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PLUGIN_MEDIA_DOWNLOADER: &str = "builtin.media-downloader";
pub const PLUGIN_CLOUD_DRIVE_HUB: &str = "builtin.cloud-drive-hub";
pub(super) const MAX_TRANSFER_HISTORY: usize = 100;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub category: String, // "media" | "cloud" | "tool"
    pub kind: String,     // "builtin" | "web_tool" | "local_manifest"
    pub icon: String, // "download" | "cloud" | "sparkles" | "globe" | "wrench" | "terminal" | "blocks"
    pub author: String,
    pub permissions: Vec<String>,
    pub entry_url: String,
    pub default_profile_id: u32,
    pub manifest_dir: String,
    pub installed_at: u64,
}

impl Default for WorkbenchPlugin {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: "1.0.0".into(),
            description: String::new(),
            category: "tool".into(),
            kind: "web_tool".into(),
            icon: "sparkles".into(),
            author: "个人工作台".into(),
            permissions: Vec::new(),
            entry_url: String::new(),
            default_profile_id: 0,
            manifest_dir: String::new(),
            installed_at: now(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchPluginView {
    #[serde(flatten)]
    pub plugin: WorkbenchPlugin,
    pub enabled: bool,
    pub pinned: bool,
    pub builtin: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct CloudBookmark {
    pub id: String,
    pub title: String,
    pub provider_id: String,
    pub provider_name: String,
    pub clean_url: String,
    pub extract_code: String,
    pub note: String,
    pub tags: Vec<String>,
    pub profile_id: u32,
    pub created_at: u64,
}

impl Default for CloudBookmark {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            provider_id: "direct_http".into(),
            provider_name: "HTTP 直链".into(),
            clean_url: String::new(),
            extract_code: String::new(),
            note: String::new(),
            tags: Vec::new(),
            profile_id: 0,
            created_at: now(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TransferRecord {
    pub submitted_by: String,
    pub auto_pull_back: bool,
    pub id: String,
    pub source: String, // "video" | "cloud"
    pub title: String,
    pub url: String,
    pub profile_id: u32,
    pub profile_name: String,
    #[serde(default)]
    pub sync_uuid: String,
    pub quality: String,
    pub format_id: String,
    pub subtitles: bool,
    pub file_name: String,
    pub referer: String,
    pub save_dir: String,
    pub output_path: String,
    pub status: String, // "queued" | "running" | "completed" | "failed" | "cancelled"
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: u64,
    pub speed_text: String,
    pub eta_text: String,
    pub error: String,
    pub created_at: u64,
    pub updated_at: u64,
}

impl TransferRecord {
    pub(crate) fn owned_download(&self, peer: &str) -> bool {
        !peer.is_empty()
            && self.submitted_by == peer
            && matches!(self.source.as_str(), "video" | "cloud")
            && crate::network::address::valid(&self.url)
    }

    pub(crate) fn has_scoped_output(&self) -> bool {
        let root = std::path::Path::new(&self.save_dir);
        let file = std::path::Path::new(&self.output_path);
        if !root.is_absolute()
            || !file.is_absolute()
            || crate::core::paths::plain_or_absent(root).is_err()
            || crate::core::paths::plain_or_absent(file).is_err()
        {
            return false;
        }
        let Ok(meta) = std::fs::metadata(file) else {
            return false;
        };
        if !meta.is_file()
            || meta.len() != self.downloaded_bytes
            || self.total_bytes != Some(meta.len())
            || meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .is_none_or(|t| t.as_secs() > self.updated_at)
        {
            return false;
        }
        let (Ok(root), Ok(file)) = (std::fs::canonicalize(root), std::fs::canonicalize(file))
        else {
            return false;
        };
        file.starts_with(root)
    }
}

impl Default for TransferRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            submitted_by: String::new(),
            auto_pull_back: false,
            source: "video".into(),
            title: String::new(),
            url: String::new(),
            profile_id: 0,
            profile_name: String::new(),
            sync_uuid: String::new(),
            quality: String::new(),
            format_id: String::new(),
            subtitles: false,
            file_name: String::new(),
            referer: String::new(),
            save_dir: String::new(),
            output_path: String::new(),
            status: "queued".into(),
            percent: 0.0,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bytes_per_sec: 0,
            speed_text: String::new(),
            eta_text: String::new(),
            error: String::new(),
            created_at: now(),
            updated_at: now(),
        }
    }
}

fn default_pinned_plugins() -> Vec<String> {
    vec![
        PLUGIN_MEDIA_DOWNLOADER.to_owned(),
        PLUGIN_CLOUD_DRIVE_HUB.to_owned(),
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchState {
    #[serde(skip)]
    pub(crate) storage_unavailable: bool,
    pub disabled_plugins: Vec<String>,
    pub pinned_plugins: Vec<String>,
    pub download_dir: String,
    pub custom_plugins: Vec<WorkbenchPlugin>,
    pub cloud_bookmarks: Vec<CloudBookmark>,
    pub cloud_drive_profiles: BTreeMap<String, u32>,
    pub transfer_history: Vec<TransferRecord>,
    pub canvas_layout: serde_json::Value,
}

impl Default for WorkbenchState {
    fn default() -> Self {
        Self {
            storage_unavailable: false,
            disabled_plugins: Vec::new(),
            pinned_plugins: default_pinned_plugins(),
            download_dir: String::new(),
            custom_plugins: Vec::new(),
            cloud_bookmarks: Vec::new(),
            cloud_drive_profiles: BTreeMap::new(),
            transfer_history: Vec::new(),
            canvas_layout: serde_json::Value::Null,
        }
    }
}

pub fn builtin_plugins() -> Vec<WorkbenchPlugin> {
    vec![
        WorkbenchPlugin {
            id: PLUGIN_MEDIA_DOWNLOADER.into(),
            name: "视频下载".into(),
            version: "1.0.0".into(),
            description: "万能链接解析 · yt-dlp / ffmpeg · 复用隔离环境 Cookie 与代理，支持多站视频、音频与字幕高速下载".into(),
            category: "media".into(),
            kind: "builtin".into(),
            icon: "video".into(),
            author: "lulu浏览器 官方内置".into(),
            permissions: vec!["隔离 Cookie".into(), "独立代理".into(), "yt-dlp / FFmpeg".into()],
            entry_url: String::new(),
            default_profile_id: 0,
            manifest_dir: String::new(),
            installed_at: 0,
        },
        WorkbenchPlugin {
            id: PLUGIN_CLOUD_DRIVE_HUB.into(),
            name: "网盘下载".into(),
            version: "1.0.0".into(),
            description: "17 家主流网盘解析 · 原生直链下载 · 环境账号隔离，自动提取分享口令密码并支持断点续传".into(),
            category: "cloud".into(),
            kind: "builtin".into(),
            icon: "cloud".into(),
            author: "lulu浏览器 官方内置".into(),
            permissions: vec!["17 家网盘识别".into(), "原生直链下载".into(), "环境账号隔离".into()],
            entry_url: String::new(),
            default_profile_id: 0,
            manifest_dir: String::new(),
            installed_at: 0,
        },
    ]
}
