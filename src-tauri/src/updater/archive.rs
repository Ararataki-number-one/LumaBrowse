use super::cleanup::ScratchDir;
use super::entries::{EntryNames, MAX_DEPTH};
use super::integrity::{parse_sha256sums, sha256_checked};
use super::types::MAX_MANIFEST_BYTES;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
pub(super) fn collect_relative_files(
    root: &Path,
    cur: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<()> {
    let mut dirs = vec![cur.to_path_buf()];
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        reject_link(&dir)?;
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let relative = path.strip_prefix(root)?;
            count += 1;
            if count > MAX_ZIP_FILES * MAX_DEPTH || relative.components().count() > MAX_DEPTH {
                return Err("更新目录层级或条目数超过安全上限".into());
            }
            reject_link(&path)?;
            if entry.file_type()?.is_dir() {
                dirs.push(path);
            } else if entry.file_type()?.is_file() && out.len() < MAX_ZIP_FILES {
                out.push(relative.to_path_buf());
            } else {
                return Err("更新目录包含非法文件或文件数量过多".into());
            }
        }
    }
    Ok(())
}

use super::types::MAX_ZIP_EXTRACTED_BYTES;
use super::types::MAX_ZIP_FILES;
use super::types::REQUIRED_PACKAGE_FILES;
use crate::core::vault::Result;
use crate::extensions::hub::reject_link;
use crate::extensions::hub::safe_component;
use std::collections::HashSet;
use std::fs;
use std::fs::File;
use std::io::Read;
use std::io::Write;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

/// Safe anti-ZipSlip + anti-zip-bomb (<= 256 MiB actual uncompressed bytes) ZIP extractor.
pub fn extract_update_zip_safe(zip_path: &Path, dest: &Path) -> Result<()> {
    extract_checked(zip_path, dest, &AtomicBool::new(false))
}

pub(super) fn extract_checked(zip_path: &Path, dest: &Path, cancel: &AtomicBool) -> Result<()> {
    reject_link(zip_path)?;
    let file = File::open(zip_path)?;
    if file.metadata()?.len() > MAX_ZIP_EXTRACTED_BYTES {
        return Err("更新压缩包超过安全上限".into());
    }
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "更新包不是有效的 ZIP 压缩文件")?;
    if archive.is_empty() || archive.len() > MAX_ZIP_FILES {
        return Err("更新包条目数量无效或超出安全上限".into());
    }

    // Pass 1: Validate every entry path, symlink flag, and declared size BEFORE writing anything.
    let mut seen = EntryNames::default();
    let mut declared_total = 0u64;
    for i in 0..archive.len() {
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        let entry = archive.by_index(i).map_err(|_| "无法读取更新包条目")?;
        if entry.is_symlink() || (entry.is_dir() && entry.size() != 0) {
            return Err("安全拦截：更新包包含不支持的符号链接".into());
        }
        seen.zip(entry.name_raw(), entry.name(), entry.is_dir())?;
        let Some(enclosed) = entry.enclosed_name() else {
            return Err("安全拦截：更新包存在 ZipSlip 目录穿越路径".into());
        };
        for comp in enclosed.components() {
            match comp {
                Component::Normal(os) => {
                    let s = os.to_str().ok_or("更新包路径包含非 UTF-8 字符")?;
                    if !safe_component(s) {
                        return Err("安全拦截：更新包包含非法文件名".into());
                    }
                }
                _ => return Err("安全拦截：更新包包含非法路径组件".into()),
            }
        }
        declared_total = declared_total
            .checked_add(entry.size())
            .ok_or("安全拦截：更新包解压体积溢出")?;
        if declared_total > MAX_ZIP_EXTRACTED_BYTES {
            return Err("安全拦截：更新包解压体积超过 256 MiB 上限".into());
        }
    }

    // Pass 2: Extract cleanly while enforcing actual copied byte limit (blocks spoofed headers).
    if let Some(parent) = dest.parent() {
        crate::core::paths::plain_or_absent(parent)?;
        fs::create_dir_all(parent)?;
    }
    let stage = ScratchDir::create(dest)?;

    let mut actual_total = 0u64;
    let mut buf = [0u8; 65536];
    for i in 0..archive.len() {
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("安全拦截：更新包存在 ZipSlip 目录穿越路径".into());
        };
        let target = crate::core::paths::managed(dest, &rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create_new(&target)?;
            let before = actual_total;
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err("CANCELLED".into());
                }
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                actual_total = actual_total
                    .checked_add(n as u64)
                    .ok_or("安全拦截：更新包实际解压体积溢出")?;
                if actual_total > MAX_ZIP_EXTRACTED_BYTES {
                    return Err(
                        "安全拦截：更新包实际解压体积超过 256 MiB 上限（疑似炸弹包）".into(),
                    );
                }
                out.write_all(&buf[..n])?;
            }
            if actual_total - before != entry.size() {
                return Err("更新包声明尺寸与实际解压尺寸不一致".into());
            }
            out.flush()?;
        }
    }

    stage.keep();
    Ok(())
}

