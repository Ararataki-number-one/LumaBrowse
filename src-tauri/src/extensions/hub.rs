//! Managed or linked unpacked Chrome extensions, CRX2/CRX3 parsing, and pure-Rust ZipSlip-safe ZIP extraction.
use crate::core::vault::Result;
use crate::core::{
    clock::now,
    validation::{clean_title, label},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

pub(crate) const MAX_ZIP_BYTES: u64 = 8 * 1024 * 1024 * 1024;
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

pub(crate) const MAX_ARCHIVE_DEPTH: usize = 32;

// Values distinguish explicit directories from files. A sorted prefix lookup
// catches a file replacing an implicit parent without retaining every prefix.
#[derive(Default)]
pub(crate) struct ArchiveNames<const LIMIT: usize>(BTreeMap<String, bool>);

impl<const LIMIT: usize> ArchiveNames<LIMIT> {
    pub(crate) fn zip(&mut self, raw: &[u8], decoded: &str, directory: bool) -> Result<()> {
        if std::str::from_utf8(raw).ok() != Some(decoded) || decoded.ends_with('/') != directory {
            return Err("压缩包路径编码或类型不一致".into());
        }
        self.register(decoded.strip_suffix('/').unwrap_or(decoded), directory)
    }

    pub(crate) fn file(&mut self, name: &str) -> Result<()> {
        self.register(name, false)
    }

    fn register(&mut self, name: &str, directory: bool) -> Result<()> {
        if self.0.len() >= LIMIT
            || name.len() > 1024
            || name.split('/').count() > MAX_ARCHIVE_DEPTH
            || !name
                .split('/')
                .all(|part| safe_component(part) && part.encode_utf16().count() <= 255)
        {
            return Err("压缩包包含非法路径组件或条目数量超限".into());
        }
        let key = name.to_uppercase();
        if self.0.contains_key(&key) {
            return Err("压缩包存在大小写冲突的重复条目".into());
        }
        if key
            .match_indices('/')
            .any(|(end, _)| self.0.get(&key[..end]) == Some(&false))
        {
            return Err("压缩包文件与目录冲突".into());
        }
        if !directory {
            let prefix = format!("{key}/");
            if self
                .0
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(next, _)| next.starts_with(&prefix))
            {
                return Err("压缩包目录与文件冲突".into());
            }
        }
        self.0.insert(key, directory);
        Ok(())
    }
}

/// Pure-Rust ZipSlip-safe archive extractor (rejects traversal, symlinks, Windows reserved names,
/// duplicate case-insensitive paths, and zip bombs).
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<()> {
    extract_zip_cancellable(zip_path, dest, &AtomicBool::new(false))
}

pub(crate) fn extract_zip_cancellable(
    zip_path: &Path,
    dest: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    reject_link(zip_path)?;
    let file = File::open(zip_path)?;
    if file.metadata()?.len() > MAX_ZIP_BYTES {
        return Err("ZIP 文件体积超过安全上限".into());
    }
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "无效的 ZIP 压缩包")?;
    if archive.is_empty() || archive.len() > MAX_ZIP_FILES {
        return Err("ZIP 条目数量无效或过多".into());
    }

    // Pass 1: validate every entry before writing anything to disk.
    let mut seen = ArchiveNames::<MAX_ZIP_FILES>::default();
    let mut total_uncompressed = 0u64;
    for i in 0..archive.len() {
        if cancel.load(Ordering::Acquire) {
            return Err("下载已取消".into());
        }
        let entry = archive.by_index(i).map_err(|_| "无法读取 ZIP 条目")?;
        if entry.is_symlink() || (entry.is_dir() && entry.size() != 0) {
            return Err("ZIP 包含不支持的符号链接".into());
        }
        seen.zip(entry.name_raw(), entry.name(), entry.is_dir())?;
        if entry.enclosed_name().is_none() {
            return Err("ZIP 存在目录穿越路径".into());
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
    let mut remaining = total_uncompressed;
    let mut buf = [0u8; 64 * 1024];
    for i in 0..archive.len() {
        if cancel.load(Ordering::Acquire) {
            return Err("下载已取消".into());
        }
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("ZIP 存在目录穿越路径".into());
        };
        let target = crate::core::paths::managed(&canon_dest, &rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create_new(&target)?;
            let declared = entry.size();
            copy_entry(
                &mut entry,
                &mut out,
                declared,
                &mut remaining,
                cancel,
                &mut buf,
            )?;
        }
    }
    Ok(())
}

fn copy_entry(
    source: &mut impl Read,
    dest: &mut impl io::Write,
    mut expected: u64,
    remaining: &mut u64,
    cancel: &AtomicBool,
    buf: &mut [u8],
) -> Result<()> {
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("下载已取消".into());
        }
        let size = source.read(buf)?;
        if size == 0 {
            break;
        }
        expected = expected
            .checked_sub(size as u64)
            .ok_or("ZIP 实际解压体积超过声明值")?;
        *remaining = remaining
            .checked_sub(size as u64)
            .ok_or("ZIP 实际解压总量超限")?;
        dest.write_all(&buf[..size])?;
    }
    if expected != 0 {
        return Err("ZIP 条目解压不完整".into());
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
    if let Err(error) = fs::create_dir(&dest) {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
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

    #[test]
    fn crx_offsets_must_point_at_the_zip_signature() -> Result<()> {
        for version in [2u32, 3] {
            let mut header = b"Cr24".to_vec();
            header.extend(version.to_le_bytes());
            header.extend(3u32.to_le_bytes());
            if version == 2 {
                header.extend(1u32.to_le_bytes());
            }
            header.extend([1, 2, 3]);
            if version == 2 {
                header.push(4);
            }
            let expected = header.len();
            header.extend(b"PK\x03\x04");
            assert_eq!(parse_crx_zip_offset(&header)?, expected);
            for n in 0..header.len() {
                assert!(parse_crx_zip_offset(&header[..n]).is_err());
            }
            header[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(parse_crx_zip_offset(&header).is_err());
        }
        Ok(())
    }

    #[test]
    fn zip_preflight_rejects_aliases_and_file_directory_conflicts() -> Result<()> {
        let root = std::env::temp_dir().join(unique_id("zip-preflight"));
        fs::create_dir(&root)?;
        let zip = root.join("archive.zip");
        let out = root.join("out");
        for (a, b) in [
            ("a", "a/b"),
            ("a/b", "a"),
            ("a/B", "a/b"),
            ("a", "a//b"),
            ("a", "a/./b"),
            ("a", "com1.txt"),
        ] {
            make_zip_files(&zip, &[(a, b"a"), (b, b"b")])?;
            assert!(extract_zip_safe(&zip, &out).is_err());
            assert!(!out.exists());
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn zip_copy_checks_cancellation_and_real_bytes_before_write() {
        let aborted = AtomicBool::new(false);
        for (declared, mut budget) in [(2, 3), (3, 2), (4, 4)] {
            let mut bytes = Vec::new();
            assert!(
                copy_entry(
                    &mut &b"abc"[..],
                    &mut bytes,
                    declared,
                    &mut budget,
                    &aborted,
                    &mut [0; 4]
                )
                .is_err()
            );
            if declared <= 3 {
                assert!(bytes.is_empty());
            }
        }
        aborted.store(true, Ordering::Release);
        let mut bytes = Vec::new();
        let mut budget = 3;
        assert!(
            copy_entry(
                &mut &b"abc"[..],
                &mut bytes,
                3,
                &mut budget,
                &aborted,
                &mut [0; 4]
            )
            .is_err()
        );
        assert!(bytes.is_empty());
    }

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
