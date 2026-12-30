use super::catalog::dir_size_bytes;
use super::types::InstalledKernel;
use crate::core::model::normalize_runtime;
use crate::core::transaction::Gate;
use crate::core::vault::Result;
use crate::extensions::hub::{managed_base, reject_link, safe_component, unique_id};
use sha2::{Digest, Sha256};
use std::fs;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

pub fn sha256_file(path: &Path) -> Result<String> {
    sha256_checked(path, &std::sync::atomic::AtomicBool::new(false))
}

pub(super) fn sha256_checked(
    path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(65536, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err("下载已取消".into());
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

pub(super) fn expected_executables(family: &str) -> Result<&'static [&'static str]> {
    match normalize_runtime(family).as_str() {
        "chromium" => Ok(&["chrome.exe"]),
        "camoucat" => Ok(&["camoucat.exe", "camoufox.exe"]),
        "servo" => Ok(&["servoshell.exe", "servo.exe"]),
        _ => Err("未知的浏览器内核".into()),
    }
}

pub fn check_id(id: &str) -> Result<()> {
    if id.len() > 128
        || !safe_component(id)
        || !id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || matches!(
            id.to_ascii_lowercase().as_str(),
            "manifest.json" | "manifest.tmp"
        )
    {
        return Err("内核编号无效".into());
    }
    Ok(())
}

pub(super) fn find_exe(dir: &Path, candidates: &[&str]) -> Result<PathBuf> {
    let mut dirs = vec![dir.to_owned()];
    while let Some(folder) = dirs.pop() {
        for item in fs::read_dir(folder)? {
            let item = item?;
            let path = item.path();
            reject_link(&path)?;
            if item.file_type()?.is_dir() {
                dirs.push(path);
            } else if candidates
                .iter()
                .any(|c| item.file_name().eq_ignore_ascii_case(c))
            {
                return Ok(path);
            }
        }
    }
    Err(format!("安装包中未找到可执行文件 ({})", candidates.join(" / ")).into())
}

const MANIFEST: &str = "manifest.json";
const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;
pub(super) static STORE: Gate = Gate::new();

pub(super) fn read_manifest(base: &Path) -> Result<Vec<InstalledKernel>> {
    let path = base.join(MANIFEST);
    crate::core::paths::plain_or_absent(&path)?;
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MANIFEST_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MANIFEST_LIMIT {
        return Err("内核清单体积超限".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn write_manifest(base: &Path, items: &[InstalledKernel]) -> Result<()> {
    let stage = Staging::new(base)?;
    let tmp = stage.0.join(MANIFEST);
    let mut file = File::create_new(&tmp)?;
    serde_json::to_writer_pretty(&mut file, items)?;
    if file.metadata()?.len() > MANIFEST_LIMIT {
        return Err("内核清单体积超限，原文件未改动".into());
    }
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, base.join(MANIFEST))?;
    Ok(())
}

pub(super) fn installed_paths(base: &Path, item: &InstalledKernel) -> Result<(PathBuf, PathBuf)> {
    check_id(&item.id)?;
    let dir = std::path::absolute(base)?.join(&item.id);
    let candidates = expected_executables(&item.family)?;
    let exe = Path::new(&item.executable);
    if !exe
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| candidates.iter().any(|c| n.eq_ignore_ascii_case(c)))
    {
        return Err("内核主程序名称与内核类型不一致".into());
    }
    // Reject links, escaped components and absolute paths outside this ID
    // before opening the file or querying its metadata.
    let rel = exe
        .strip_prefix(&dir)
        .map_err(|_| "主程序路径越出托管目录范围")?;
    let executable = crate::core::paths::managed(&dir, rel)?;
    Ok((dir, executable))
}

pub(super) fn verify_installed(base: &Path, item: &InstalledKernel) -> Result<bool> {
    let (dir, exe) = installed_paths(base, item)?;
    Ok(exe.try_exists()?
        && exe.metadata()?.is_file()
        && exe.canonicalize()?.starts_with(dir.canonicalize()?))
}

pub fn list_installed(root: &Path) -> Vec<InstalledKernel> {
    let base = root.join("engines");
    if reject_link(&base).is_err() {
        return Vec::new();
    }
    read_manifest(&base)
        .unwrap_or_default()
        .into_iter()
        .filter(|item| verify_installed(&base, item).unwrap_or(false))
        .map(|mut item| {
            if item.disk_size_bytes == 0 {
                item.disk_size_bytes = dir_size_bytes(&base.join(&item.id));
            }
            item
        })
        .collect()
}

/// Lists kernels from `root` plus any shared managed pool (`LUMA_KERNELS_DIR` or `%LOCALAPPDATA%\LumaBrowse-v2`)
/// so isolated test/profile workspaces can reuse the installed Fingerprint-Chromium without re-downloading 185 MiB.
pub fn list_installed_with_shared(root: &Path) -> Vec<InstalledKernel> {
    let mut items = list_installed(root);
    let mut extra_roots = Vec::new();
    if let Some(custom) = std::env::var_os("LUMA_KERNELS_DIR").filter(|v| !v.is_empty()) {
        extra_roots.push(PathBuf::from(custom));
    } else if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        extra_roots.push(PathBuf::from(local).join("LumaBrowse-v2"));
    }
    let root_canon = root.canonicalize().ok();
    for extra in extra_roots {
        if root_canon.is_some() && extra.canonicalize().ok() == root_canon {
            continue;
        }
        for k in list_installed(&extra) {
            if !items.iter().any(|existing| existing.id == k.id) {
                items.push(k);
            }
        }
    }
    items
}

pub(super) struct Staging(pub(super) PathBuf);
impl Staging {
    pub(super) fn new(base: &Path) -> Result<Self> {
        let dir = base.join(unique_id(".staging"));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn remove_installed(root: &Path, id: &str) -> Result<()> {
    check_id(id)?;
    let base = managed_base(root, "engines")?;
    let _guard = STORE.reserve();
    let mut items = read_manifest(&base)?;
    let index = items
        .iter()
        .position(|k| k.id == id)
        .ok_or("未安装此内核")?;
    items.remove(index);
    let dir = base.join(id);
    if !dir.try_exists()? {
        return write_manifest(&base, &items);
    }
    reject_link(&dir)?;
    if dir.canonicalize()?.parent() != Some(&base.canonicalize()?) {
        return Err("内核目录无效".into());
    }
    let old = base.join(unique_id(".removed"));
    fs::rename(&dir, &old)?;
    if let Err(err) = write_manifest(&base, &items) {
        let _ = fs::rename(old, dir);
        return Err(err);
    }
    fs::remove_dir_all(old)?;
    Ok(())
}
