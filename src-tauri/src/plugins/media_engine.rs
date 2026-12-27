//! Universal Link & Media Downloader Engine (100% MIT pure-Rust subprocess orchestrator).
//! Manages external `yt-dlp.exe`, `ffmpeg.exe`, and `node.exe` strictly with `CREATE_NO_WINDOW`,
//! short-lived RAII `ProxyBridgeGuard`, and short-lived RAII `TempCookieFile` (zero plaintext leftovers).
use crate::core::RecoverLock;
use crate::core::{state::AppState, vault::Result};
use crate::network::{address::valid, proxy_bridge::ProxyBridge};
use crate::plugins::{
    ProxyBridgeGuard, create_temp_cookie_file_for_profile, start_profile_proxy_bridge,
};
use crate::sync::SyncEventEmitter;
use base64::Engine as _;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::io::{AsyncBufReadExt, BufReader};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const YT_DLP_RELEASE_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;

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

pub fn managed_yt_dlp_path(data_dir: &Path) -> PathBuf {
    data_dir.join("tools").join("yt-dlp").join("yt-dlp.exe")
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_ffmpeg_winget() -> Option<PathBuf> {
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let link = local_app
        .join("Microsoft")
        .join("WinGet")
        .join("Links")
        .join("ffmpeg.exe");
    if link.is_file() {
        return Some(link);
    }
    let pkgs = local_app.join("Microsoft").join("WinGet").join("Packages");
    let rd = fs::read_dir(pkgs).ok()?;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if !name_s.to_ascii_lowercase().contains("ffmpeg") {
            continue;
        }
        let root = entry.path();
        if let Ok(sub_rd) = fs::read_dir(&root) {
            for sub in sub_rd.flatten() {
                let candidate = sub.path().join("bin").join("ffmpeg.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        let direct = root.join("bin").join("ffmpeg.exe");
        if direct.is_file() {
            return Some(direct);
        }
    }
    None
}

fn probe_tool_version(exe: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let Ok(mut child) = cmd.spawn() else {
        return String::new();
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let Ok(out) = child.wait_with_output() else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    if let Some(rest) = first.strip_prefix("ffmpeg version ") {
        rest.split_whitespace().next().unwrap_or("").to_owned()
    } else {
        first.chars().take(48).collect()
    }
}

pub fn locate_yt_dlp(data_dir: &Path) -> Option<(PathBuf, bool)> {
    let managed = managed_yt_dlp_path(data_dir);
    if managed.is_file() {
        return Some((managed, true));
    }
    find_in_path("yt-dlp.exe").map(|p| (p, false))
}

pub fn locate_ffmpeg(data_dir: &Path) -> Option<(PathBuf, bool)> {
    let managed = data_dir.join("tools").join("ffmpeg").join("ffmpeg.exe");
    if managed.is_file() {
        return Some((managed, true));
    }
    if let Some(p) = find_in_path("ffmpeg.exe") {
        return Some((p, false));
    }
    find_ffmpeg_winget().map(|p| (p, false))
}

pub fn locate_node() -> Option<PathBuf> {
    if let Some(p) = find_in_path("node.exe") {
        return Some(p);
    }
    let std_path = PathBuf::from(r"C:\Program Files\nodejs\node.exe");
    std_path.is_file().then_some(std_path)
}

pub fn detect_media_engine(
    data_dir: &Path,
    download_dir: &Path,
    installing: bool,
) -> MediaEngineStatus {
    let yt_dlp = match locate_yt_dlp(data_dir) {
        Some((p, managed)) => {
            let ver = probe_tool_version(&p, &["--version"]);
            ToolStatus {
                installed: true,
                path: p.display().to_string(),
                version: ver,
                managed,
            }
        }
        None => ToolStatus {
            installed: false,
            path: String::new(),
            version: String::new(),
            managed: false,
        },
    };
    let ffmpeg = match locate_ffmpeg(data_dir) {
        Some((p, managed)) => {
            let ver = probe_tool_version(&p, &["-version"]);
            ToolStatus {
                installed: true,
                path: p.display().to_string(),
                version: ver,
                managed,
            }
        }
        None => ToolStatus {
            installed: false,
            path: String::new(),
            version: String::new(),
            managed: false,
        },
    };
    let node = match locate_node() {
        Some(p) => {
            let ver = probe_tool_version(&p, &["--version"]);
            ToolStatus {
                installed: true,
                path: p.display().to_string(),
                version: ver,
                managed: false,
            }
        }
        None => ToolStatus {
            installed: false,
            path: String::new(),
            version: String::new(),
            managed: false,
        },
    };

    MediaEngineStatus {
        installed: yt_dlp.installed,
        path: yt_dlp.path.clone(),
        version: yt_dlp.version.clone(),
        managed: yt_dlp.managed,
        download_dir: download_dir.display().to_string(),
        installing,
        yt_dlp,
        ffmpeg,
        node,
    }
}

fn replace_engine(part: &Path, dest: &Path, cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err("已取消安装".into());
    }
    let backup = dest.with_extension("exe.previous");
    if dest.try_exists()? {
        let tmp = dest.with_extension("exe.previous.part");
        fs::copy(dest, &tmp)?;
        fs::File::options().write(true).open(&tmp)?.sync_all()?;
        fs::rename(tmp, backup)?;
    }
    if cancel.load(Ordering::Acquire) {
        return Err("已取消安装".into());
    }
    fs::rename(part, dest)?;
    Ok(())
}
pub async fn install_or_update_yt_dlp(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    url_override: Option<String>,
) -> Result<MediaEngineStatus> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = state.ytdlp_install_cancel.lock().or_recover();
        if slot.is_some() {
            return Err("yt-dlp 正在下载安装中，请稍候".into());
        }
        *slot = Some(cancel.clone());
    }

    struct ClearSlot(Arc<AppState>);
    impl Drop for ClearSlot {
        fn drop(&mut self) {
            *self.0.ytdlp_install_cancel.lock().or_recover() = None;
        }
    }
    let _clear = ClearSlot(state.clone());

    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| YT_DLP_RELEASE_URL.to_owned());
    let dest = managed_yt_dlp_path(&state.data_dir);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let part = dest.with_extension("exe.part");
    let _ = fs::remove_file(&part);

    let emit_prog = |percent: f32,
                     downloaded: u64,
                     total: Option<u64>,
                     speed_bps: u64,
                     stage: &str,
                     done: bool,
                     cancelled: bool,
                     error: &str| {
        if let Some(ref emit) = emitter {
            emit(
                "workbench-tool-progress",
                json!({
                    "tool": "yt-dlp",
                    "percent": percent,
                    "downloadedBytes": downloaded,
                    "totalBytes": total,
                    "speedBytesPerSec": speed_bps,
                    "stage": stage,
                    "done": done,
                    "cancelled": cancelled,
                    "error": error,
                }),
            );
        }
    };

    emit_prog(0.0, 0, None, 0, "正在连接官方发行源...", false, false, "");

    // Use ProxyBridge::start("") so installation automatically follows Windows system proxy
    let bridge = ProxyBridgeGuard::new(ProxyBridge::start("")?);
    let proxy = reqwest::Proxy::all(bridge.local_url())?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .connect_timeout(Duration::from_secs(15))
        .user_agent("LumaBrowse/3.1")
        .build()?;

    let resp = match client.get(&url).send().await {
        Ok(r) => r,
        Err(e) => {
            let msg = format!("连接 yt-dlp 发行源失败：{e}");
            emit_prog(0.0, 0, None, 0, "失败", true, false, &msg);
            return Err(msg.into());
        }
    };
    if !resp.status().is_success() {
        let msg = format!("下载 yt-dlp 失败：HTTP {}", resp.status().as_u16());
        emit_prog(0.0, 0, None, 0, "失败", true, false, &msg);
        return Err(msg.into());
    }

    let total = resp.content_length();
    let mut file = File::create(&part)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    while let Some(chunk_res) = stream.next().await {
        if cancel.load(Ordering::Acquire) {
            drop(file);
            let _ = fs::remove_file(&part);
            emit_prog(0.0, downloaded, total, 0, "已取消", true, true, "");
            return Err("已取消 yt-dlp 安装".into());
        }
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&part);
                let msg = format!("yt-dlp 下载流中断：{e}");
                emit_prog(0.0, downloaded, total, 0, "失败", true, false, &msg);
                return Err(msg.into());
            }
        };
        file.write_all(&chunk)?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if last_emit.elapsed() >= Duration::from_millis(160) {
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let bps = (downloaded as f64 / elapsed) as u64;
            let pct = total
                .filter(|&t| t > 0)
                .map(|t| ((downloaded as f64 / t as f64) * 100.0).min(99.5) as f32)
                .unwrap_or(0.0);
            emit_prog(
                pct,
                downloaded,
                total,
                bps,
                "正在下载 yt-dlp.exe...",
                false,
                false,
                "",
            );
            last_emit = Instant::now();
        }
    }
    file.sync_all()?;
    drop(file);
    drop(bridge);

    if downloaded == 0 {
        let _ = fs::remove_file(&part);
        let msg = "下载的 yt-dlp.exe 为空文件";
        emit_prog(0.0, 0, total, 0, "失败", true, false, msg);
        return Err(msg.into());
    }

    // Atomic replace on Windows
    replace_engine(&part, &dest, &cancel)?;

    let dl_dir = state
        .workbench
        .read()
        .or_recover()
        .effective_download_dir(&state.data_dir);
    let status = detect_media_engine(&state.data_dir, &dl_dir, false);
    emit_prog(
        100.0,
        downloaded,
        Some(downloaded),
        0,
        "安装完成",
        true,
        false,
        "",
    );
    state.log_activity_with_emitter(
        emitter.as_ref(),
        "success",
        "已安装/更新视频解析引擎 yt-dlp",
        format!("版本 {}", status.version),
    );
    Ok(status)
}

