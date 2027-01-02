//! Universal Link & Media Downloader Engine (100% MIT pure-Rust subprocess orchestrator).
//! Manages external `yt-dlp.exe`, `ffmpeg.exe`, and `node.exe` strictly with `CREATE_NO_WINDOW`,
//! short-lived RAII `ProxyBridgeGuard`, and short-lived RAII `TempCookieFile` (zero plaintext leftovers).

mod discovery;
mod download;
mod install;
mod metadata;
mod release;
#[cfg(test)]
mod tests;
mod types;

pub use super::transfer_control::kill_process_tree;
pub use discovery::{
    detect_media_engine, locate_ffmpeg, locate_node, locate_yt_dlp, managed_yt_dlp_path,
};
pub use download::{parse_yt_dlp_progress_line, run_yt_dlp_download};
pub use install::{cancel_yt_dlp_install, install_or_update_yt_dlp};
pub(crate) use metadata::extract_media_url;
pub use metadata::{build_format_options_from_json, parse_media_url};
pub use types::{
    CREATE_NO_WINDOW, MediaDownloadInput, MediaEngineStatus, MediaFormatOption, ParsedMediaInfo,
    ToolStatus, YtDlpProgressSample,
};
