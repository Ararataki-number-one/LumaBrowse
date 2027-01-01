use crate::core::{context::AppState, vault::Result};
use crate::extensions::hub::safe_component;
use crate::network::address::valid;
use crate::plugins::{build_cookie_header_for_url, start_profile_proxy_bridge};
use serde::Serialize;
use std::time::Duration;
use url::Url;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectLinkProbe {
    pub url: String,
    pub ok: bool,
    pub status: u16,
    pub file_name: String,
    pub content_length: Option<u64>,
    pub content_type: String,
    pub supports_range: bool,
    pub error: String,
}

pub fn sanitize_filename(name: &str) -> String {
    let base_name = name
        .trim()
        .rsplit(['/', '\\'])
        .find(|seg| !seg.trim().is_empty() && seg.trim() != "." && seg.trim() != "..")
        .unwrap_or("download.bin");
    let cleaned: String = base_name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    let candidate: String = if trimmed.is_empty() {
        "download.bin".to_owned()
    } else {
        trimmed.chars().take(140).collect()
    };
    if !safe_component(&candidate) {
        format!("file_{candidate}")
    } else {
        candidate
    }
}

pub fn filename_from_content_disposition(header_val: &str) -> Option<String> {
    for part in header_val.split(';') {
        let p = part.trim();
        if let Some(rest) = p
            .strip_prefix("filename*=")
            .or_else(|| p.strip_prefix("FILENAME*="))
        {
            let raw = rest.trim().trim_matches('"');
            let encoded = raw.rsplit('\'').next().unwrap_or(raw);
            let decoded = percent_decode(encoded);
            if !decoded.trim().is_empty() {
                return Some(sanitize_filename(&decoded));
            }
        }
    }
    for part in header_val.split(';') {
        let p = part.trim();
        if let Some(rest) = p
            .strip_prefix("filename=")
            .or_else(|| p.strip_prefix("FILENAME="))
        {
            let val = rest.trim().trim_matches('"');
            if !val.trim().is_empty() {
                return Some(sanitize_filename(val));
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn filename_from_url(url_str: &str) -> String {
    if let Ok(u) = Url::parse(url_str)
        && let Some(mut segs) = u.path_segments()
        && let Some(last) = segs.next_back()
        && !last.trim().is_empty()
    {
        return sanitize_filename(&percent_decode(last));
    }
    "download.bin".to_owned()
}

/// Probes a direct HTTP/HTTPS URL via the selected profile's ProxyBridge & Cookie jar.
pub async fn probe_direct_link(
    state: &AppState,
    url_str: &str,
    profile_id: u32,
) -> Result<DirectLinkProbe> {
    let url_clean = url_str.trim();
    if !valid(url_clean) {
        return Err("无效的直链地址（仅支持 http:// 或 https://）".into());
    }
    let (bridge, _) = start_profile_proxy_bridge(state, profile_id)?;
    let cookie_header = build_cookie_header_for_url(state, profile_id, url_clean);

    let proxy = reqwest::Proxy::all(bridge.local_url())?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36")
        .build()?;

    let mut req = client.head(url_clean);
    if let Some(ref ck) = cookie_header {
        req = req.header(reqwest::header::COOKIE, ck);
    }

    let resp = match req.send().await {
        Ok(r) if r.status().as_u16() != 405 && r.status().as_u16() != 403 => Ok(r),
        _ => {
            let mut get_req = client
                .get(url_clean)
                .header(reqwest::header::RANGE, "bytes=0-0");
            if let Some(ref ck) = cookie_header {
                get_req = get_req.header(reqwest::header::COOKIE, ck);
            }
            get_req.send().await
        }
    };

    let out = match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            let ok = (200..400).contains(&status);
            let cd_name = r
                .headers()
                .get(reqwest::header::CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok())
                .and_then(filename_from_content_disposition);
            let file_name = cd_name.unwrap_or_else(|| filename_from_url(r.url().as_str()));
            let total_from_range = r
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.rsplit_once('/'))
                .and_then(|(_, tot)| tot.trim().parse::<u64>().ok());
            let content_length = total_from_range.or_else(|| r.content_length());
            let content_type = r
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_owned();
            let supports_range = status == 206
                || r.headers()
                    .get(reqwest::header::ACCEPT_RANGES)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.eq_ignore_ascii_case("bytes"));
            DirectLinkProbe {
                url: url_clean.to_owned(),
                ok,
                status,
                file_name,
                content_length,
                content_type,
                supports_range,
                error: if ok {
                    String::new()
                } else {
                    format!("服务器返回 HTTP {status}")
                },
            }
        }
        Err(e) => DirectLinkProbe {
            url: url_clean.to_owned(),
            ok: false,
            status: 0,
            file_name: filename_from_url(url_clean),
            content_length: None,
            content_type: String::new(),
            supports_range: false,
            error: format!("直链探测失败：{e}"),
        },
    };
    drop(bridge);
    Ok(out)
}
