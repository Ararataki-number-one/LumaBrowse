//! URL validation, canonical proxy parsing, masked display, and multi-format smart proxy paste parser.
use crate::core::Result;
use serde::Serialize;
use url::Url;

pub const MAX_URL: usize = 16_384;

pub fn web_url(s: &str) -> Result<Url> {
    if s.len() > MAX_URL || s.contains(['\\', '\0', '\n', '\r', '\t']) {
        return Err("网址太长或包含不支持的字符".into());
    }
    let (scheme, rest) = s
        .split_once("://")
        .ok_or("网址需以 https:// 或 http:// 开头")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        || rest.starts_with('/')
        || rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .contains('@')
    {
        return Err("仅支持不含账号密码的 HTTP 或 HTTPS 网址".into());
    }
    let url = Url::parse(s).map_err(|_| "无效的网址")?;
    if !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port() == Some(0)
    {
        return Err("请检查网址的主机、端口和用户信息".into());
    }
    Ok(url)
}

pub fn valid(s: &str) -> bool {
    web_url(s).is_ok()
}

/// Never infer route identity from a display label. Two credentials on
/// one endpoint can select different exits with unrelated metadata.
pub(crate) fn same_route(bound: &str, selected: &str) -> bool {
    !bound.is_empty() && bound == selected
}

const PROXY_ERROR: &str =
    "代理格式为 http://[用户名:密码@]主机:端口 或 socks5://[用户名:密码@]主机:端口";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyParts {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub host_port: String,
    pub credentials: Option<(String, String)>,
}

impl Drop for ProxyParts {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.credentials.zeroize();
    }
}
fn decode_credential(raw: &str, socks: bool) -> Result<String> {
    let mut bytes = raw.bytes();
    let mut decoded = zeroize::Zeroizing::new(Vec::with_capacity(raw.len()));
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let mut hex = || {
                bytes
                    .next()
                    .and_then(|c| (c as char).to_digit(16))
                    .ok_or(PROXY_ERROR)
            };
            (hex()? * 16 + hex()?) as u8
        } else {
            b
        });
    }
    let value = std::str::from_utf8(&decoded).map_err(|_| PROXY_ERROR)?;
    if value.is_empty()
        || value.chars().count() > 128
        || (socks && value.len() > u8::MAX as usize)
        || value.contains(char::is_control)
        || value.contains(char::is_whitespace)
    {
        return Err(PROXY_ERROR.into());
    }
    Ok(value.to_owned())
}

fn encode_credential(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Includes decoded secrets. Never pass returned credentials to UI/DOM/logs.
pub fn proxy_parts(s: &str) -> Result<Option<ProxyParts>> {
    if s.is_empty() {
        return Ok(None);
    }
    if s.chars().count() > 300 || s.contains(char::is_whitespace) || s.contains(char::is_control) {
        return Err(PROXY_ERROR.into());
    }
    let (scheme, endpoint) = s.split_once("://").ok_or(PROXY_ERROR)?;
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "socks5") || endpoint.contains(['/', '\\', '?', '#']) {
        return Err(PROXY_ERROR.into());
    }
    let (credentials, hostport) = if let Some((auth, hp)) = endpoint.rsplit_once('@') {
        if auth.contains('@') {
            return Err(PROXY_ERROR.into());
        }
        let socks = scheme == "socks5";
        let (user, pass) = auth.split_once(':').ok_or(PROXY_ERROR)?;
        let user = decode_credential(user, socks)?;
        if user.contains(':') {
            return Err(PROXY_ERROR.into());
        }
        (Some((user, decode_credential(pass, socks)?)), hp)
    } else {
        (None, endpoint)
    };
    let mut credentials = zeroize::Zeroizing::new(credentials);
    let explicit = hostport
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()));
    if (!explicit && (scheme == "socks5" || credentials.is_some()))
        || hostport.ends_with(':')
        || hostport.contains('%')
    {
        return Err(PROXY_ERROR.into());
    }
    let u = Url::parse(&format!("http://{hostport}/")).map_err(|_| PROXY_ERROR)?;
    let host = u.host_str().ok_or(PROXY_ERROR)?;
    if !host.starts_with('[')
        && (host.len() > 254
            || host
                .strip_suffix('.')
                .unwrap_or(host)
                .split('.')
                .any(|part| {
                    part.is_empty()
                        || part.len() > 63
                        || part.starts_with('-')
                        || part.ends_with('-')
                        || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }))
    {
        return Err(PROXY_ERROR.into());
    }
    let port = u
        .port_or_known_default()
        .filter(|n| *n > 0)
        .ok_or(PROXY_ERROR)?;
    Ok(Some(ProxyParts {
        scheme,
        host: host.trim_matches(['[', ']']).into(),
        port,
        host_port: format!("{host}:{port}"),
        credentials: credentials.take(),
    }))
}

pub fn mask_proxy(s: &str) -> String {
    proxy_endpoint(s)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "direct".into())
}
pub fn proxy_endpoint(s: &str) -> Result<String> {
    Ok(proxy_parts(s)?
        .map(|p| format!("{}://{}", p.scheme, p.host_port))
        .unwrap_or_default())
}

pub fn proxy_arg(s: &str) -> Result<String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    Ok(format!("--proxy-server={}", proxy_endpoint(s)?))
}

pub fn proxy_credentials(s: &str) -> Result<Option<(String, String)>> {
    Ok(proxy_parts(s)?.and_then(|mut p| p.credentials.take()))
}

pub fn proxy_has_auth(s: &str) -> bool {
    matches!(proxy_parts(s),Ok(Some(p)) if p.credentials.is_some())
}

