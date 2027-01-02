//! Inspect a media URL through the selected profile and build the format menu.

use super::discovery::{format_spec, locate_ffmpeg, locate_yt_dlp, media_command};
use super::types::{CREATE_NO_WINDOW, MediaFormatOption, ParsedMediaInfo};
use crate::core::{context::AppState, vault::Result};
use crate::network::address::valid;
use crate::plugins::{create_temp_cookie_file_for_profile, start_profile_proxy_bridge};
use base64::Engine as _;
use serde_json::Value;
use std::{process::Stdio, time::Duration};

const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;

fn media_link(candidate: &str) -> bool {
    use url::Host;
    let Ok(url) = crate::network::address::web_url(candidate) else {
        return false;
    };
    let public_v4 = |ip: std::net::Ipv4Addr| {
        ip.octets()[0] != 0
            && !ip.is_private()
            && !ip.is_loopback()
            && !ip.is_link_local()
            && !ip.is_unspecified()
            && !ip.is_multicast()
            && !ip.is_broadcast()
    };
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name.contains('.') && !name.ends_with(".localhost") && !name.ends_with(".local")
        }
        Some(Host::Ipv4(ip)) => public_v4(ip),
        Some(Host::Ipv6(ip)) if ip.is_loopback() || ip.is_unspecified() => false,
        Some(Host::Ipv6(ip)) => ip.to_ipv4().map_or_else(
            || !ip.is_unique_local() && !ip.is_unicast_link_local() && !ip.is_multicast(),
            public_v4,
        ),
        None => false,
    }
}

pub(crate) fn extract_media_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() == 12 && raw.starts_with("BV") && raw.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Some(format!("https://www.bilibili.com/video/{raw}/"));
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("javascript:") || lower.starts_with("file:") {
        return None;
    }
    for (i, _) in lower.match_indices("http") {
        if !lower[i..].starts_with("https://") && !lower[i..].starts_with("http://") {
            continue;
        }
        if raw[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || "@/=".contains(c)) {
            continue;
        }
        let link = raw[i..]
            .split(|c: char| c.is_whitespace() || "【】「」（），。；！、？《》“”<>\"".contains(c))
            .next()?
            .trim_end_matches(['.', ',', ';', ':', '!', ')', ']', '}', '\'', '?']);
        if media_link(link) {
            return Some(link.to_owned());
        }
    }
    for token in raw.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 12
            && token.starts_with("BV")
            && token.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Some(format!("https://www.bilibili.com/video/{token}/"));
        }
    }
    None
}

pub fn build_format_options_from_json(meta: &Value) -> Vec<MediaFormatOption> {
    format_options(meta, true)
}
fn format_options(meta: &Value, merge: bool) -> Vec<MediaFormatOption> {
    let mut max_height = 0u64;
    let mut best_size: Option<u64> = None;
    let mut size_1080: Option<u64> = None;
    let mut size_720: Option<u64> = None;
    let mut audio_size: Option<u64> = None;

    if let Some(formats) = meta["formats"].as_array() {
        for f in formats {
            let h = f["height"].as_u64().unwrap_or(0);
            let fsize = f["filesize"]
                .as_u64()
                .or_else(|| f["filesize_approx"].as_u64());
            let vcodec = f["vcodec"].as_str().unwrap_or("none");
            let acodec = f["acodec"].as_str().unwrap_or("none");

            if !merge && acodec == "none" {
                continue;
            }
            if h > max_height {
                max_height = h;
                if let Some(sz) = fsize {
                    best_size = Some(sz);
                }
            }
            if (720..=1080).contains(&h)
                && vcodec != "none"
                && let Some(sz) = fsize
            {
                size_1080 = Some(size_1080.map_or(sz, |cur| cur.max(sz)));
            }
            if (480..=720).contains(&h)
                && vcodec != "none"
                && let Some(sz) = fsize
            {
                size_720 = Some(size_720.map_or(sz, |cur| cur.max(sz)));
            }
            if vcodec == "none"
                && acodec != "none"
                && let Some(sz) = fsize
            {
                audio_size = Some(audio_size.map_or(sz, |cur| cur.max(sz)));
            }
        }
    }

    let best_res = if max_height >= 2160 {
        "4K / 2160p".to_owned()
    } else if max_height > 0 {
        format!("{max_height}p")
    } else {
        "最高可用".to_owned()
    };

    let mut opts = vec![
        MediaFormatOption {
            id: "best".into(),
            label: format!("最佳画质（{best_res}）"),
            format_spec: format_spec("best", merge).into(),
            ext: "mp4".into(),
            resolution: best_res,
            filesize_bytes: best_size.or_else(|| meta["filesize_approx"].as_u64()),
            audio_only: false,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "1080p".into(),
            label: "1080P 高清 MP4".into(),
            format_spec: format_spec("1080p", merge).into(),
            ext: "mp4".into(),
            resolution: "1080p".into(),
            filesize_bytes: size_1080,
            audio_only: false,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "720p".into(),
            label: "720P 流畅 MP4".into(),
            format_spec: format_spec("720p", merge).into(),
            ext: "mp4".into(),
            resolution: "720p".into(),
            filesize_bytes: size_720,
            audio_only: false,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "audio_mp3".into(),
            label: "仅提取音频 (MP3)".into(),
            format_spec: format_spec("audio_mp3", merge).into(),
            ext: "mp3".into(),
            resolution: "Audio".into(),
            filesize_bytes: audio_size,
            audio_only: true,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "best_sub".into(),
            label: "最佳画质 + 内嵌字幕".into(),
            format_spec: format_spec("best_sub", merge).into(),
            ext: "mp4".into(),
            resolution: "最佳 + 字幕".into(),
            filesize_bytes: best_size,
            audio_only: false,
            with_subtitles: true,
        },
    ];
    if max_height > 0 && max_height < 720 {
        opts.retain(|o| o.id != "1080p");
    }
    if !merge {
        for opt in &mut opts {
            match opt.id.as_str() {
                "audio_mp3" => {
                    opt.label = "优先音频（原格式）".into();
                    opt.ext = "m4a".into();
                }
                "best_sub" => opt.label = "最佳画质 + 外挂字幕".into(),
                _ => opt.label = opt.label.replace(" MP4", ""),
            }
        }
    }
    opts
}

