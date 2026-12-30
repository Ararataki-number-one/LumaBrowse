//! Official yt-dlp release assets. Validate every redirect and fail closed
//! unless the exact executable has one unambiguous checksum.
use crate::core::Result;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};
use url::Url;

pub(super) const FILE: &str = "yt-dlp.exe";
const MANIFEST: &str = "SHA2-256SUMS";
pub(super) const MAX_EXECUTABLE: u64 = 128 * 1024 * 1024;
const ASSET_ROOT: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";

fn allowed(url: &Url, name: &str) -> bool {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    match url.host_str() {
        Some("github.com") => {
            if url.query().is_some() {
                return false;
            }
            if url.as_str() == format!("{ASSET_ROOT}{name}") {
                return true;
            }
            url.path()
                .strip_prefix("/yt-dlp/yt-dlp/releases/download/")
                .and_then(|path| path.split_once('/'))
                .is_some_and(|(version, file)| {
                    !version.is_empty()
                        && version
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                        && file == name
                })
        }
        Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com") => {
            url.path().starts_with("/github-production-release-asset/")
        }
        _ => false,
    }
}

pub(super) fn validate_url(override_url: Option<&str>) -> Result<()> {
    if let Some(value) = override_url.map(str::trim).filter(|v| !v.is_empty())
        && value != format!("{ASSET_ROOT}{FILE}")
    {
        return Err("仅允许官方 yt-dlp 发行地址".into());
    }
    Ok(())
}

pub(super) async fn download(client: &reqwest::Client, name: &str) -> Result<reqwest::Response> {
    let mut url = Url::parse(&format!("{ASSET_ROOT}{name}"))?;
    for _ in 0..6 {
        if !allowed(&url, name) {
            break;
        }
        let response = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| e.without_url())?;
        if response.status() == reqwest::StatusCode::OK {
            return Ok(response);
        }
        if !response.status().is_redirection() {
            return Err(format!("yt-dlp 下载失败，HTTP {}", response.status().as_u16()).into());
        }
        url = url.join(
            response
                .headers()
                .get(reqwest::header::LOCATION)
                .ok_or("缺少跳转地址")?
                .to_str()?,
        )?;
    }
    Err("yt-dlp 下载地址未通过验证".into())
}

fn checksum(raw: &[u8]) -> Result<String> {
    let mut expected = None;
    for line in std::str::from_utf8(raw)?.lines() {
        let mut fields = line.split_whitespace();
        let Some(digest) = fields.next() else {
            continue;
        };
        let Some(file) = fields.next() else { continue };
        let file = file.strip_prefix('*').unwrap_or(file);
        if file.strip_prefix("./").unwrap_or(file) != FILE {
            continue;
        }
        if expected.is_some()
            || fields.next().is_some()
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("yt-dlp 校验清单无效".into());
        }
        expected = Some(digest.to_ascii_lowercase());
    }
    expected.ok_or_else(|| "未找到 yt-dlp.exe 校验值".into())
}

pub(super) async fn expected_hash(client: &reqwest::Client) -> Result<String> {
    let bytes = crate::sync::bounded::http(download(client, MANIFEST).await?, 256 * 1024).await?;
    checksum(&bytes)
}

pub(super) fn verify(
    file: &mut File,
    expected: &str,
    received: u64,
    total: Option<u64>,
) -> Result<()> {
    if !(68..=MAX_EXECUTABLE).contains(&received)
        || total.is_some_and(|n| n != received)
        || file.metadata()?.len() != received
    {
        return Err("yt-dlp 文件长度无效".into());
    }
    file.rewind()?;
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)?;
    let offset = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if &dos[..2] != b"MZ" || offset < 64 || offset > received - 4 {
        return Err("yt-dlp 文件头无效".into());
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut pe = [0; 4];
    file.read_exact(&mut pe)?;
    if pe != *b"PE\0\0" {
        return Err("yt-dlp PE 标记无效".into());
    }
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    let mut bytes = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > received {
            return Err("yt-dlp 文件长度变化".into());
        }
        hash.update(&buf[..n]);
    }
    if bytes != received || format!("{:x}", hash.finalize()) != expected {
        return Err("yt-dlp SHA-256 校验失败，已保留原版本".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn release_redirects_and_checksum_are_bound_to_exact_asset() -> Result<()> {
        assert!(allowed(&Url::parse(&format!("{ASSET_ROOT}{FILE}"))?, FILE));
        assert!(allowed(
            &Url::parse(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.01.01/yt-dlp.exe"
            )?,
            FILE
        ));
        assert!(allowed(
            &Url::parse(
                "https://release-assets.githubusercontent.com/github-production-release-asset/1234/file?token=demo"
            )?,
            FILE
        ));
        for url in [
            "http://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
            "https://github.com/another/repo/releases/latest/download/yt-dlp.exe",
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/evil.exe",
            "https://github.com.example.org/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
            "http://127.0.0.1/file.exe",
        ] {
            assert!(!allowed(&Url::parse(url)?, FILE));
            assert!(validate_url(Some(url)).is_err());
        }
        let digest = "a".repeat(64);
        let line = format!("{digest}  yt-dlp.exe\n");
        assert_eq!(checksum(line.as_bytes())?, digest);
        assert!(checksum(line.repeat(2).as_bytes()).is_err());
        assert!(checksum(format!("{digest}  other.exe").as_bytes()).is_err());
        assert!(checksum(b"xx yt-dlp.exe").is_err());
        Ok(())
    }

    #[test]
    fn staged_file_must_match_size_header_and_digest() -> Result<()> {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut f = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let mut bytes = [0u8; 128];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..68].copy_from_slice(b"PE\0\0");
        f.write_all(&bytes)?;
        let digest = format!("{:x}", Sha256::digest(bytes));
        verify(&mut f, &digest, 128, Some(128))?;
        assert!(verify(&mut f, &digest, 128, Some(129)).is_err());
        assert!(verify(&mut f, &"0".repeat(64), 128, None).is_err());
        f.rewind()?;
        f.write_all(b"XX")?;
        assert!(verify(&mut f, &digest, 128, None).is_err());
        drop(f);
        std::fs::remove_file(path)?;
        Ok(())
    }
}