pub fn cancel_yt_dlp_install(state: &AppState) -> bool {
    if let Some(ref flag) = *state.ytdlp_install_cancel.lock().or_recover() {
        flag.store(true, Ordering::Release);
        return true;
    }
    false
}

pub fn build_format_options_from_json(meta: &Value) -> Vec<MediaFormatOption> {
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
            format_spec: "bv*+ba/b".into(),
            ext: "mp4".into(),
            resolution: best_res,
            filesize_bytes: best_size.or_else(|| meta["filesize_approx"].as_u64()),
            audio_only: false,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "1080p".into(),
            label: "1080P 高清 MP4".into(),
            format_spec: "bv*[height<=1080]+ba/b[height<=1080]/b".into(),
            ext: "mp4".into(),
            resolution: "1080p".into(),
            filesize_bytes: size_1080,
            audio_only: false,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "720p".into(),
            label: "720P 流畅 MP4".into(),
            format_spec: "bv*[height<=720]+ba/b[height<=720]/b".into(),
            ext: "mp4".into(),
            resolution: "720p".into(),
            filesize_bytes: size_720,
            audio_only: false,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "audio_mp3".into(),
            label: "仅提取音频 (MP3)".into(),
            format_spec: "ba/b".into(),
            ext: "mp3".into(),
            resolution: "Audio".into(),
            filesize_bytes: audio_size,
            audio_only: true,
            with_subtitles: false,
        },
        MediaFormatOption {
            id: "best_sub".into(),
            label: "最佳画质 + 内嵌字幕".into(),
            format_spec: "bv*+ba/b".into(),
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
    let Ok(bytes) = resp.bytes().await else {
        return String::new();
    };
    if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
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
    let url_clean = url_raw.trim();
    if !valid(url_clean) {
        return Err("请输入合法的 http:// 或 https:// 媒体页面链接".into());
    }
    let (yt_dlp, _) = locate_yt_dlp(&state.data_dir)
        .ok_or("尚未安装 yt-dlp 解析引擎，请点击上方「一键安装 yt-dlp」")?;

    let (bridge, _) = start_profile_proxy_bridge(state, profile_id)?;
    let temp_cookies = create_temp_cookie_file_for_profile(state, profile_id)?;

    let mut cmd = tokio::process::Command::new(&yt_dlp);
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
    cmd.arg(url_clean)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| "解析链接超时（45 秒），请检查所选隔离环境的网络与代理线路")??;

    // Immediately drop RAII cookie file before processing output
    drop(temp_cookies);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("yt-dlp 返回非零状态")
            .trim();
        return Err(format!("链接解析失败：{detail}").into());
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
        .unwrap_or(url_clean)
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
    let format_options = build_format_options_from_json(&meta);

    let thumb_raw = meta["thumbnail"].as_str().unwrap_or("");
    let thumbnail = if !thumb_raw.is_empty() {
        fetch_thumbnail_data_uri(&bridge.local_url(), thumb_raw).await
    } else {
        String::new()
    };

    drop(bridge);

    Ok(ParsedMediaInfo {
        url: url_clean.to_owned(),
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

pub fn parse_yt_dlp_progress_line(line: &str) -> Option<YtDlpProgressSample> {
    let rest = line.trim().strip_prefix("LUMA_PROG|")?;
    let parts: Vec<&str> = rest.split('|').collect();
    if parts.len() < 6 {
        return None;
    }
    let pct_str = parts[0].trim().trim_end_matches('%').trim();
    let percent = pct_str.parse::<f32>().ok().map(|v| v.clamp(0.0, 100.0));
    let downloaded_bytes = parts[1].trim().parse::<u64>().ok();
    let total_bytes = parts[2]
        .trim()
        .parse::<u64>()
        .ok()
        .or_else(|| parts[3].trim().parse::<u64>().ok());
    let speed_raw = parts[4].trim();
    let speed_text = if speed_raw.is_empty() || speed_raw.eq_ignore_ascii_case("NA") {
        String::new()
    } else {
        speed_raw.to_owned()
    };
    let eta_raw = parts[5].trim();
    let eta_text = if eta_raw.is_empty() || eta_raw.eq_ignore_ascii_case("NA") {
        String::new()
    } else {
        eta_raw.to_owned()
    };
    Some(YtDlpProgressSample {
        percent,
        downloaded_bytes,
        total_bytes,
        speed_text,
        eta_text,
    })
}

pub fn kill_process_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill.exe");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.status();
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_yt_dlp_download<F>(
    state: &AppState,
    url: &str,
    profile_id: u32,
    format_id: &str,
    subtitles: bool,
    save_dir: &Path,
    cancel: Arc<AtomicBool>,
    child_pid_slot: Arc<AtomicU32>,
    mut on_progress: F,
) -> Result<String>
where
    F: FnMut(YtDlpProgressSample),
{
    let (yt_dlp, _) = locate_yt_dlp(&state.data_dir)
        .ok_or("尚未安装 yt-dlp 解析引擎，请先点击「一键安装 yt-dlp」")?;
    let ffmpeg = locate_ffmpeg(&state.data_dir);
    fs::create_dir_all(save_dir)?;

    let (bridge, _) = start_profile_proxy_bridge(state, profile_id)?;
    let temp_cookies = create_temp_cookie_file_for_profile(state, profile_id)?;

    let mut cmd = tokio::process::Command::new(&yt_dlp);
    cmd.args([
        "--newline",
        "--no-warnings",
        "--no-playlist",
        "--progress-template",
        "download:LUMA_PROG|%(progress._percent_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress._speed_str)s|%(progress._eta_str)s",
        "--print",
        "after_move:LUMA_OUT|%(filepath)s",
        "--proxy",
        &bridge.local_url(),
        "-P",
        &save_dir.display().to_string(),
        "-o",
        "%(title).100s [%(id)s].%(ext)s",
    ]);

    if let Some(ref ck) = temp_cookies {
        cmd.arg("--cookies").arg(ck.path());
    }
    if let Some((ref ff_path, _)) = ffmpeg
        && let Some(parent) = ff_path.parent()
    {
        cmd.arg("--ffmpeg-location").arg(parent);
    }

    match format_id {
        "1080p" => {
            cmd.args(["-f", "bv*[height<=1080]+ba/b[height<=1080]/b"]);
            if ffmpeg.is_some() {
                cmd.args(["--merge-output-format", "mp4"]);
            }
        }
        "720p" => {
            cmd.args(["-f", "bv*[height<=720]+ba/b[height<=720]/b"]);
            if ffmpeg.is_some() {
                cmd.args(["--merge-output-format", "mp4"]);
            }
        }
        "audio_mp3" => {
            cmd.args(["-f", "ba/b"]);
            if ffmpeg.is_some() {
                cmd.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
            }
        }
        "best_sub" => {
            cmd.args([
                "-f",
                "bv*+ba/b",
                "--write-subs",
                "--write-auto-subs",
                "--sub-langs",
                "zh-Hans,zh-CN,en",
            ]);
            if ffmpeg.is_some() {
                cmd.args(["--merge-output-format", "mp4", "--embed-subs"]);
            }
        }
        _ => {
            cmd.args(["-f", "bv*+ba/b"]);
            if ffmpeg.is_some() {
                cmd.args(["--merge-output-format", "mp4"]);
            }
        }
    }
    if subtitles && format_id != "best_sub" && format_id != "audio_mp3" {
        cmd.args([
            "--write-subs",
            "--write-auto-subs",
            "--sub-langs",
            "zh-Hans,zh-CN,en",
        ]);
    }

    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn()?;
    let pid = child.id().unwrap_or(0);
    child_pid_slot.store(pid, Ordering::Release);

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stderr_handle = tokio::spawn(async move {
        let mut last_err = String::new();
        if let Some(se) = stderr {
            let mut lines = BufReader::new(se).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if !l.trim().is_empty() {
                    last_err = l.trim().to_owned();
                }
            }
        }
        last_err
    });

    let mut final_output_path = String::new();
    if let Some(so) = stdout {
        let mut lines = BufReader::new(so).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if cancel.load(Ordering::Acquire) {
                kill_process_tree(pid);
                let _ = child.kill().await;
                break;
            }
            if let Some(out_p) = line.trim().strip_prefix("LUMA_OUT|") {
                final_output_path = out_p.trim().to_owned();
            } else if let Some(sample) = parse_yt_dlp_progress_line(&line) {
                on_progress(sample);
            }
        }
    }

    let status = child.wait().await?;
    child_pid_slot.store(0, Ordering::Release);
    let last_stderr = stderr_handle.await.unwrap_or_default();

    // RAII cleanup happens explicitly before return
    drop(temp_cookies);
    drop(bridge);

    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    if !status.success() {
        let msg = if last_stderr.is_empty() {
            format!("yt-dlp 下载失败（退出码 {:?}）", status.code())
        } else {
            format!("yt-dlp 下载失败：{last_stderr}")
        };
        return Err(msg.into());
    }
    Ok(final_output_path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn engine_cancel_and_failed_replace_preserve_old() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let dest = root.join("engine");
        fs::write(&dest, b"old").unwrap();
        for cancel in [true, false] {
            assert!(
                replace_engine(&root.join("missing"), &dest, &AtomicBool::new(cancel)).is_err()
            );
            assert_eq!(fs::read(&dest).unwrap(), b"old");
        }
        let _ = fs::remove_dir_all(root);
    }
    use super::*;

    #[test]
    fn parses_yt_dlp_progress_template_and_format_options() {
        let sample =
            parse_yt_dlp_progress_line("LUMA_PROG| 42.5%|10485760|24672376|NA| 5.20MiB/s|00:03")
                .expect("should parse progress line");
        assert!((sample.percent.unwrap() - 42.5).abs() < 0.01);
        assert_eq!(sample.downloaded_bytes, Some(10_485_760));
        assert_eq!(sample.total_bytes, Some(24_672_376));
        assert_eq!(sample.speed_text, "5.20MiB/s");
        assert_eq!(sample.eta_text, "00:03");

        let meta = json!({
            "title": "Sample 4K Video",
            "formats": [
                { "height": 2160, "vcodec": "vp9", "acodec": "none", "filesize": 120000000 },
                { "height": 1080, "vcodec": "avc1", "acodec": "none", "filesize": 45000000 },
                { "height": 720, "vcodec": "avc1", "acodec": "none", "filesize": 20000000 },
                { "height": null, "vcodec": "none", "acodec": "opus", "filesize": 4200000 }
            ]
        });
        let opts = build_format_options_from_json(&meta);
        assert_eq!(opts.len(), 5);
        assert_eq!(opts[0].id, "best");
        assert_eq!(opts[0].resolution, "4K / 2160p");
        assert_eq!(opts[0].filesize_bytes, Some(120_000_000));
        assert_eq!(opts[3].id, "audio_mp3");
        assert!(opts[3].audio_only);
        assert_eq!(opts[4].id, "best_sub");
        assert!(opts[4].with_subtitles);
    }
}
