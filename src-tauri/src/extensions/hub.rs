//! Managed or linked unpacked Chrome extensions, CRX2/CRX3 parsing, and pure-Rust ZipSlip-safe ZIP extraction.
use crate::core::vault::Result;
use crate::core::{
    clock::now,
    validation::{clean_title, label},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_ZIP_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_ZIP_FILES: usize = 60_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ExtensionEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub path: String,
    pub group: String,
    pub source: String,
    pub added: u64,
}

fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err("扩展文件过大".into());
    }
    Ok(bytes)
}

pub fn reject_link(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path)?.file_attributes() & 0x400 != 0 {
        return Err("不支持符号链接或目录联接".into());
    }
    Ok(())
}

pub fn safe_component(part: &str) -> bool {
    let base = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !part.is_empty()
        && part != "."
        && part != ".."
        && !part.ends_with(['.', ' '])
        && !part.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|n| {
                n.chars().count() == 1
                    && n.starts_with([
                        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
                    ])
            })
}

pub fn unique_id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!(
        "{prefix}-{}-{}-{}",
        now(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn managed_base(root: &Path, name: &str) -> Result<PathBuf> {
    let base = root.join(name);
    fs::create_dir_all(&base)?;
    reject_link(&base)?;
    Ok(std::path::absolute(base)?)
}

pub fn inspect_unpacked(dir: &Path) -> Result<(String, String, String)> {
    let path = dir.join("manifest.json");
    reject_link(&path)?;
    let bytes = read_limited(&path, 512 * 1024)?;
    let manifest: serde_json::Value =
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
    let version = label(
        manifest["version"].as_str().ok_or("缺少扩展版本")?,
        64,
        true,
    )?;
    let name = manifest["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("__MSG_"))
        .or_else(|| dir.file_name()?.to_str())
        .ok_or("缺少扩展名称")?;
    let description = clean_title(manifest["description"].as_str().unwrap_or_default(), 160);
    Ok((clean_title(name, 160), version, description))
}

fn word(header: &[u8], pos: usize) -> Result<usize> {
    let bytes = header
        .get(pos..)
        .and_then(|s| s.first_chunk::<4>())
        .ok_or("CRX 文件头不完整")?;
    Ok(u32::from_le_bytes(*bytes) as usize)
}

pub fn parse_crx_zip_offset(bytes: &[u8]) -> Result<usize> {
    if bytes.len() < 12 || !bytes.starts_with(b"Cr24") {
        return Err("CRX 文件头无效".into());
    }
    let offset = match word(bytes, 4)? {
        2 if bytes.len() >= 16 => 16usize
            .checked_add(word(bytes, 8)?)
            .and_then(|n| n.checked_add(word(bytes, 12).ok()?)),
        3 => 12usize.checked_add(word(bytes, 8)?),
        _ => return Err("仅支持 CRX2 或 CRX3".into()),
    };
    offset
        .filter(|&n| bytes.get(n..).is_some_and(|s| s.starts_with(b"PK\x03\x04")))
        .ok_or_else(|| "CRX 未包含有效 ZIP".into())
}

/// Pure-Rust ZipSlip-safe archive extractor (rejects traversal, symlinks, Windows reserved names,
/// duplicate case-insensitive paths, and zip bombs).
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "无效的 ZIP 压缩包")?;
    if archive.is_empty() || archive.len() > MAX_ZIP_FILES {
        return Err("ZIP 条目数量无效或过多".into());
    }

    // Pass 1: validate every entry before writing anything to disk.
    let mut seen = HashSet::new();
    let mut total_uncompressed = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| "无法读取 ZIP 条目")?;
        if entry.is_symlink() {
            return Err("ZIP 包含不支持的符号链接".into());
        }
        let raw_name = entry.name();
        if raw_name.contains('\\') || raw_name.starts_with('/') {
            return Err("ZIP 包含不安全路径".into());
        }
        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            return Err("ZIP 存在目录穿越路径".into());
        };
        for comp in enclosed.components() {
            match comp {
                Component::Normal(os) => {
                    let s = os.to_str().ok_or("ZIP 路径包含非 UTF-8 字符")?;
                    if !safe_component(s) {
                        return Err("ZIP 文件名不安全".into());
                    }
                }
                _ => return Err("ZIP 包含不安全路径组件".into()),
            }
        }
        if !seen.insert(trimmed.to_ascii_lowercase()) {
            return Err("ZIP 存在大小写冲突的重复条目".into());
        }
        total_uncompressed = total_uncompressed
            .checked_add(entry.size())
            .ok_or("ZIP 解压体积溢出")?;
        if total_uncompressed > MAX_ZIP_BYTES {
            return Err("ZIP 解压总大小超过安全上限".into());
        }
    }

    // Pass 2: extract cleanly into empty destination directory.
    fs::create_dir_all(dest)?;
    reject_link(dest)?;
    if fs::read_dir(dest)?.next().is_some() {
        return Err("解压目录必须为空".into());
    }
    let canon_dest = dest.canonicalize()?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("ZIP 存在目录穿越路径".into());
        };
        let target = canon_dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create_new(&target)?;
            io::copy(&mut entry, &mut out)?;
        }
    }
    Ok(())
}

fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    for item in fs::read_dir(src)? {
        let item = item?;
        let path = item.path();
        reject_link(&path)?;
        let target = dest.join(item.file_name());
        if item.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy_tree(&path, &target)?;
        } else {
            fs::copy(path, target)?;
        }
    }
    Ok(())
}

fn entry(
    id: String,
    path: &Path,
    group: &str,
    source: &str,
    info: (String, String, String),
) -> Result<ExtensionEntry> {
    let (name, version, description) = info;
    Ok(ExtensionEntry {
        id,
        name,
        version,
        description,
        path: path.to_str().ok_or("扩展路径无效")?.to_owned(),
        group: label(group, 24, false)?,
        source: source.into(),
        added: now(),
    })
}

pub fn import_folder(root: &Path, src: &Path, group: &str, copy: bool) -> Result<ExtensionEntry> {
    let info = inspect_unpacked(src)?;
    let id = unique_id("ext");
    if !copy {
        return entry(id, &std::path::absolute(src)?, group, "folder", info);
    }
    let base = managed_base(root, "extensions")?;
    if base.canonicalize()?.starts_with(src.canonicalize()?) {
        return Err("不能复制扩展库所在目录".into());
    }
    let dest = base.join(&id);
    let extension = entry(id, &dest, group, "folder", info)?;
    fs::create_dir(&dest)?;
    if let Err(e) = copy_tree(src, &dest) {
        let _ = fs::remove_dir_all(dest);
        return Err(e);
    }
    Ok(extension)
}

pub fn import_crx(root: &Path, crx_path: &Path, group: &str) -> Result<ExtensionEntry> {
    let bytes = read_limited(crx_path, 64 * 1024 * 1024)?;
    let zip_bytes = &bytes[parse_crx_zip_offset(&bytes)?..];
    let base = managed_base(root, "extensions")?;
    let id = unique_id("ext");
    let dest = base.join(&id);
    let tmp = base.join(format!("{id}.zip"));
    let mut file = File::create_new(&tmp)?;
    let written = std::io::Write::write_all(&mut file, zip_bytes);
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(tmp);
        return Err(e.into());
    }
    let result = (|| {
        extract_zip_safe(&tmp, &dest)?;
        entry(id, &dest, group, "crx", inspect_unpacked(&dest)?)
    })();
    let _ = fs::remove_file(tmp);
    if result.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    result
}

pub fn remove_managed_dir(root: &Path, entry: &ExtensionEntry) {
    let base = root.join("extensions");
    if !entry.id.starts_with("ext-") || !safe_component(&entry.id) || reject_link(&base).is_err() {
        return;
    }
    let dir = base.join(&entry.id);
    if reject_link(&dir).is_ok()
        && let (Ok(parent), Ok(path), Ok(actual)) = (
            base.canonicalize(),
            dir.canonicalize(),
            fs::canonicalize(&entry.path),
        )
        && path.parent() == Some(&parent)
        && path == actual
    {
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    pub(crate) fn make_zip_files(path: &Path, files: &[(&str, &[u8])]) -> Result<()> {
        let f = File::create(path)?;
        let mut w = zip::ZipWriter::new(f);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in files {
            w.start_file(*name, opts)?;
            w.write_all(bytes)?;
        }
        w.finish()?;
        Ok(())
    }

    #[test]
    fn imports_crx3_and_blocks_zipslip() -> Result<()> {
        let root = std::env::temp_dir().join(unique_id("luma-v2-ext"));
        fs::create_dir_all(&root)?;
        let zip_path = root.join("ok.zip");
        make_zip_files(
            &zip_path,
            &[(
                "manifest.json",
                br#"{"name":"LumaHelper","version":"1.0.2","description":"Helper ext"}"#,
            )],
        )?;
        let mut crx = b"Cr24\x03\0\0\0\x02\0\0\0\x11\x22".to_vec();
        crx.extend(fs::read(&zip_path)?);
        let crx_path = root.join("helper.crx");
        fs::write(&crx_path, crx)?;

        let item = import_crx(&root, &crx_path, "运营工具")?;
        assert_eq!(item.name, "LumaHelper");
        assert_eq!(item.version, "1.0.2");
        assert_eq!(item.source, "crx");
        assert!(Path::new(&item.path).join("manifest.json").is_file());
        remove_managed_dir(&root, &item);
        assert!(!Path::new(&item.path).exists());

        // ZipSlip rejection
        let bad_zip = root.join("evil.zip");
        make_zip_files(&bad_zip, &[("../escape.txt", b"boom")])?;
        let bad_dest = root.join("bad_out");
        assert!(extract_zip_safe(&bad_zip, &bad_dest).is_err());
        assert!(!bad_dest.exists());

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
}
