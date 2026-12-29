//! Status, format, task and progress data shared by the media tools.

use serde::{Deserialize, Serialize};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub installed: bool,
    pub path: String,
    pub version: String,
    pub managed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaEngineStatus {
    pub installed: bool,
    pub path: String,
    pub version: String,
    pub managed: bool,
    pub download_dir: String,
    pub installing: bool,
    pub yt_dlp: ToolStatus,
    pub ffmpeg: ToolStatus,
    pub node: ToolStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormatOption {
    pub id: String,
    pub label: String,
    pub format_spec: String,
    pub ext: String,
    pub resolution: String,
    pub filesize_bytes: Option<u64>,
    pub audio_only: bool,
    pub with_subtitles: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedMediaInfo {
    pub url: String,
    pub title: String,
    pub uploader: String,
    pub extractor: String,
    pub duration_secs: Option<u64>,
    pub thumbnail: String,
    pub webpage_url: String,
    pub has_subtitles: bool,
    pub subtitle_langs: Vec<String>,
    pub format_options: Vec<MediaFormatOption>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDownloadInput {
    pub url: String,
    pub title: Option<String>,
    pub profile_id: u32,
    #[serde(default)]
    pub sync_uuid: Option<String>,
    pub format_id: String,
    pub quality_label: Option<String>,
    pub subtitles: Option<bool>,
    pub save_dir: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct YtDlpProgressSample {
    pub percent: Option<f32>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_text: String,
    pub eta_text: String,
}