pub fn proxy_display(s: &str) -> String {
    let Ok(Some(p)) = proxy_parts(s) else {
        return String::new();
    };
    let auth = if p.credentials.is_some() {
        " (已认证)"
    } else {
        ""
    };
    format!("{} · {}{auth}", p.scheme.to_ascii_uppercase(), p.host_port)
}

/// Stable masked key for referencing a proxy probe without exposing raw credentials.
pub fn proxy_probe_key(s: &str) -> String {
    if s.is_empty() {
        return "direct".into();
    }
    proxy_display(s)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedProxyPreview {
    pub raw: String,
    pub valid: bool,
    pub name: String,
    pub normalized: String,
    pub display: String,
    pub scheme: String,
    pub has_auth: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Intelligently parses a single line in any common proxy format:
/// - `name|http://user:pass@host:port`
/// - `http://user:pass@host:port` / `socks5://...` / `socks5h://...`
/// - `host:port:user:pass` (default http, or prefixed with `socks5:`)
/// - `user:pass@host:port`
/// - `host:port`
pub fn normalize_proxy_line(line: &str) -> Result<(String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err("代理行为空".into());
    }
    let (custom_name, body) = if let Some((n, rest)) = trimmed.split_once('|') {
        (n.trim().to_owned(), rest.trim())
    } else {
        (String::new(), trimmed)
    };

    let normalized = if let Some(rest) = body
        .strip_prefix("socks5h://")
        .or_else(|| body.strip_prefix("SOCKS5H://"))
    {
        format!("socks5://{rest}")
    } else if body.contains("://") {
        body.to_owned()
    } else if let Some((_, hp)) = body.rsplit_once('@')
        && hp.contains(':')
    {
        // user:pass@host:port
        format!("http://{body}")
    } else {
        // Support host:port or host:port:user:pass or socks5:host:port:user:pass
        let parts: Vec<&str> = body.split(':').collect();
        match parts.as_slice() {
            [host, port] => format!("http://{host}:{port}"),
            [host, port, user, pass] => format!(
                "http://{}:{}@{host}:{port}",
                encode_credential(user),
                encode_credential(pass)
            ),
            [scheme, host, port]
                if matches!(scheme.to_ascii_lowercase().as_str(), "http" | "socks5") =>
            {
                format!("{}://{host}:{port}", scheme.to_ascii_lowercase())
            }
            [scheme, host, port, user, pass]
                if matches!(scheme.to_ascii_lowercase().as_str(), "http" | "socks5") =>
            {
                format!(
                    "{}://{}:{}@{host}:{port}",
                    scheme.to_ascii_lowercase(),
                    encode_credential(user),
                    encode_credential(pass)
                )
            }
            _ => return Err(PROXY_ERROR.into()),
        }
    };

    proxy_parts(&normalized)?;
    let name = if custom_name.is_empty() {
        proxy_display(&normalized).chars().take(40).collect()
    } else {
        custom_name.chars().take(40).collect()
    };
    Ok((name, normalized))
}

/// Parses multi-line paste input for preview UI. Never leaks plaintext credentials in `display` or `raw`.
pub fn smart_parse_proxies(raw_text: &str) -> Vec<ParsedProxyPreview> {
    raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(200)
        .map(|line| match normalize_proxy_line(line) {
            Ok((name, normalized)) => {
                let parts = proxy_parts(&normalized).ok().flatten();
                let display = proxy_display(&normalized);
                ParsedProxyPreview {
                    raw: display.clone(),
                    valid: true,
                    name,
                    normalized,
                    display,
                    scheme: parts.as_ref().map(|p| p.scheme.clone()).unwrap_or_default(),
                    has_auth: parts.is_some_and(|p| p.credentials.is_some()),
                    error: None,
                }
            }
            Err(err) => ParsedProxyPreview {
                raw: line.chars().take(24).collect::<String>() + "…",
                valid: false,
                name: String::new(),
                normalized: String::new(),
                display: String::new(),
                scheme: String::new(),
                has_auth: false,
                error: Some(err.to_string()),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_format_proxies_and_masks_credentials() {
        let cases = [
            ("127.0.0.1:8080", "http://127.0.0.1:8080", false),
            (
                "127.0.0.1:8080:alice:p@ss",
                "http://alice:p%40ss@127.0.0.1:8080",
                true,
            ),
            (
                "socks5:127.0.0.1:1080:bob:sec123",
                "socks5://bob:sec123@127.0.0.1:1080",
                true,
            ),
            (
                "alice:secret@proxy.example.com:3128",
                "http://alice:secret@proxy.example.com:3128",
                true,
            ),
            (
                "日本住宅|socks5h://u:p@jp.example.com:1080",
                "socks5://u:p@jp.example.com:1080",
                true,
            ),
        ];
        for (input, want, auth) in cases {
            let (_name, norm) = normalize_proxy_line(input).unwrap();
            assert_eq!(norm, want);
            assert_eq!(proxy_has_auth(&norm), auth);
            let display = proxy_display(&norm);
            assert!(!display.contains("secret") && !display.contains("sec123"));
        }
        let previews = smart_parse_proxies("日本节点|127.0.0.1:8080:u:topsecret\nbadline");
        assert_eq!(previews.len(), 2);
        assert!(previews[0].valid);
        assert_eq!(previews[0].name, "日本节点");
        assert!(!previews[0].display.contains("topsecret"));
        assert!(!previews[0].raw.contains("topsecret"));
        assert!(!previews[1].valid);
    }

    #[test]
    fn blocks_unsafe_urls() {
        assert!(valid("https://example.com/path"));
        assert!(valid("http://127.0.0.1:8080/"));
        for bad in [
            "javascript:alert(1)",
            "file:///C:/Windows/win.ini",
            "https://u:p@example.com/",
            "ftp://example.com/",
        ] {
            assert!(!valid(bad), "{bad}");
        }
    }
}
