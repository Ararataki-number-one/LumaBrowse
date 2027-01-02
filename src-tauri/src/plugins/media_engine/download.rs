//! Run a media download and interpret the progress and output records.

use super::discovery::{format_spec, locate_ffmpeg, locate_yt_dlp, media_command};
use super::types::{CREATE_NO_WINDOW, YtDlpProgressSample};
use crate::core::{context::AppState, vault::Result};
use crate::plugins::{
    create_temp_cookie_file_for_profile, start_profile_proxy_bridge,
    transfer_control::{cancelled, kill_process_tree},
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
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

const MAX_LINE: usize = 64 * 1024;

// Read progress and diagnostics concurrently without unbounded lines or
// detached drain tasks that can outlive the download future.
async fn drain_lines(
    reader: impl AsyncRead + Unpin,
    activity: &tokio::sync::Notify,
    mut consume: impl FnMut(&str),
) -> std::io::Result<()> {
    let mut reader = BufReader::new(reader);
    let mut pending = Vec::<u8>::new();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            if !pending.is_empty() {
                consume(String::from_utf8_lossy(&pending).trim())
            }
            return Ok(());
        }
        activity.notify_one();
        let end = chunk.iter().position(|&b| matches!(b, b'\r' | b'\n'));
        let len = end.unwrap_or(chunk.len());
        if len > MAX_LINE.saturating_sub(pending.len()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "媒体工具输出行过长",
            ));
        }
        pending.extend_from_slice(&chunk[..len]);
        if end.is_some() {
            consume(String::from_utf8_lossy(&pending).trim());
            pending.clear();
        }
        reader.consume(len + usize::from(end.is_some()));
    }
}

fn checked_output(root: &Path, reported: &str) -> Result<String> {
    let reported = Path::new(reported);
    if reported.as_os_str().is_empty() {
        return Err("工具未返回下载文件".into());
    }
    let file = if reported.is_absolute() {
        reported.to_path_buf()
    } else {
        root.join(reported)
    };
    crate::extensions::hub::reject_link(&file)?;
    if !file.is_file() || !fs::canonicalize(&file)?.starts_with(fs::canonicalize(root)?) {
        return Err("下载文件超出保存目录".into());
    }
    Ok(file.display().to_string())
}

