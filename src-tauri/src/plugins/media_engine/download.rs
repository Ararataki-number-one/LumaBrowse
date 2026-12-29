//! Run a media download and interpret the progress and output records.

use super::discovery::{locate_ffmpeg, locate_yt_dlp};
use super::types::{CREATE_NO_WINDOW, YtDlpProgressSample};
use crate::core::{context::AppState, vault::Result};
use crate::plugins::{
    create_temp_cookie_file_for_profile, start_profile_proxy_bridge,
    transfer_control::kill_process_tree,
};
use std::{
    fs,
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};
use tokio::io::{AsyncBufReadExt, BufReader};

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
