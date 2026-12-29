use super::archive::extract_update_zip_safe;
use super::archive::locate_and_verify_extracted_package;
use super::integrity::sha256_file;
use super::transport::build_updater_http_client;
use super::transport::get_following_whitelisted_redirects;
use super::types::MAX_ZIP_EXTRACTED_BYTES;
use super::types::UpdateDownloadProgress;
use super::types::UpdateManifest;
use crate::core::model::now;
use crate::core::vault::Result;
use crate::extensions::hub::safe_component;
use futures_util::StreamExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

pub(super) fn sanitize_version_for_path(version: &str) -> String {
    let cleaned: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(48)
        .collect();
    if cleaned.is_empty() || !safe_component(&cleaned) {
        format!("update-{}", now())
    } else {
        cleaned
    }
}

/// Streams the update ZIP, checks cancellation, verifies whole-ZIP SHA-256, safely extracts,
/// and verifies every file inside `SHA256SUMS.txt`. Cleans up all temporary files on failure/cancel.
pub async fn download_and_verify_update<F>(
    data_dir: &Path,
    manifest: &UpdateManifest,
    allow_test_loopback: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(UpdateDownloadProgress),
{
    use tokio::io::AsyncWriteExt;
    let staging_root = crate::core::paths::managed(data_dir, Path::new("updates/staging"))?;
    tokio::fs::create_dir_all(&staging_root).await?;

    let safe_ver = sanitize_version_for_path(&manifest.version);
    let part_path = staging_root.join(format!("{safe_ver}.zip.part"));
    let zip_path = staging_root.join(format!("{safe_ver}.zip"));
    let extract_dir = staging_root.join(format!("extracted-{safe_ver}"));

    let cleanup = || async {
        let _ = tokio::fs::remove_file(&part_path).await;
        let _ = tokio::fs::remove_file(&zip_path).await;
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    };
    cleanup().await;

    let (client, _bridge) = build_updater_http_client(15, None)?;
    let resp = match get_following_whitelisted_redirects(
        &client,
        &manifest.download_url,
        allow_test_loopback,
        None,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            cleanup().await;
            return Err(e);
        }
    };

    let total_bytes = resp
        .content_length()
        .or((manifest.size_bytes > 0).then_some(manifest.size_bytes));
    let mut out_file = match tokio::fs::File::create_new(&part_path).await {
        Ok(f) => tokio::io::BufWriter::with_capacity(128 * 1024, f),
        Err(e) => {
            cleanup().await;
            return Err(e.into());
        }
    };

    let mut downloaded: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        if cancel.load(Ordering::Acquire) {
            drop(out_file);
            cleanup().await;
            return Err("CANCELLED".into());
        }
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(out_file);
                cleanup().await;
                return Err(format!("下载中断：{}", e.without_url()).into());
            }
        };
        if let Err(e) = out_file.write_all(&chunk).await {
            drop(out_file);
            cleanup().await;
            return Err(e.into());
        }
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_ZIP_EXTRACTED_BYTES {
            drop(out_file);
            cleanup().await;
            return Err("下载体积超过 256 MiB 安全上限，已中止".into());
        }

        if last_emit.elapsed() >= Duration::from_millis(120) {
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let speed = (downloaded as f64 / elapsed) as u64;
            let pct = total_bytes
                .filter(|&t| t > 0)
                .map(|t| ((downloaded.saturating_mul(95)) / t).min(95) as u8)
                .unwrap_or(0);
            on_progress(UpdateDownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bytes_per_sec: speed,
                percent: pct,
                stage: "downloading".to_owned(),
            });
            last_emit = Instant::now();
        }
    }

    if cancel.load(Ordering::Acquire) {
        drop(out_file);
        cleanup().await;
        return Err("CANCELLED".into());
    }
    if let Err(e) = out_file.flush().await {
        drop(out_file);
        cleanup().await;
        return Err(e.into());
    }
    drop(out_file);

    if let Err(e) = tokio::fs::rename(&part_path, &zip_path).await {
        cleanup().await;
        return Err(e.into());
    }

    // Verification Stage 1: Whole ZIP SHA-256
    on_progress(UpdateDownloadProgress {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
        speed_bytes_per_sec: 0,
        percent: 96,
        stage: "verifying".to_owned(),
    });

    let zip = zip_path.clone();
    let dir = extract_dir.clone();
    let expected = manifest.sha256.clone();
    let verification = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        if !sha256_file(&zip)?.eq_ignore_ascii_case(&expected) {
            return Err("安装包整包 SHA-256 校验不匹配，已自动删除异常文件".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        extract_update_zip_safe(&zip, &dir)?;
        let package = locate_and_verify_extracted_package(&dir)?;
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        Ok(package)
    })
    .await;
    match verification {
        Ok(Ok(package)) => {
            let _ = tokio::fs::remove_file(&zip_path).await;
            Ok(package)
        }
        Ok(Err(e)) => {
            cleanup().await;
            Err(e)
        }
        Err(e) => {
            cleanup().await;
            Err(e.into())
        }
    }
}
