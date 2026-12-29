//! Install the managed executable, preserve the previous copy and report progress.

use super::discovery::{detect_media_engine, managed_yt_dlp_path};
use super::types::MediaEngineStatus;
use crate::core::{RecoverLock, context::AppState, vault::Result};
use crate::network::proxy_bridge::ProxyBridge;
use crate::plugins::ProxyBridgeGuard;
use crate::sync::emitter::SyncEventEmitter;
use futures_util::StreamExt;
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const YT_DLP_RELEASE_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";

pub(super) fn replace_engine(part: &Path, dest: &Path, cancel: &AtomicBool) -> Result<()> {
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
