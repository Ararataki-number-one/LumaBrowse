use super::integrity::parse_sha256sums;
use super::integrity::sha256_file;
pub(super) fn collect_relative_files(
    root: &Path,
    cur: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<()> {
    for entry in fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        reject_link(&path)?;
        if entry.file_type()?.is_dir() {
            collect_relative_files(root, &path, out)?;
        } else if entry.file_type()?.is_file() {
            let rel = path.strip_prefix(root)?;
            out.push(rel.to_path_buf());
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
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "更新包不是有效的 ZIP 压缩文件")?;
    if archive.is_empty() || archive.len() > MAX_ZIP_FILES {
        return Err("更新包条目数量无效或超出安全上限".into());
    }

    // Pass 1: Validate every entry path, symlink flag, and declared size BEFORE writing anything.
    let mut seen = HashSet::new();
    let mut declared_total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| "无法读取更新包条目")?;
        if entry.is_symlink() {
            return Err("安全拦截：更新包包含不支持的符号链接".into());
        }
        let raw_name = entry.name();
        if raw_name.contains('\\') || raw_name.starts_with('/') || raw_name.contains(':') {
            return Err("安全拦截：更新包包含非法路径格式".into());
        }
        let trimmed = raw_name.strip_suffix('/').unwrap_or(raw_name);
        if !trimmed.split('/').all(safe_component) {
            return Err("更新包包含非法路径组件".into());
        }
        if trimmed.is_empty() {
            continue;
        }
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
        if !seen.insert(trimmed.to_ascii_lowercase()) {
            return Err("安全拦截：更新包存在大小写冲突的重复条目".into());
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
    if dest.try_exists()? {
        reject_link(dest)?;
        fs::remove_dir_all(dest)?;
    }
    fs::create_dir(dest)?;
    reject_link(dest)?;

    let mut actual_total = 0u64;
    let mut buf = [0u8; 65536];
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            let _ = fs::remove_dir_all(dest);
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
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                actual_total = actual_total
                    .checked_add(n as u64)
                    .ok_or("安全拦截：更新包实际解压体积溢出")?;
                if actual_total > MAX_ZIP_EXTRACTED_BYTES {
                    drop(out);
                    let _ = fs::remove_dir_all(dest);
                    return Err(
                        "安全拦截：更新包实际解压体积超过 256 MiB 上限（疑似炸弹包）".into(),
                    );
                }
                out.write_all(&buf[..n])?;
            }
            out.flush()?;
        }
    }

    Ok(())
}

/// Resolves the package root inside `extract_dir` (either directly or a single nested release folder)
/// and verifies EVERY file listed in `SHA256SUMS.txt` plus all required binaries.
pub fn locate_and_verify_extracted_package(extract_dir: &Path) -> Result<PathBuf> {
    let package_root = if extract_dir.join("SHA256SUMS.txt").is_file() {
        extract_dir.to_path_buf()
    } else {
        let mut dirs = Vec::new();
        for entry in fs::read_dir(extract_dir)? {
            let entry = entry?;
            let path = entry.path();
            reject_link(&path)?;
            if entry.file_type()?.is_dir() {
                dirs.push(path);
            }
        }
        if dirs.len() == 1 && dirs[0].join("SHA256SUMS.txt").is_file() {
            dirs.remove(0)
        } else {
            return Err("更新包内未找到 SHA256SUMS.txt 清单，已拒绝安装".into());
        }
    };

    let sums_path = package_root.join("SHA256SUMS.txt");
    reject_link(&sums_path)?;
    let sums_raw = fs::read_to_string(&sums_path)?;
    let entries = parse_sha256sums(&sums_raw)?;

    let mut verified_rel_lower = HashSet::new();
    for (expected_hash, rel_raw) in entries {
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
        let full_path = package_root.join(rel_path);
        if !full_path.is_file() {
            return Err(format!("更新包缺失清单中的文件：{rel_raw}").into());
        }
        reject_link(&full_path)?;
        let actual_hash = sha256_file(&full_path)?;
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
    Ok(package_root)
}
