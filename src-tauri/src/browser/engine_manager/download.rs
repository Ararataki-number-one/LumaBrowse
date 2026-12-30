use super::catalog::build_http_client;
use super::install::install_from_zip_inner;
use super::store::{Staging, check_id, expected_executables};
use super::types::{CatalogKernel, DownloadProgress, InstalledKernel};
use crate::core::model::normalize_runtime;
use crate::core::vault::Result;
use crate::extensions::hub::{MAX_ZIP_BYTES, managed_base};
use futures_util::StreamExt;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::{fs::File, io::AsyncWriteExt};

struct CancelVerifier(Option<Arc<AtomicBool>>);
impl Drop for CancelVerifier {
    fn drop(&mut self) {
        if let Some(flag) = &self.0 {
            flag.store(true, Ordering::Release);
        }
    }
}

/// Async streaming download via pure-Rust `reqwest` with real-time speed/ETA and instant cancellation.
pub async fn install_from_url_async<F>(
    root: &Path,
    item: &CatalogKernel,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<InstalledKernel>
where
    F: FnMut(DownloadProgress) + Send,
{
    install_from_url_inner(root, item, cancel, false, on_progress).await
}

/// Atomically downloads and replaces (or installs) a kernel in-place for kernel repair or upgrade.
pub async fn replace_or_install_from_url_async<F>(
    root: &Path,
    item: &CatalogKernel,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<InstalledKernel>
where
    F: FnMut(DownloadProgress) + Send,
{
    install_from_url_inner(root, item, cancel, true, on_progress).await
}

async fn install_from_url_inner<F>(
    root: &Path,
    item: &CatalogKernel,
    cancel: Arc<AtomicBool>,
    replace_existing: bool,
    mut on_progress: F,
) -> Result<InstalledKernel>
where
    F: FnMut(DownloadProgress) + Send,
{
    check_id(&item.id)?;
    let family = normalize_runtime(&item.family);
    expected_executables(&family)?;
    let parsed = url::Url::parse(&item.url)?;
    let local = matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || (parsed.scheme() != "https" && !(parsed.scheme() == "http" && local))
    {
        return Err("内核下载需要 HTTPS 地址".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err("下载已取消".into());
    }

    on_progress(DownloadProgress {
        percent: 2,
        stage: "连接下载源",
        downloaded_bytes: 0,
        total_bytes: None,
        speed_bytes_per_sec: 0,
        eta_seconds: None,
    });
    let client = build_http_client(1800, 20, local)?;
    let resp = tokio::select! {
        r = tokio::time::timeout(Duration::from_secs(30),client.get(parsed).send()) =>
            r.map_err(|_|"内核下载响应超时")?.and_then(reqwest::Response::error_for_status)
                .map_err(reqwest::Error::without_url)?,
        _ = wait_cancelled(&cancel) => return Err("下载已取消".into()),
    };
    let total = resp.content_length();
    if total.is_some_and(|n| n > MAX_ZIP_BYTES) {
        return Err("内核压缩包体积超限".into());
    }

    let base = managed_base(root, "engines")?;
    let temp = Staging::new(&base)?;
    let part_path = temp.0.join("package.zip.part");
    let zip_path = temp.0.join("package.zip");
    let mut out =
        tokio::io::BufWriter::with_capacity(128 * 1024, File::create_new(&part_path).await?);
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_pct = 2u8;
    let started = Instant::now();
    let mut last_emit = Instant::now();

    loop {
        let next_chunk = tokio::select! {
            c = tokio::time::timeout(Duration::from_secs(30),stream.next()) =>
                c.map_err(|_|"内核下载长时间未收到数据")?,
            _ = wait_cancelled(&cancel) => {
                drop(out);
                let _ = fs::remove_file(&part_path);
                return Err("下载已取消".into());
            }
        };
        let Some(chunk) = next_chunk else {
            break;
        };
        if cancel.load(Ordering::Acquire) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err("下载已取消".into());
        }
        let bytes = chunk.map_err(reqwest::Error::without_url)?;
        downloaded = downloaded
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= total.unwrap_or(MAX_ZIP_BYTES))
            .ok_or("内核下载超出声明或安全上限")?;
        out.write_all(&bytes).await?;

        let pct = match total {
            Some(t) if t > 0 => (5 + ((downloaded.saturating_mul(48)) / t).min(48)) as u8,
            _ => 25,
        };
        if pct > last_pct || last_emit.elapsed() >= Duration::from_millis(220) {
            last_pct = last_pct.max(pct);
            last_emit = Instant::now();
            let elapsed_secs = started.elapsed().as_secs_f64().max(0.05);
            let speed = (downloaded as f64 / elapsed_secs) as u64;
            let eta = total.and_then(|t| t.saturating_sub(downloaded).checked_div(speed));
            on_progress(DownloadProgress {
                percent: last_pct,
                stage: "正在下载内核",
                downloaded_bytes: downloaded,
                total_bytes: total,
                speed_bytes_per_sec: speed,
                eta_seconds: eta,
            });
        }
    }
    if total.is_some_and(|n| n != downloaded) {
        return Err("内核下载未完成".into());
    }
    out.flush().await?;
    drop(out);
    if cancel.load(Ordering::Acquire) {
        let _ = fs::remove_file(&part_path);
        return Err("下载已取消".into());
    }
    fs::rename(&part_path, &zip_path)?;

    let root_owned = root.to_path_buf();
    let item_owned = item.clone();
    let zip_owned = zip_path.clone();
    on_progress(DownloadProgress {
        percent: 55,
        stage: "校验与解压",
        downloaded_bytes: downloaded,
        total_bytes: total,
        speed_bytes_per_sec: 0,
        eta_seconds: None,
    });

    // Run CPU-bound SHA-256 + unzip on blocking pool
    let mut guard = CancelVerifier(Some(cancel.clone()));
    let result = tokio::task::spawn_blocking(move || {
        let _owned = temp;
        install_from_zip_inner(
            &root_owned,
            &item_owned.family,
            &item_owned.id,
            &item_owned.name,
            &item_owned.version,
            &zip_owned,
            &item_owned.sha256,
            replace_existing,
            &cancel,
            |_, _| {},
        )
    })
    .await;
    guard.0 = None;
    let installed = result.map_err(|_| "内核安装任务中断")??;

    // The blocking worker released its staging files before returning.
    on_progress(DownloadProgress {
        percent: 100,
        stage: "安装完成",
        downloaded_bytes: downloaded,
        total_bytes: total,
        speed_bytes_per_sec: 0,
        eta_seconds: Some(0),
    });
    Ok(installed)
}

async fn wait_cancelled(flag: &AtomicBool) {
    while !flag.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}
