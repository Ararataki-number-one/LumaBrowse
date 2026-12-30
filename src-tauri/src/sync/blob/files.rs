//! File validation, names, hashes and non-replacing publication of verified parts.

use super::protocol::{BLOB_CHUNK_BYTES, BLOB_VERIFY_TIMEOUT};
use crate::extensions::hub::{reject_link, safe_component};
use crate::sync::node::SyncResult;
use iroh::EndpointId;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Strictly sanitizes a peer-supplied filename:
/// - Strips directory components (`/` and `\`) and skips `.` / `..`
/// - Removes control chars and illegal Windows filename characters
/// - Blocks Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM0..9`, `LPT0..9`, etc.)
/// - Falls back to `"shared-file.bin"` whenever the result is empty or unsafe.
pub fn sanitize_received_filename(raw: &str) -> String {
    let base = raw
        .trim()
        .rsplit(['/', '\\'])
        .find(|seg| {
            let s = seg.trim();
            !s.is_empty() && s != "." && s != ".."
        })
        .unwrap_or("");
    if base.is_empty() {
        return "shared-file.bin".to_owned();
    }
    let replaced: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut cleaned = replaced.trim_matches(['.', ' ']).to_owned();
    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "_");
    }
    let truncated: String = cleaned.chars().take(140).collect();
    let candidate = truncated.trim_matches(['.', ' ']).to_owned();
    if candidate.is_empty() || !safe_component(&candidate) {
        return "shared-file.bin".to_owned();
    }
    candidate
}

/// Returns a non-colliding destination path inside `dest_dir` (`name (1).ext`, `name (2).ext`, ...).
pub fn unique_dest_path(dest_dir: &Path, clean_name: &str) -> PathBuf {
    let candidate = dest_dir.join(clean_name);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(clean_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("shared-file");
    let ext = Path::new(clean_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for idx in 1..=999 {
        let numbered = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let p = dest_dir.join(numbered);
        if !p.exists() {
            return p;
        }
    }
    let fallback = if ext.is_empty() {
        format!("{stem}-{}", now_unix_secs())
    } else {
        format!("{stem}-{}.{ext}", now_unix_secs())
    };
    dest_dir.join(fallback)
}

/// Best-effort MIME type inference from file extension.
pub fn guess_mime(file_name: &str) -> String {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "tar" => "application/x-tar",
        "7z" => "application/x-7z-compressed",
        "json" => "application/json",
        "txt" | "log" | "md" => "text/plain; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
    .to_owned()
}

/// Validate an existing regular non-symlink file and return its path, length and modification time.
/// Keep the complete filesystem timestamp. Truncating to seconds can reuse an
/// old digest when a file is rewritten with the same length in the same second.
pub(super) fn validate_regular_file(path: &Path) -> SyncResult<(PathBuf, u64, SystemTime)> {
    let sym_meta = fs::symlink_metadata(path)?;
    if sym_meta.file_type().is_symlink() {
        return Err("symlinks are not permitted for blob transfers".into());
    }
    reject_link(path)?;
    if !sym_meta.is_file() {
        return Err("blob target must be a regular file".into());
    }
    let canon = fs::canonicalize(path)?;
    let canon_meta = fs::symlink_metadata(&canon)?;
    if canon_meta.file_type().is_symlink() || !canon_meta.is_file() {
        return Err("canonical blob target must be a regular non-symlink file".into());
    }
    reject_link(&canon)?;
    Ok((canon, canon_meta.len(), canon_meta.modified()?))
}

pub(super) fn open_source(path: &Path) -> SyncResult<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const ALLOW_READ: u32 = 1;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let file = File::options()
        .read(true)
        .share_mode(ALLOW_READ)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
        return Err("blob source must be an ordinary file".into());
    }
    Ok(file)
}

/// Computes `(size_bytes, lowercase_64_hex_sha256)` streaming in 64 KiB chunks.
pub fn compute_file_sha256(path: &Path) -> SyncResult<(u64, String)> {
    let mut file = open_source(path)?;
    digest_handle(&mut file, || false)
}

pub(super) fn digest_handle(
    file: &mut File,
    stopped: impl Fn() -> bool,
) -> SyncResult<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; BLOB_CHUNK_BYTES];
    let mut total = 0u64;
    loop {
        if stopped() {
            return Err("CANCELLED".into());
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok((total, hex))
}

// Bound simultaneous disk scans. A dropped future (connection closed, task
// aborted, deadline hit) signals its blocking job between 64 KiB reads. Keep
// the permit on the worker, even if the async caller goes away first.
pub(super) async fn verify_on_worker<F, T>(work: F) -> SyncResult<T>
where
    F: FnOnce(&AtomicBool) -> SyncResult<T> + Send + 'static,
    T: Send + 'static,
{
    static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let signal = stop.0.clone();
    tokio::time::timeout(BLOB_VERIFY_TIMEOUT, async move {
        let permit = READERS.acquire().await?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work(&signal)
        })
        .await?
    })
    .await
    .map_err(|_| "blob verification timed out")?
}

pub(super) struct TransferKey(String);
impl TransferKey {
    pub(super) fn new(peer: EndpointId, name: &str, digest: Option<&str>, task: &str) -> Self {
        let mut h = Sha256::new();
        for part in [
            peer.to_string().as_bytes(),
            name.as_bytes(),
            digest.unwrap_or_default().as_bytes(),
            task.as_bytes(),
        ] {
            h.update(part.len().to_le_bytes());
            h.update(part);
        }
        Self(format!("{:x}", h.finalize()))
    }
    pub(super) fn part(&self, dir: &Path) -> PathBuf {
        dir.join(format!(".{}.luma.part", self.0))
    }
}
pub(crate) fn publish_part(part: &Path, dir: &Path, name: &str) -> SyncResult<PathBuf> {
    // std::fs accepts extended Windows paths, but a raw MoveFileW is otherwise
    // limited to MAX_PATH. Canonicalize the existing parent, not the future
    // destination. Keep the caller's path format for UI and persisted records.
    use std::os::windows::ffi::OsStrExt;
    // SAFETY: MoveFileW has the Win32 system ABI and takes two read-only UTF-16 paths.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(src: *const u16, dst: *const u16) -> i32;
    }
    if part.parent() != Some(dir) || !safe_component(name) {
        return Err("无效的接收文件路径".into());
    }
    reject_link(dir)?;
    reject_link(part)?;
    let parent = fs::canonicalize(dir)?;
    let wide = |leaf: &std::ffi::OsStr| {
        parent
            .join(leaf)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let src = wide(part.file_name().ok_or("缺少临时文件名")?);
    for _ in 0..1024 {
        let dest = unique_dest_path(dir, name);
        let dst = wide(dest.file_name().ok_or("缺少接收文件名")?);
        // MoveFileW never replaces an existing file, including a name won
        // by a different task between the existence check and this call.
        // SAFETY: both buffers are NUL-terminated and live for the call.
        if unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) } != 0 {
            return Ok(dest);
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.into());
        }
    }
    Err("无法分配唯一文件名".into())
}