pub fn parse_yt_dlp_progress_line(line: &str) -> Option<YtDlpProgressSample> {
    if line.len() > MAX_LINE {
        return None;
    }
    let rest = line.trim().strip_prefix("LUMA_PROG|")?;
    let parts: Vec<&str> = rest.split('|').take(6).collect();
    if parts.len() < 6 {
        return None;
    }
    let pct_str = parts[0].trim().trim_end_matches('%').trim();
    let percent = pct_str
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|v| v.clamp(0.0, 100.0));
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

    let mut cmd = media_command(&yt_dlp);
    cmd.args([
        "--no-simulate",
        "--progress",
        "--print",
        "before_dl:LUMA_FILENAME|%(filename)s",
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

    cmd.args(["-f", format_spec(format_id, ffmpeg.is_some())]);
    if ffmpeg.is_some() {
        if format_id == "audio_mp3" {
            cmd.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
        } else {
            cmd.args(["--merge-output-format", "mp4"]);
            if format_id == "best_sub" {
                cmd.arg("--embed-subs");
            }
        }
    }
    if (subtitles || format_id == "best_sub") && format_id != "audio_mp3" {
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

    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    let mut child = cmd.kill_on_drop(true).spawn()?;
    let pid = child.id().unwrap_or(0);
    child_pid_slot.store(pid, Ordering::Release);

    struct ResetPid(Arc<AtomicU32>);
    impl Drop for ResetPid {
        fn drop(&mut self) {
            self.0.store(0, Ordering::Release);
        }
    }
    let _reset = ResetPid(child_pid_slot);
    let stdout = child.stdout.take().ok_or("媒体工具未连接标准输出")?;
    let stderr = child.stderr.take().ok_or("媒体工具未连接错误输出")?;
    let mut outputs = Outputs::default();
    let activity = tokio::sync::Notify::new();
    let result: Result<std::process::ExitStatus> = {
        let stdout = drain_lines(stdout, &activity, |line| {
            outputs.record(save_dir, line);
            if let Some(sample) = parse_yt_dlp_progress_line(line) {
                on_progress(sample);
            }
        });
        let stderr = drain_lines(stderr, &activity, |_| {});
        let idle = async {
            while tokio::time::timeout(std::time::Duration::from_secs(1800), activity.notified())
                .await
                .is_ok()
            {}
        };
        tokio::select! {
            biased;
            _=cancelled(&cancel)=>Err("CANCELLED".into()),
            _=idle=>Err("媒体下载长时间未响应".into()),
            done=async {tokio::try_join!(child.wait(),stdout,stderr)}=>done.map(|(status,_,_)|status).map_err(Into::into),
        }
    };
    let status = match result {
        Ok(status) => status,
        Err(error) => {
            if matches!(child.try_wait(), Ok(None)) {
                kill_process_tree(pid);
                let _ = child.kill().await;
            }
            return Err(error);
        }
    };

    // RAII cleanup happens explicitly before return
    drop(temp_cookies);
    drop(bridge);

    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    if !status.success() {
        return Err(format!(
            "yt-dlp 下载失败（退出码 {:?}），请检查网络、登录状态和所选格式",
            status.code()
        )
        .into());
    }
    outputs.finish(save_dir)
}

#[derive(Default)]
struct Outputs {
    moved: Option<String>,
    filename: Option<String>,
}
impl Outputs {
    fn record(&mut self, root: &Path, line: &str) {
        if let Some(path) = line.strip_prefix("LUMA_OUT|") {
            if let Ok(file) = checked_output(root, path) {
                self.moved = Some(file);
            }
        } else if let Some(path) = line.strip_prefix("LUMA_FILENAME|") {
            // before_dl can precede file creation. Validate again once yt-dlp exits.
            self.filename = Some(path.to_owned());
        }
    }
    fn finish(self, root: &Path) -> Result<String> {
        self.moved
            .into_iter()
            .chain(self.filename)
            .find_map(|p| checked_output(root, &p).ok())
            .ok_or_else(|| "工具未返回保存目录内的下载文件".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn media_lines_are_bounded_and_finite() -> Result<()> {
        let activity = tokio::sync::Notify::new();
        let mut lines = Vec::new();
        drain_lines(&b"first\rsecond\nlast"[..], &activity, |s| {
            lines.push(s.to_string())
        })
        .await?;
        assert_eq!(lines, ["first", "second", "last"]);
        let oversized = vec![b'x'; MAX_LINE + 1];
        assert!(
            drain_lines(&oversized[..], &activity, |_| {})
                .await
                .is_err()
        );
        assert_eq!(
            parse_yt_dlp_progress_line("LUMA_PROG|NaN|0|10|10|NA|NA")
                .ok_or("missing")?
                .percent,
            None
        );
        Ok(())
    }

    #[test]
    fn only_report_files_inside_the_configured_download_folder() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let dest = root.join("saved");
        fs::create_dir_all(&dest)?;
        fs::write(root.join("outside.bin"), b"no")?;
        fs::write(dest.join("ok.bin"), b"yes")?;
        assert!(checked_output(&dest, "ok.bin").is_ok());
        for raw in ["", "../outside.bin", "missing.bin"] {
            assert!(checked_output(&dest, raw).is_err())
        }
        fs::write(dest.join("中文.mp4"), b"ok")?;
        for (lines, want) in [
            (vec!["LUMA_FILENAME|中文.mp4", "LUMA_OUT|"], "中文.mp4"),
            (
                vec![
                    "LUMA_FILENAME|ok.bin",
                    "LUMA_OUT|ok.bin",
                    "LUMA_OUT|中文.mp4",
                    "LUMA_OUT|../outside.bin",
                    "LUMA_OUT|missing",
                ],
                "中文.mp4",
            ),
        ] {
            let mut outputs = Outputs::default();
            for line in lines {
                outputs.record(&dest, line);
            }
            assert_eq!(Path::new(&outputs.finish(&dest)?), dest.join(want));
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