async fn fetch_thumbnail_data_uri(bridge_url: &str, thumb_url: &str) -> String {
    if !valid(thumb_url) {
        return String::new();
    }
    let Ok(proxy) = reqwest::Proxy::all(bridge_url) else {
        return String::new();
    };
    let Ok(client) = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(4))
        .connect_timeout(Duration::from_secs(3))
        .user_agent("LumaBrowse/3.1")
        .build()
    else {
        return String::new();
    };
    let Ok(resp) = client.get(thumb_url).send().await else {
        return String::new();
    };
    if !resp.status().is_success() {
        return String::new();
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .split(';')
        .next()
        .unwrap_or("image/jpeg")
        .trim()
        .to_owned();
    if !mime.starts_with("image/") {
        return String::new();
    }
    let Ok(bytes) = crate::sync::bounded::http(resp, MAX_THUMBNAIL_BYTES).await else {
        return String::new();
    };
    if bytes.is_empty() {
        return String::new();
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    format!("data:{mime};base64,{encoded}")
}

pub async fn parse_media_url(
    state: &AppState,
    url_raw: &str,
    profile_id: u32,
) -> Result<ParsedMediaInfo> {
    let url_clean =
        extract_media_url(url_raw).ok_or("请粘贴有效的公开视频链接、分享文案或 BV 号")?;
    let (yt_dlp, _) = locate_yt_dlp(&state.data_dir)
        .ok_or("尚未安装 yt-dlp 解析引擎，请点击上方「一键安装 yt-dlp」")?;

    let (bridge, _) = start_profile_proxy_bridge(state, profile_id)?;
    let temp_cookies = create_temp_cookie_file_for_profile(state, profile_id)?;

    let mut cmd = media_command(&yt_dlp);
    let ffmpeg = locate_ffmpeg(&state.data_dir);
    if let Some((path, _)) = &ffmpeg
        && let Some(parent) = path.parent()
    {
        cmd.arg("--ffmpeg-location").arg(parent);
    } else if ffmpeg.is_none() {
        cmd.args(["-f", "b[ext=mp4]/b/bv*/ba"]);
    }
    cmd.args([
        "--dump-single-json",
        "--no-warnings",
        "--no-playlist",
        "--socket-timeout",
        "20",
        "--proxy",
        &bridge.local_url(),
    ]);
    if let Some(ref ck) = temp_cookies {
        cmd.arg("--cookies").arg(ck.path());
    }
    cmd.arg(&url_clean)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(
        Duration::from_secs(45),
        crate::sync::bounded::output(&mut cmd, 8 * 1024 * 1024),
    )
    .await
    .map_err(|_| "解析链接超时（45 秒），请检查所选隔离环境的网络与代理线路")??;

    // Immediately drop RAII cookie file before processing output
    drop(temp_cookies);

    if !output.status.success() {
        return Err("链接解析失败，请检查链接、登录状态和网络，或更新 yt-dlp".into());
    }

    let meta: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("解析 yt-dlp 输出元数据失败：{e}"))?;

    let title = meta["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("未命名媒体资源")
        .to_owned();
    let uploader = meta["uploader"]
        .as_str()
        .or_else(|| meta["channel"].as_str())
        .unwrap_or("")
        .to_owned();
    let extractor = meta["extractor_key"]
        .as_str()
        .or_else(|| meta["extractor"].as_str())
        .unwrap_or("Web")
        .to_owned();
    let duration_secs = meta["duration"]
        .as_f64()
        .filter(|d| *d > 0.0)
        .map(|d| d.round() as u64);
    let webpage_url = meta["webpage_url"]
        .as_str()
        .filter(|s| valid(s))
        .unwrap_or(&url_clean)
        .to_owned();

    let mut sub_langs = Vec::new();
    for field in ["subtitles", "automatic_captions"] {
        if let Some(obj) = meta[field].as_object() {
            for k in obj.keys() {
                if !sub_langs.contains(k) && sub_langs.len() < 12 {
                    sub_langs.push(k.clone());
                }
            }
        }
    }
    let has_subtitles = !sub_langs.is_empty();
    let format_options = format_options(&meta, ffmpeg.is_some());

    let thumb_raw = meta["thumbnail"].as_str().unwrap_or("");
    let thumbnail = if !thumb_raw.is_empty() {
        fetch_thumbnail_data_uri(&bridge.local_url(), thumb_raw).await
    } else {
        String::new()
    };

    drop(bridge);

    Ok(ParsedMediaInfo {
        url: url_clean,
        title,
        uploader,
        extractor,
        duration_secs,
        thumbnail,
        webpage_url,
        has_subtitles,
        subtitle_langs: sub_langs,
        format_options,
    })
}
