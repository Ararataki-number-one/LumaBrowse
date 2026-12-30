use super::integrity::parse_sha256sums;
use super::policy::is_valid_sha256_hex;
use super::policy::validate_update_url;
use super::transport::build_updater_http_client;
use super::transport::fetch_text_limited;
use super::types::FALLBACK_GITHUB_RELEASE_URL;
use super::types::PRIMARY_MANIFEST_URL;
use super::types::UpdateManifest;
use super::types::{MAX_MANIFEST_BYTES, MAX_ZIP_EXTRACTED_BYTES, OFFICIAL_REPO_PREFIX};
use crate::core::vault::Result;
use serde_json::Value;
use std::path::Path;

fn release_version(version: &str) -> bool {
    fn identifier(part: &str) -> bool {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }
    fn number(part: &str) -> bool {
        !part.is_empty()
            && (part.len() == 1 || !part.starts_with('0'))
            && part.bytes().all(|b| b.is_ascii_digit())
            && part.parse::<u64>().is_ok()
    }
    let without_build = if let Some((base, build)) = version.split_once('+') {
        if !build.split('.').all(identifier) {
            return false;
        }
        base
    } else {
        version
    };
    let core = if let Some((base, pre)) = without_build.split_once('-') {
        if !pre
            .split('.')
            .all(|id| identifier(id) && (!id.bytes().all(|b| b.is_ascii_digit()) || number(id)))
        {
            return false;
        }
        base
    } else {
        without_build
    };
    core.split('.').count() == 3 && core.split('.').all(number)
}

pub(super) fn parse_manifest(raw: &str, allow_test_loopback: bool) -> Result<UpdateManifest> {
    if raw.len() > MAX_MANIFEST_BYTES {
        return Err("更新清单响应体积超出安全上限".into());
    }
    validate_manifest(serde_json::from_str(raw)?, allow_test_loopback)
}

pub(super) fn validate_manifest(
    mut m: UpdateManifest,
    allow_test_loopback: bool,
) -> Result<UpdateManifest> {
    if let Some(version) = m.version.strip_prefix(['v', 'V']) {
        m.version = version.to_owned();
    }
    if m.version.len() > 64 || !release_version(&m.version) {
        return Err("更新清单缺少有效版本号".into());
    }
    if m.tag.is_empty() {
        m.tag = format!("v{}", m.version);
    }
    if m.tag.strip_prefix(['v', 'V']).unwrap_or(&m.tag) != m.version {
        return Err("更新清单版本与标签不一致".into());
    }
    if m.size_bytes > MAX_ZIP_EXTRACTED_BYTES {
        return Err("下载包尺寸超过安全上限".into());
    }
    m.sha256.make_ascii_lowercase();
    if m.sha256.len() != 64 || !is_valid_sha256_hex(&m.sha256) {
        return Err("更新清单缺少合法的 64 位 SHA-256 校验值".into());
    }
    let url = validate_update_url(&m.download_url, allow_test_loopback)?;
    // CDN hosts are redirect targets only. The original URL must identify
    // this repository's portable asset, including its exact release tag.
    if url.scheme() == "https"
        && (url.host_str() != Some("github.com")
            || url.path()
                != format!(
                    "{OFFICIAL_REPO_PREFIX}releases/download/{}/LumaBrowse-v{}-Windows-x64.zip",
                    m.tag, m.version
                ))
    {
        return Err("更新包网址与官方版本或标签不一致".into());
    }
    Ok(m)
}

pub(super) async fn fetch_manifest_from_github_api(
    client: &reqwest::Client,
) -> Result<UpdateManifest> {
    let raw = fetch_text_limited(
        client,
        FALLBACK_GITHUB_RELEASE_URL,
        false,
        Some("application/vnd.github+json"),
    )
    .await?;
    let json: Value = serde_json::from_str(&raw)?;
    let tag = json["tag_name"]
        .as_str()
        .ok_or("GitHub Release 缺少 tag_name")?
        .trim()
        .to_owned();
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    let published_at = json["published_at"].as_str().unwrap_or_default().to_owned();
    let notes = json["body"].as_str().unwrap_or_default().to_owned();
    let assets = json["assets"]
        .as_array()
        .ok_or("GitHub Release 缺少 assets 列表")?;

    let mut zip_asset: Option<(String, String, u64, String)> = None;
    let mut sums_url: Option<String> = None;

    for asset in assets {
        let name = asset["name"].as_str().unwrap_or_default();
        let dl = asset["browser_download_url"].as_str().unwrap_or_default();
        let size = asset["size"].as_u64().unwrap_or(0);
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("lumabrowse-v") && lower.ends_with("-windows-x64.zip") {
            let digest = asset["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            zip_asset = Some((name.to_owned(), dl.to_owned(), size, digest));
        } else if lower == "sha256sums.txt" {
            sums_url = Some(dl.to_owned());
        }
    }

    let (zip_name, download_url, size_bytes, mut sha256) =
        zip_asset.ok_or("GitHub Release 中未找到 LumaBrowse Windows x64 便携压缩包")?;

    if let Some(sums_dl) = sums_url
        && let Ok(sums_txt) = fetch_text_limited(client, &sums_dl, false, None).await
        && let Ok(parsed) = parse_sha256sums(&sums_txt)
        && let Some((hash, _)) = parsed.into_iter().find(|(_, fname)| {
            Path::new(fname)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&zip_name))
        })
    {
        if !sha256.is_empty() && !hash.eq_ignore_ascii_case(&sha256) {
            return Err("发布校验值与文件清单不一致".into());
        }
        sha256 = hash;
    }

    validate_manifest(
        UpdateManifest {
            version,
            tag,
            published_at,
            notes,
            download_url,
            sha256,
            size_bytes,
        },
        false,
    )
}

/// Dual-source update manifest fetcher:
/// 1. When `override_url` is provided (test/background loopback only), fetches from that URL.
/// 2. Otherwise tries static `raw.githubusercontent.com/.../updates/latest.json` first,
///    falling back to `api.github.com/.../releases/latest` + `SHA256SUMS.txt` on failure.
pub async fn fetch_update_manifest(override_url: Option<&str>) -> Result<UpdateManifest> {
    let (client, _bridge) = build_updater_http_client(12, Some(20))?;

    if let Some(custom_url) = override_url {
        let raw = fetch_text_limited(&client, custom_url, true, None).await?;
        return parse_manifest(&raw, true);
    }

    match fetch_text_limited(&client, PRIMARY_MANIFEST_URL, false, None).await {
        Ok(raw) => match parse_manifest(&raw, false) {
            Ok(valid_manifest) => Ok(valid_manifest),
            Err(primary_parse_err) => {
                // Fall back to GitHub Releases API
                fetch_manifest_from_github_api(&client)
                    .await
                    .map_err(|api_err| {
                        format!("主更新源解析失败（{primary_parse_err}），备用 GitHub API 也失败（{api_err}）").into()
                    })
            }
        },
        Err(primary_err) => fetch_manifest_from_github_api(&client)
            .await
            .map_err(|api_err| {
                format!("检查更新失败（主源：{primary_err}；备用源：{api_err}）").into()
            }),
    }
}
