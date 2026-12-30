use super::catalog::dir_size_bytes;
use super::store::{
    STORE, Staging, check_id, expected_executables, find_exe, read_manifest, sha256_checked,
    write_manifest,
};
use super::types::InstalledKernel;
use crate::core::model::{label, normalize_runtime, now};
use crate::core::vault::Result;
use crate::extensions::hub::{extract_zip_cancellable, managed_base, reject_link, unique_id};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

use std::path::{Path, PathBuf};

pub fn is_fingerprint_patched_id(id: &str, name: &str, family: &str) -> bool {
    let lower_id = id.to_ascii_lowercase();
    let lower_name = name.to_ascii_lowercase();
    normalize_runtime(family) == "camoucat"
        || lower_id.contains("fp-chromium")
        || lower_id.contains("fingerprint")
        || lower_name.contains("fingerprint")
        || lower_name.contains("camou")
}

#[allow(clippy::too_many_arguments)]
pub fn install_from_zip<F: FnMut(u8, &str)>(
    root: &Path,
    family: &str,
    id: &str,
    name: &str,
    version: &str,
    zip_path: &Path,
    expected_sha256: &str,
    on_progress: F,
) -> Result<InstalledKernel> {
    install_from_zip_inner(
        root,
        family,
        id,
        name,
        version,
        zip_path,
        expected_sha256,
        false,
        &AtomicBool::new(false),
        on_progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn install_from_zip_inner<F: FnMut(u8, &str)>(
    root: &Path,
    family: &str,
    id: &str,
    name: &str,
    version: &str,
    zip_path: &Path,
    expected_sha256: &str,
    replace_existing: bool,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<InstalledKernel> {
    let family = normalize_runtime(family);
    check_id(id)?;
    let candidates = expected_executables(&family)?;
    let name = label(name, 128, true)?;
    let version = label(version, 128, true)?;
    on_progress(55, "校验 SHA-256");
    let zip_path = zip_path.canonicalize()?;
    let sha256 = sha256_checked(&zip_path, cancel)?;
    if !expected_sha256.is_empty() && !sha256.eq_ignore_ascii_case(expected_sha256) {
        return Err("SHA-256 校验失败".into());
    }
    let base = managed_base(root, "engines")?;
    let dest = base.join(id);
    if !replace_existing && dest.try_exists()? {
        return Err("该版本内核已安装".into());
    }
    on_progress(72, "安全解压内核包");
    let stage = Staging::new(&base)?;
    extract_zip_cancellable(&zip_path, &stage.0, cancel)?;
    let found = find_exe(&stage.0, candidates)?;
    if fs::metadata(&found).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err("安装包中的可执行文件为空".into());
    }
    let path = dest.join(found.strip_prefix(&stage.0)?);
    let disk_size_bytes = dir_size_bytes(&stage.0);
    let item = InstalledKernel {
        id: id.into(),
        is_fingerprint_patched: is_fingerprint_patched_id(id, &name, &family),
        family,
        name,
        version,
        executable: path.to_str().ok_or("内核路径无效")?.into(),
        sha256,
        installed_at: now(),
        disk_size_bytes,
    };
    on_progress(92, "写入内核清单");
    {
        let _guard = STORE.reserve();
        // Complete every fallible metadata read before moving the installed directory.
        let mut items = read_manifest(&base)?;
        items.retain(|k| !k.id.eq_ignore_ascii_case(id));
        items.push(item.clone());
        if cancel.load(Ordering::Acquire) {
            return Err("下载已取消".into());
        }
        let mut backup: Option<PathBuf> = None;
        if dest.try_exists()? {
            if !replace_existing {
                return Err("该版本内核已安装".into());
            }
            reject_link(&dest)?;
            let bak = base.join(unique_id(".removed"));
            fs::rename(&dest, &bak)?;
            backup = Some(bak);
        }
        if let Err(err) = fs::rename(&stage.0, &dest) {
            if let Some(bak) = backup
                && fs::rename(bak, &dest).is_err()
            {
                return Err("内核替换失败，旧目录已保留，需手动恢复".into());
            }
            return Err(err.into());
        }
        if let Err(err) = write_manifest(&base, &items) {
            if fs::rename(&dest, &stage.0).is_err()
                || backup.is_some_and(|old| fs::rename(old, &dest).is_err())
            {
                return Err("内核清单写入失败，目录需手动恢复".into());
            }
            return Err(err);
        }
        drop(_guard);
        if let Some(bak) = backup {
            let _ = fs::remove_dir_all(bak);
        }
    }
    on_progress(100, "安装完成");
    Ok(item)
}