/// Resolves the package root inside `extract_dir` (either directly or a single nested release folder)
/// and verifies EVERY file listed in `SHA256SUMS.txt` plus all required binaries.
pub fn locate_and_verify_extracted_package(extract_dir: &Path) -> Result<PathBuf> {
    verify_checked(extract_dir, &AtomicBool::new(false)).map(|(root, _)| root)
}

pub(super) fn verify_checked(extract_dir: &Path, cancel: &AtomicBool) -> Result<(PathBuf, String)> {
    reject_link(extract_dir)?;
    let package_root = if extract_dir.join("SHA256SUMS.txt").is_file() {
        extract_dir.to_path_buf()
    } else {
        let mut dirs = Vec::new();
        for entry in fs::read_dir(extract_dir)? {
            let entry = entry?;
            let path = entry.path();
            reject_link(&path)?;
            if !entry.file_type()?.is_dir() || !dirs.is_empty() {
                return Err("更新包必须有且仅有一个根目录".into());
            }
            dirs.push(path);
        }
        if dirs.len() == 1 && dirs[0].join("SHA256SUMS.txt").is_file() {
            dirs.remove(0)
        } else {
            return Err("更新包内未找到 SHA256SUMS.txt 清单，已拒绝安装".into());
        }
    };

    let sums_path = package_root.join("SHA256SUMS.txt");
    reject_link(&sums_path)?;
    let mut sums_raw = String::new();
    File::open(&sums_path)?
        .take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_string(&mut sums_raw)?;
    let entries = parse_sha256sums(&sums_raw)?;
    let digest = format!("{:x}", Sha256::digest(sums_raw.as_bytes()));

    let mut verified_rel_lower = HashSet::new();
    let mut remaining = MAX_ZIP_EXTRACTED_BYTES;
    for (expected_hash, rel_raw) in entries {
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        if rel_raw.contains('\\') || rel_raw.starts_with('/') || rel_raw.contains(':') {
            return Err("SHA256SUMS.txt 包含非法路径".into());
        }
        let rel_path = Path::new(&rel_raw);
        for comp in rel_path.components() {
            match comp {
                Component::Normal(os) => {
                    let s = os.to_str().ok_or("SHA256SUMS.txt 包含非 UTF-8 路径")?;
                    if !safe_component(s) {
                        return Err("SHA256SUMS.txt 包含不安全文件名".into());
                    }
                }
                _ => return Err("SHA256SUMS.txt 存在目录穿越条目".into()),
            }
        }
        let full_path = crate::core::paths::managed(&package_root, rel_path)?;
        if !full_path.is_file() {
            return Err(format!("更新包缺失清单中的文件：{rel_raw}").into());
        }
        reject_link(&full_path)?;
        remaining = remaining
            .checked_sub(full_path.metadata()?.len())
            .ok_or("更新包文件总大小超限")?;
        let actual_hash = sha256_checked(&full_path, cancel)?;
        if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
            return Err(format!("文件 {rel_raw} SHA-256 完整性校验失败，疑似已被篡改").into());
        }
        if !verified_rel_lower.insert(rel_raw.to_ascii_lowercase()) {
            return Err("文件清单存在重复条目".into());
        }
    }

    for &required in REQUIRED_PACKAGE_FILES {
        if !verified_rel_lower.contains(&required.to_ascii_lowercase()) {
            return Err(format!("更新包缺少必需核心文件：{required}").into());
        }
    }

    let mut actual = Vec::new();
    collect_relative_files(&package_root, &package_root, &mut actual)?;
    if actual.len() != verified_rel_lower.len() + 1
        || actual.iter().any(|p| {
            let key = p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            key != "sha256sums.txt" && !verified_rel_lower.contains(&key)
        })
    {
        return Err("暂存文件集合与清单不一致".into());
    }
    Ok((package_root, digest))
}
