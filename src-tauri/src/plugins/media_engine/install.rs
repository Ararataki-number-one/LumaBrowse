//! Install the managed executable, preserve the previous copy and report progress.

use super::discovery::detect_media_engine;
use super::release;
use super::types::MediaEngineStatus;
use crate::core::{RecoverLock, context::AppState, vault::Result};
use crate::network::proxy_bridge::ProxyBridge;
use crate::plugins::ProxyBridgeGuard;
use crate::plugins::transfer_control::cancelled;
use crate::sync::emitter::SyncEventEmitter;
use futures_util::StreamExt;
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

struct Stage(PathBuf);
impl Stage {
    fn create(dest: &Path) -> Result<(Self, File)> {
        use std::os::windows::fs::OpenOptionsExt;
        let path = dest.with_extension(format!("{}.part", uuid::Uuid::new_v4()));
        let file = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&path)?;
        Ok((Self(path), file))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) fn replace_engine(part: &Path, dest: &Path, cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err("已取消安装".into());
    }
    let backup = dest.with_extension("exe.previous");
    crate::core::paths::plain_or_absent(dest)?;
    crate::core::paths::plain_or_absent(&backup)?;
    if dest.try_exists()? {
        let (tmp, mut out) = Stage::create(&backup)?;
        let old = File::open(dest)?;
        let mut limited = std::io::Read::take(old, release::MAX_EXECUTABLE + 1);
        if std::io::copy(&mut limited, &mut out)? > release::MAX_EXECUTABLE {
            return Err("原工具体积超过备份上限".into());
        }
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp.0, backup)?;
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

    release::validate_url(url_override.as_deref())?;
    let dest = crate::core::paths::managed(&state.data_dir, Path::new("tools/yt-dlp/yt-dlp.exe"))?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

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

    let transfer = async {
        let bridge = ProxyBridgeGuard::new(ProxyBridge::start("")?);
        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(bridge.local_url())?)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(45))
            .user_agent("LumaBrowse/3.1")
            .build()?;
        let expected = release::expected_hash(&client).await?;
        let resp = release::download(&client, release::FILE).await?;
        let total = resp.content_length();
        if total.is_some_and(|len| len == 0 || len > release::MAX_EXECUTABLE) {
            return Err("yt-dlp 发行包长度无效".into());
        }
        let (stage, mut file) = Stage::create(&dest)?;
        let mut stream = resp.bytes_stream();
        let mut downloaded = 0u64;
        let started = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| e.without_url())?;
            downloaded = downloaded
                .checked_add(chunk.len() as u64)
                .ok_or("yt-dlp 文件长度异常")?;
            if downloaded > release::MAX_EXECUTABLE || total.is_some_and(|n| downloaded > n) {
                return Err("yt-dlp 文件长度异常".into());
            }
            file.write_all(&chunk)?;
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
        drop(bridge);
        tokio::task::spawn_blocking(move || -> Result<(Stage, u64)> {
            // Keep the unique staging file alive until the blocking verifier
            // finishes, even if the caller loses interest in the response.
            let mut handle = file;
            handle.sync_all()?;
            release::verify(&mut handle, &expected, downloaded, total)?;
            drop(handle);
            Ok((stage, downloaded))
        })
        .await?
    };
    let received: Result<(Stage, u64)> = tokio::select! {
        biased;
        _ = cancelled(&cancel) => Err("已取消 yt-dlp 安装".into()),
        result = tokio::time::timeout(Duration::from_secs(300),transfer) => match result {
            Ok(result)=>result,
            Err(_)=>Err("下载 yt-dlp 超时".into())
        }
    };
    let committed = received.and_then(|(stage, len)| {
        replace_engine(&stage.0, &dest, &cancel)?;
        Ok(len)
    });
    let downloaded = match committed {
        Ok(bytes) => bytes,
        Err(error) => {
            let stopped = cancel.load(Ordering::Acquire);
            emit_prog(
                0.0,
                0,
                None,
                0,
                if stopped { "已取消" } else { "失败" },
                true,
                stopped,
                &error.to_string(),
            );
            return Err(error);
        }
    };

    let dl_dir = state
        .workbench
        .read()
        .or_recover()
        .effective_download_dir(&state.data_dir);
    let data_dir = state.data_dir.clone();
    let status =
        tokio::task::spawn_blocking(move || detect_media_engine(&data_dir, &dl_dir, false)).await?;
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
