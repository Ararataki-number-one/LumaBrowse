//! Client-side resumable downloads, cancellation and digest checks.

use super::files::{
    TransferKey, digest_handle, guess_mime, publish_part, sanitize_received_filename,
    verify_on_worker,
};
use super::protocol::{
    BLOB_CHUNK_BYTES, BLOB_IO_TIMEOUT, BlobPullRequest, BlobPullResponse, read_response,
};
use crate::extensions::hub::reject_link;
use crate::sync::node::{ALPN_BLOB, SyncResult, write_json_frame};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, RecvStream},
};
use std::{
    fs::{self, OpenOptions},
    io::{Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const BLOB_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

async fn open_stream(
    conn: &Connection,
    ticket_id: &str,
    offset: u64,
) -> SyncResult<(RecvStream, BlobPullResponse)> {
    let (mut send, mut recv) = tokio::time::timeout(BLOB_IO_TIMEOUT, conn.open_bi()).await??;
    write_json_frame(
        &mut send,
        &BlobPullRequest {
            ticket_id: ticket_id.to_owned(),
            offset,
        },
    )
    .await?;
    send.finish()?;
    let response = read_response(&mut recv).await?;
    Ok((recv, response))
}

fn open_part(path: &Path, offset: u64) -> SyncResult<fs::File> {
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(offset == 0)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() != offset {
        return Err("blob part type or length changed during request".into());
    }
    file.seek(SeekFrom::Start(offset))?;
    Ok(file)
}

/// Real-time streaming progress sample emitted by [`pull_blob_from_peer`].
#[derive(Debug, Clone, Copy)]
pub struct BlobPullProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub percent: f32,
}

/// Final verified result returned by [`pull_blob_from_peer`].
#[derive(Debug, Clone)]
pub struct BlobPullResult {
    pub saved_path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub mime: String,
    pub resumed_from_offset: u64,
}

/// Resumable client helper that pulls a ticketed file from a trusted peer over `/lumapocket/blob/1`.
///
/// - Resumes automatically from `a private, task-bound part file` if it already exists.
/// - Resets offset to `0` automatically if existing `.luma.part` exceeds server `sizeBytes`.
/// - Verifies full-file SHA-256 against `expected_sha256` (if provided) and the server header;
///   deletes `.luma.part` on hash mismatch or cancellation.
/// - Atomically renames `.luma.part` to a deduplicated destination file on success.
#[allow(clippy::too_many_arguments)]
pub async fn pull_blob_from_peer<F>(
    endpoint: &Endpoint,
    peer_addr: EndpointAddr,
    ticket_id: &str,
    dest_dir: &Path,
    file_name_hint: &str,
    expected_sha256: Option<&str>,
    cancel: Option<Arc<AtomicBool>>,
    on_progress: F,
) -> SyncResult<BlobPullResult>
where
    F: FnMut(BlobPullProgress),
{
    pull_blob_task(
        endpoint,
        peer_addr,
        ticket_id,
        dest_dir,
        file_name_hint,
        expected_sha256,
        None,
        cancel,
        ticket_id,
        on_progress,
    )
    .await
}
#[allow(clippy::too_many_arguments)]
pub(in crate::sync) async fn pull_blob_task<F>(
    endpoint: &Endpoint,
    peer_addr: EndpointAddr,
    ticket_id: &str,
    dest_dir: &Path,
    file_name_hint: &str,
    expected_sha256: Option<&str>,
    expected_size: Option<u64>,
    cancel: Option<Arc<AtomicBool>>,
    task_id: &str,
    mut on_progress: F,
) -> SyncResult<BlobPullResult>
where
    F: FnMut(BlobPullProgress),
{
    fs::create_dir_all(dest_dir)?;
    reject_link(dest_dir)?;

    let clean_name = sanitize_received_filename(file_name_hint);
    let part_path =
        TransferKey::new(peer_addr.id, &clean_name, expected_sha256, task_id).part(dest_dir);
    crate::core::paths::plain_or_absent(&part_path)?;
    let mut offset = match fs::symlink_metadata(&part_path) {
        Ok(meta) if meta.is_file() => meta.len(),
        Ok(_) => return Err("blob part is not a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e.into()),
    };

    let stopped = async {
        if let Some(signal) = &cancel {
            crate::plugins::transfer_control::cancelled(signal).await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::pin!(stopped);
    let conn = tokio::select! {
        biased;
        _ = &mut stopped => {
            let _ = fs::remove_file(&part_path);
            return Err("CANCELLED".into());
        }
        conn = tokio::time::timeout(BLOB_CONNECT_TIMEOUT, endpoint.connect(peer_addr, ALPN_BLOB)) =>
            conn.map_err(|_| "connecting to peer /lumapocket/blob/1 timed out")??,
    };

    let expected_norm = expected_sha256
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    for attempt in 0..2 {
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::Acquire)) {
            let _ = fs::remove_file(&part_path);
            conn.close(0u32.into(), b"cancelled");
            return Err("CANCELLED".into());
        }

        let (mut recv, resp) = tokio::select! {
            biased;
            _ = &mut stopped => {
                let _ = fs::remove_file(&part_path);
                conn.close(0u32.into(), b"cancelled");
                return Err("CANCELLED".into());
            }
            response = open_stream(&conn, ticket_id, offset) => response?,
        };
        if !resp.ok {
            let code = resp.code.as_deref().unwrap_or("blob_error");
            if attempt == 0
                && offset > 0
                && (code == "invalid_offset" || resp.size_bytes.is_some_and(|sz| offset > sz))
            {
                let _ = fs::remove_file(&part_path);
                offset = 0;
                continue;
            }
            let msg = resp
                .message
                .unwrap_or_else(|| "peer rejected blob request".to_owned());
            conn.close(0u32.into(), b"blob rejected");
            return Err(format!("blob pull rejected ({code}): {msg}").into());
        }

        let server_size = resp.size_bytes.ok_or("blob reply missing sizeBytes")?;
        if expected_size.is_some_and(|size| size != server_size) {
            conn.close(0u32.into(), b"unexpected size");
            return Err("blob sizeBytes does not match the offered file".into());
        }
        if offset > server_size {
            if attempt == 0 {
                let _ = fs::remove_file(&part_path);
                offset = 0;
                continue;
            }
            conn.close(0u32.into(), b"invalid size");
            return Err("blob offset exceeds server sizeBytes".into());
        }

        let server_offset = resp.offset.unwrap_or(0);
        if server_offset != offset {
            conn.close(0u32.into(), b"offset mismatch");
            return Err(format!(
                "blob server offset mismatch: requested {offset}, got {server_offset}"
            )
            .into());
        }

        let server_sha256 = resp
            .sha256
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if let Some(ref exp) = expected_norm
            && !server_sha256.is_empty()
            && &server_sha256 != exp
        {
            let _ = fs::remove_file(&part_path);
            conn.close(0u32.into(), b"hash mismatch");
            return Err(format!(
                "blob SHA-256 header mismatch: expected {exp}, server reported {server_sha256}"
            )
            .into());
        }

        let final_name = if !file_name_hint.trim().is_empty() {
            clean_name.clone()
        } else {
            sanitize_received_filename(resp.file_name.as_deref().unwrap_or("shared-file.bin"))
        };
        let mime = resp
            .mime
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| guess_mime(&final_name));

        let mut file = open_part(&part_path, offset)?;

        let mut downloaded = offset;
        let mut session_bytes = 0u64;
        let started = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut buf = vec![0u8; BLOB_CHUNK_BYTES];

        loop {
            if cancel.as_ref().is_some_and(|c| c.load(Ordering::Acquire)) {
                drop(file);
                let _ = fs::remove_file(&part_path);
                conn.close(0u32.into(), b"cancelled");
                return Err("CANCELLED".into());
            }

            let read_res = tokio::select! {
                biased;
                _ = &mut stopped => {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    conn.close(0u32.into(), b"cancelled");
                    return Err("CANCELLED".into());
                }
                data = tokio::time::timeout(BLOB_IO_TIMEOUT, recv.read(&mut buf)) =>
                    data.map_err(|_| "blob stream read timed out")?,
            };
            let chunk_opt = match read_res {
                Ok(v) => v,
                Err(e) => {
                    drop(file);
                    conn.close(0u32.into(), b"read error");
                    return Err(format!("blob stream interrupted: {e}").into());
                }
            };
            let Some(n) = chunk_opt else {
                break;
            };
            if n == 0 {
                continue;
            }
            downloaded = downloaded
                .checked_add(n as u64)
                .ok_or("blob size overflow")?;
            if downloaded > server_size {
                drop(file);
                let _ = fs::remove_file(&part_path);
                conn.close(0u32.into(), b"oversized stream");
                return Err("blob stream exceeded declared sizeBytes".into());
            }
            file.write_all(&buf[..n])?;
            session_bytes = session_bytes.saturating_add(n as u64);

            if last_emit.elapsed() >= Duration::from_millis(120) {
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let bps = (session_bytes as f64 / elapsed) as u64;
                let pct = if server_size > 0 {
                    ((downloaded as f64 / server_size as f64) * 100.0).min(99.9) as f32
                } else {
                    100.0
                };
                on_progress(BlobPullProgress {
                    downloaded_bytes: downloaded,
                    total_bytes: server_size,
                    speed_bytes_per_sec: bps,
                    percent: pct,
                });
                last_emit = Instant::now();
            }
        }

        conn.close(0u32.into(), b"blob done");

        if downloaded < server_size {
            // Keep .luma.part so a retry can seamlessly resume from `downloaded`.
            return Err(format!(
                "blob stream truncated at {downloaded}/{server_size} bytes (resumable)"
            )
            .into());
        }

        // Full-file SHA-256 verification (covers both freshly streamed and resumed prefix bytes!)
        let signal = cancel.clone();
        let verified = verify_on_worker(move |stop| {
            file.sync_all()?;
            file.rewind()?;
            digest_handle(&mut file, || {
                stop.load(Ordering::Acquire)
                    || signal.as_ref().is_some_and(|c| c.load(Ordering::Acquire))
            })
        })
        .await;
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::Acquire)) {
            let _ = fs::remove_file(&part_path);
            return Err("CANCELLED".into());
        }
        let (actual_size, actual_sha256) = verified?;
        if actual_size != server_size {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "blob size mismatch after download: expected {server_size}, got {actual_size}"
            )
            .into());
        }
        if !server_sha256.is_empty() && actual_sha256 != server_sha256 {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "blob SHA-256 mismatch against server header: expected {server_sha256}, got {actual_sha256}"
            )
            .into());
        }
        if let Some(ref exp) = expected_norm
            && &actual_sha256 != exp
        {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "blob SHA-256 verification failed: expected {exp}, got {actual_sha256}"
            )
            .into());
        }

        let saved_path = publish_part(&part_path, dest_dir, &final_name)?;
        on_progress(BlobPullProgress {
            downloaded_bytes: actual_size,
            total_bytes: actual_size,
            speed_bytes_per_sec: 0,
            percent: 100.0,
        });

        let saved_file_name = saved_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&final_name)
            .to_owned();

        return Ok(BlobPullResult {
            saved_path,
            file_name: saved_file_name,
            size_bytes: actual_size,
            sha256: actual_sha256,
            mime,
            resumed_from_offset: offset,
        });
    }

    conn.close(0u32.into(), b"blob failed");
    Err("blob pull failed after offset reset retry".into())
}
