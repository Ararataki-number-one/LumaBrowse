//! The partial file belongs to one transfer, independently of the suggested output name.
use crate::core::{paths, storage::atomic_write, vault::Result};
use reqwest::header::{CONTENT_ENCODING, CONTENT_RANGE, ETAG, HeaderMap};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Seek, SeekFrom},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub(super) struct Partial {
    pub path: PathBuf,
    validator: PathBuf,
}

impl Partial {
    pub fn new(dir: &Path, id: &str, profile: u32, url: &str) -> Self {
        let key = Sha256::new()
            .chain_update(profile.to_le_bytes())
            .chain_update(id.len().to_le_bytes())
            .chain_update(id.as_bytes())
            .chain_update(url.as_bytes())
            .finalize();
        Self {
            path: dir.join(format!(".http-{key:x}.luma.part")),
            validator: dir.join(format!(".http-{key:x}.validator")),
        }
    }

    pub fn offset(&self) -> Result<u64> {
        paths::plain_or_absent(&self.path)?;
        paths::plain_or_absent(&self.validator)?;
        match fs::metadata(&self.path) {
            Ok(m) if m.is_file() => Ok(m.len()),
            Ok(_) => Err("下载分片不是普通文件".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(e.into()),
        }
    }

    pub fn clear_validator(&self) {
        let _ = fs::remove_file(&self.validator);
    }

    pub fn discard(&self) {
        let _ = fs::remove_file(&self.path);
        self.clear_validator();
    }

    // Store no URL or server-supplied token. Reuse a prefix only when the
    // validator for this representation matches. Without a validator a later
    // attempt must restart rather than splice unrelated bytes.
    pub fn can_resume(&self, offset: u64) -> Result<bool> {
        Ok(offset > 0 && paths::read_optional(&self.validator, 32)?.is_some_and(|v| v.len() == 32))
    }

    pub fn open(
        &self,
        headers: &HeaderMap,
        final_url: &str,
        total: Option<u64>,
        offset: u64,
        resume: bool,
    ) -> Result<File> {
        let validator = representation(headers, final_url, total);
        if resume {
            let expected = paths::read_optional(&self.validator, 32)?;
            if validator.is_none() || validator.as_deref() != expected.as_deref() {
                self.discard();
                return Err("远端文件已变更，请重新开始下载".into());
            }
        } else {
            self.discard();
            // Never mix a newly created file with an old validator that
            // could not be unlinked (for example, a read-only sidecar).
            if self.validator.try_exists()? {
                return Err("旧下载分片标记无法清理".into());
            }
        }
        // The opened handle must still refer to a regular file and hold the
        // entire exclusive write lease. Never follow a substituted junction.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(!resume)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)?;
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.file_attributes() & 0x400 != 0
            || meta.len() != if resume { offset } else { 0 }
        {
            return Err("下载分片长度或类型发生变化".into());
        }
        if resume {
            file.seek(SeekFrom::Start(offset))?;
        } else if let Some(v) = validator {
            atomic_write(&self.validator, &v)?;
        }
        Ok(file)
    }
}

fn identity_encoded(headers: &HeaderMap) -> bool {
    let all = headers.get_all(CONTENT_ENCODING);
    let mut values = all.iter();
    values
        .next()
        .is_none_or(|v| v.as_bytes().eq_ignore_ascii_case(b"identity"))
        && values.next().is_none()
}

fn representation(headers: &HeaderMap, final_url: &str, total: Option<u64>) -> Option<Vec<u8>> {
    // Entity tags are scoped to the selected resource. A redirect target can
    // change even when its server happens to generate the same tag. A weak
    // tag or Last-Modified alone cannot identify byte-for-byte prefixes.
    let total = total?;
    if !identity_encoded(headers) || headers.get_all(ETAG).iter().count() != 1 {
        return None;
    }
    let raw = headers.get(ETAG)?.as_bytes();
    let tag = raw.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    if tag.iter().any(|&c| c <= 0x20 || c == b'"' || c == 0x7f) {
        return None;
    }
    Some(
        Sha256::new()
            .chain_update(total.to_le_bytes())
            .chain_update(final_url.len().to_le_bytes())
            .chain_update(final_url.as_bytes())
            .chain_update(tag)
            .finalize()
            .to_vec(),
    )
}

pub(super) fn expected_length(
    status: u16,
    headers: &HeaderMap,
    offset: u64,
    length: Option<u64>,
) -> Result<Option<u64>> {
    if status == 200 && !headers.contains_key(CONTENT_RANGE) {
        return Ok(length);
    }
    let bad = "服务器返回的续传范围无效";
    if status != 206
        || offset == 0
        || headers.get_all(CONTENT_RANGE).iter().count() != 1
        || !identity_encoded(headers)
    {
        return Err(bad.into());
    }
    fn number(raw: &str) -> Option<u64> {
        if raw.is_empty() || !raw.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        raw.parse().ok()
    }
    let (unit, range) = headers
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().split_once(' '))
        .ok_or(bad)?;
    let (span, total) = range.trim_start().split_once('/').ok_or(bad)?;
    let (first, last) = span.split_once('-').ok_or(bad)?;
    let total = number(total).ok_or(bad)?;
    if !unit.eq_ignore_ascii_case("bytes")
        || number(first) != Some(offset)
        || total <= offset
        || number(last).and_then(|n| n.checked_add(1)) != Some(total)
        || length.is_some_and(|n| n != total - offset)
    {
        return Err(bad.into());
    }
    Ok(Some(total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn range_must_cover_exactly_the_requested_suffix() {
        let mut h = HeaderMap::new();
        assert_eq!(expected_length(200, &h, 7, Some(10)).unwrap(), Some(10));
        assert!(expected_length(206, &h, 7, None).is_err());
        for invalid in [
            "bytes 6-9/10",
            "bytes 7-8/10",
            "bytes 7-9/*",
            "bytes 7-9/9",
            "bytes 7-18446744073709551615/10",
            "bytes +7-9/10",
            "items 7-9/10",
        ] {
            h.insert(CONTENT_RANGE, invalid.parse().unwrap());
            assert!(expected_length(206, &h, 7, None).is_err());
        }
        h.insert(CONTENT_RANGE, "bytes 7-9/10".parse().unwrap());
        assert_eq!(expected_length(206, &h, 7, Some(3)).unwrap(), Some(10));
        assert!(expected_length(206, &h, 7, Some(2)).is_err());
        assert!(expected_length(206, &h, 0, Some(10)).is_err());
        h.append(CONTENT_RANGE, "bytes 7-9/10".parse().unwrap());
        assert!(expected_length(206, &h, 7, Some(3)).is_err());
    }

    #[test]
    fn partial_files_are_scoped_and_require_matching_validators() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root)?;
        let part = Partial::new(&root, "../other", 1, "https://example.org/a");
        assert_eq!(part.path.parent(), Some(root.as_path()));
        assert_ne!(
            part.path,
            Partial::new(&root, "../other", 2, "https://example.org/a").path
        );
        assert_ne!(
            part.path,
            Partial::new(&root, "../other", 1, "https://example.org/b").path
        );
        assert_ne!(
            part.path,
            Partial::new(&root, "other", 1, "https://example.org/a").path
        );
        let old = root.join("other.luma.part");
        fs::write(&old, b"keep")?;
        let mut h = HeaderMap::new();
        let url = "https://cdn.example.org/a";
        part.open(&h, url, Some(6), 0, false)?.write_all(b"old")?;
        assert!(!part.can_resume(3)?);
        h.insert(
            reqwest::header::LAST_MODIFIED,
            "Wed, 14 Dec 2022 14:00:00 GMT".parse()?,
        );
        h.insert(ETAG, "W/\"v1\"".parse()?);
        assert!(representation(&h, url, Some(6)).is_none());
        h.insert(ETAG, "\"v1\"".parse()?);
        assert!(representation(&h, url, None).is_none());
        part.open(&h, url, Some(6), 0, false)?.write_all(b"abc")?;
        assert!(
            part.open(&h, "https://cdn.example.org/b", Some(6), 3, true)
                .is_err()
        );
        part.open(&h, url, Some(6), 0, false)?.write_all(b"abc")?;
        assert!(part.open(&h, url, Some(7), 3, true).is_err());
        part.open(&h, url, Some(6), 0, false)?.write_all(b"abc")?;
        assert!(part.can_resume(3)?);
        h.insert(ETAG, "\"v2\"".parse()?);
        assert!(part.open(&h, url, Some(6), 3, true).is_err());
        assert!(!part.path.exists());
        assert_eq!(fs::read(old)?, b"keep");
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
