use super::types::OFFICIAL_API_PREFIX;
use super::types::OFFICIAL_REPO_PREFIX;
use crate::core::vault::Result;
use url::Url;

/// Validates a URL against LumaBrowse's strict official HTTPS domain & path whitelist.
/// Only allows `http://127.0.0.1:<port>/...` when `allow_test_loopback == true`.
pub fn validate_update_url(raw: &str, allow_test_loopback: bool) -> Result<Url> {
    validate_raw_path(raw)?;
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| "更新地址格式无效")?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("更新地址不允许包含认证凭据".into());
    }
    let host = parsed
        .host_str()
        .ok_or("更新地址缺少主机名")?
        .to_ascii_lowercase();
    if allow_test_loopback
        && trimmed.starts_with("http://127.0.0.1:")
        && parsed.scheme() == "http"
        && host == "127.0.0.1"
        && parsed.port().is_some_and(|p| p != 0)
    {
        return Ok(parsed);
    }
    if parsed.port().is_some() || parsed.scheme() != "https" {
        return Err("更新地址必须使用标准 HTTPS 端口".into());
    }
    let path = parsed.path();
    let allowed = match host.as_str() {
        "github.com" | "raw.githubusercontent.com" => path.starts_with(OFFICIAL_REPO_PREFIX),
        "api.github.com" => path.starts_with(OFFICIAL_API_PREFIX),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => true,
        _ => false,
    };
    if !allowed {
        return Err(format!("安全策略拦截：拒绝非官方更新域名或路径（{host}）").into());
    }
    Ok(parsed)
}

// Inspect redirect text before URL resolution can normalize dot segments.
pub(super) fn validate_raw_path(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    let path = trimmed.split(['?', '#']).next().unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    if raw != trimmed
        || raw.chars().any(char::is_control)
        || path.contains('\\')
        || path.split('/').any(|s| matches!(s, "." | ".."))
        || ["%2e", "%2f", "%5c", "%00", "%25"]
            .iter()
            .any(|part| lower.contains(part))
    {
        return Err("更新地址路径无效".into());
    }
    Ok(())
}

pub(super) fn is_valid_sha256_hex(s: &str) -> bool {
    let clean = s.trim();
    clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit())
}
