use super::policy::is_valid_sha256_hex;
use crate::core::vault::Result;
use sha2::Digest;
use sha2::Sha256;
use std::fs::File;
use std::io::BufReader;
use std::io::Read;
use std::path::Path;

/// Parses `<sha256>  <path>` / `<sha256> *<path>` lines from `SHA256SUMS.txt`.
pub fn parse_sha256sums(text: &str) -> Result<Vec<(String, String)>> {
    let mut entries = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
        let rest = parts
            .next()
            .unwrap_or_default()
            .trim()
            .trim_start_matches('*')
            .trim();
        if !is_valid_sha256_hex(&hash) || rest.is_empty() {
            return Err(format!("SHA256SUMS.txt 包含无效格式行：{line}").into());
        }
        entries.push((hash, rest.to_owned()));
    }
    if entries.is_empty() {
        return Err("SHA256SUMS.txt 不包含任何有效校验条目".into());
    }
    Ok(entries)
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(65536, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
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
