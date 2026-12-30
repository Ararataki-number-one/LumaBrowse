//! Download into an operation-owned staging directory. No temporary path is
//! shared with a subsequent attempt, even if a blocking verifier is still exiting.
use super::{
    archive::{extract_checked, verify_checked},
    cleanup::ScratchDir,
    integrity::sha256_checked,
    manifest::validate_manifest,
    transport::{build_updater_http_client, get_following_whitelisted_redirects},
    types::{MAX_ZIP_EXTRACTED_BYTES, UpdateDownloadProgress, UpdateManifest},
};
use crate::core::{paths::managed, vault::Result};
use futures_util::StreamExt;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

struct CancelOnDrop(Option<Arc<AtomicBool>>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(flag) = &self.0 {
            flag.store(true, Ordering::Release);
        }
    }
}

async fn cancelled(flag: &AtomicBool) {
    while !flag.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub(super) struct VerifiedPackage {
    _scratch: ScratchDir,
    unpacked: PathBuf,
    destination: PathBuf,
    relative: PathBuf,
    digest: String,
    bytes: u64,
}

impl VerifiedPackage {
    /// Publication is synchronous and happens only after the final cancel gate.
    pub(super) fn publish(self) -> Result<(PathBuf, String, u64)> {
        fs::rename(&self.unpacked, &self.destination)?;
        let root = if self.relative.as_os_str().is_empty() {
            self.destination
        } else {
            self.destination.join(self.relative)
        };
        Ok((root, self.digest, self.bytes))
    }
}

pub async fn download_and_verify_update<F>(
    data_dir: &Path,
    manifest: &UpdateManifest,
    allow_test_loopback: bool,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(UpdateDownloadProgress),
{
    let verified = download_for_staging(
        data_dir,
        manifest,
        allow_test_loopback,
        cancel.clone(),
        on_progress,
    )
    .await?;
    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    verified.publish().map(|(path, _, _)| path)
}

pub(super) async fn download_for_staging<F>(
    data_dir: &Path,
    manifest: &UpdateManifest,
    allow_test_loopback: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<VerifiedPackage>
where
    F: FnMut(UpdateDownloadProgress),
{
    let manifest = validate_manifest(manifest.clone(), allow_test_loopback)?;
    let staging_root = managed(data_dir, Path::new("updates/staging"))?;
    let name = format!("extracted-{}", manifest.version);
    let (scratch, temp, destination) = tokio::task::spawn_blocking(move || -> Result<_> {
        fs::create_dir_all(&staging_root)?;
        let destination = managed(&staging_root, Path::new(&name))?;
        if destination.try_exists()? {
            fs::remove_dir_all(&destination)?;
        }
        let temp = staging_root.join(format!(".download-{}", uuid::Uuid::new_v4().simple()));
        Ok((ScratchDir::create(&temp)?, temp, destination))
    })
    .await??;
    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }

    let zip = temp.join("package.zip.part");
    let (client, bridge) = build_updater_http_client(15, Some(900))?;
    let resp = tokio::select! {
        biased;
        _ = cancelled(&cancel) => return Err("CANCELLED".into()),
        response = get_following_whitelisted_redirects(&client, &manifest.download_url, allow_test_loopback, None) => response?,
    };
    let expected_len = (manifest.size_bytes > 0).then_some(manifest.size_bytes);
    let total_bytes = resp.content_length().or(expected_len);
    if total_bytes.is_some_and(|size| size > MAX_ZIP_EXTRACTED_BYTES)
        || expected_len.is_some_and(|size| Some(size) != total_bytes)
    {
        return Err("下载包尺寸与清单不符或超过安全上限".into());
    }

    let file = tokio::fs::File::create_new(&zip).await?;
    let mut out = tokio::io::BufWriter::with_capacity(128 * 1024, file);
    let mut downloaded = 0u64;
    let started = Instant::now();
    let mut last_emit = None;
    let mut stream = resp.bytes_stream();
    loop {
        let next = tokio::select! {
            biased;
            _ = cancelled(&cancel) => return Err("CANCELLED".into()),
            next = tokio::time::timeout(Duration::from_secs(30), stream.next()) =>
                next.map_err(|_| "更新下载长时间未收到数据")?,
        };
        let Some(chunk) = next else { break };
        let data = chunk.map_err(reqwest::Error::without_url)?;
        downloaded = downloaded
            .checked_add(data.len() as u64)
            .filter(|&n| n <= total_bytes.unwrap_or(MAX_ZIP_EXTRACTED_BYTES))
            .ok_or("实际下载量超出声明或安全上限")?;
        out.write_all(&data).await?;
        if last_emit.is_none_or(|at: Instant| at.elapsed() >= Duration::from_millis(120)) {
            let speed = (downloaded as f64 / started.elapsed().as_secs_f64().max(0.05)) as u64;
            let percent = total_bytes
                .filter(|&n| n > 0)
                .map(|n| (downloaded * 95 / n).min(95) as u8)
                .unwrap_or(0);
            on_progress(UpdateDownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bytes_per_sec: speed,
                percent,
                stage: "downloading".to_owned(),
            });
            last_emit = Some(Instant::now());
        }
    }
    drop(stream);
    drop(client);
    drop(bridge);
    if downloaded == 0 || total_bytes.is_some_and(|n| n != downloaded) {
        return Err("更新包未完整下载".into());
    }
    out.flush().await?;
    drop(out);
    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    on_progress(UpdateDownloadProgress {
        downloaded_bytes: downloaded,
        total_bytes: Some(downloaded),
        speed_bytes_per_sec: 0,
        percent: 96,
        stage: "verifying".to_owned(),
    });

    // Move scratch ownership into the worker. Dropping the parent future must
    // never remove a directory while that worker is still using its files.
    let mut cancel_on_drop = CancelOnDrop(Some(cancel.clone()));
    let result = tokio::task::spawn_blocking(move || -> Result<VerifiedPackage> {
        if !sha256_checked(&zip, &cancel)?.eq_ignore_ascii_case(&manifest.sha256) {
            return Err("安装包整包 SHA-256 校验不匹配，已自动删除异常文件".into());
        }
        let unpacked = temp.join("unpacked");
        extract_checked(&zip, &unpacked, &cancel)?;
        let (package, digest) = verify_checked(&unpacked, &cancel)?;
        let relative = package.strip_prefix(&unpacked)?.to_path_buf();
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        Ok(VerifiedPackage {
            _scratch: scratch,
            unpacked,
            destination,
            relative,
            digest,
            bytes: downloaded,
        })
    })
    .await;
    cancel_on_drop.0 = None;
    result?
}
