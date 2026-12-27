//! 17-Provider Cloud Drive Link & Share-Code Smart Parser + Direct HTTP Prober (100% pure Rust).
use crate::core::{context::AppState, vault::Result};
use crate::extensions::hub::safe_component;
use crate::network::address::valid;
use crate::plugins::{build_cookie_header_for_url, start_profile_proxy_bridge};
use serde::Serialize;
use std::collections::HashSet;
use std::time::Duration;
use url::Url;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudWorkspaceDef {
    pub provider_id: &'static str,
    pub name: &'static str,
    pub home_url: &'static str,
    pub accent: &'static str,
    pub desc: &'static str,
}

pub fn builtin_cloud_workspaces() -> Vec<CloudWorkspaceDef> {
    vec![
        CloudWorkspaceDef {
            provider_id: "baidu",
            name: "百度网盘",
            home_url: "https://pan.baidu.com/",
            accent: "#2563EB",
            desc: "支持 pan.baidu.com 分享链接与 4 位提取码自动识别",
        },
        CloudWorkspaceDef {
            provider_id: "quark",
            name: "夸克网盘",
            home_url: "https://pan.quark.cn/",
            accent: "#4F46E5",
            desc: "高频极速资源转存，支持隔离窗持久登录",
        },
        CloudWorkspaceDef {
            provider_id: "aliyun",
            name: "阿里云盘",
            home_url: "https://www.alipan.com/",
            accent: "#6366F1",
            desc: "支持 alipan.com 与 aliyundrive.com 双域名识别",
        },
        CloudWorkspaceDef {
            provider_id: "pan123",
            name: "123云盘",
            home_url: "https://www.123pan.com/",
            accent: "#0EA5E9",
            desc: "支持 123pan / 123684 / 123865 / 123912 全镜像域名",
        },
        CloudWorkspaceDef {
            provider_id: "lanzou",
            name: "蓝奏云",
            home_url: "https://pc.woozooo.com/",
            accent: "#0284C7",
            desc: "自动识别全系 lanzou* 短链与访问密码",
        },
        CloudWorkspaceDef {
            provider_id: "pan115",
            name: "115网盘",
            home_url: "https://115.com/",
            accent: "#0D9488",
            desc: "大文件离线与隔离 Cookie 独立环境管理",
        },
        CloudWorkspaceDef {
            provider_id: "tianyi",
            name: "天翼云盘",
            home_url: "https://cloud.189.cn/",
            accent: "#EA580C",
            desc: "支持 cloud.189.cn 分享链接与访问码提取",
        },
        CloudWorkspaceDef {
            provider_id: "caiyun",
            name: "中国移动云盘",
            home_url: "https://yun.139.com/",
            accent: "#059669",
            desc: "支持 caiyun.139.com 与 yun.139.com 免限速工作区",
        },
        CloudWorkspaceDef {
            provider_id: "gdrive",
            name: "Google Drive",
            home_url: "https://drive.google.com/",
            accent: "#16A34A",
            desc: "海外团队协作盘，推荐绑定独立海外代理窗口",
        },
        CloudWorkspaceDef {
            provider_id: "onedrive",
            name: "OneDrive",
            home_url: "https://onedrive.live.com/",
            accent: "#0369A1",
            desc: "支持 1drv.ms / onedrive.live.com / SharePoint 链接",
        },
        CloudWorkspaceDef {
            provider_id: "terabox",
            name: "TeraBox",
            home_url: "https://www.terabox.com/",
            accent: "#2563EB",
            desc: "支持 terabox.com / 1024tera.com 海外大空间盘",
        },
        CloudWorkspaceDef {
            provider_id: "weiyun",
            name: "腾讯微云",
            home_url: "https://www.weiyun.com/",
            accent: "#0284C7",
            desc: "支持 share.weiyun.com 分享链接与密码提取",
        },
    ]
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCloudLink {
    pub id: String,
    pub raw_snippet: String,
    pub provider_id: String,
    pub provider_name: String,
    pub clean_url: String,
    pub extract_code: String,
    pub link_kind: String, // "cloud_share" | "direct_http" | "magnet"
    pub supports_direct_download: bool,
    pub home_url: String,
}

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

struct ProviderMatch {
    id: &'static str,
    name: &'static str,
    home: &'static str,
    is_cloud: bool,
}

fn classify_host(host_raw: &str) -> ProviderMatch {
    let h = host_raw.trim().to_ascii_lowercase();
    if h == "pan.baidu.com" || h == "yun.baidu.com" || h.ends_with(".pan.baidu.com") {
        return ProviderMatch {
            id: "baidu",
            name: "百度网盘",
            home: "https://pan.baidu.com/",
            is_cloud: true,
        };
    }
    if h == "pan.quark.cn" || h.ends_with(".quark.cn") {
        return ProviderMatch {
            id: "quark",
            name: "夸克网盘",
            home: "https://pan.quark.cn/",
            is_cloud: true,
        };
    }
    if h == "alipan.com"
        || h.ends_with(".alipan.com")
        || h == "aliyundrive.com"
        || h.ends_with(".aliyundrive.com")
    {
        return ProviderMatch {
            id: "aliyun",
            name: "阿里云盘",
            home: "https://www.alipan.com/",
            is_cloud: true,
        };
    }
    if h == "123pan.com"
        || h.ends_with(".123pan.com")
        || h == "123pan.cn"
        || h.ends_with(".123pan.cn")
        || h == "123684.com"
        || h.ends_with(".123684.com")
        || h == "123865.com"
        || h.ends_with(".123865.com")
        || h == "123912.com"
        || h.ends_with(".123912.com")
    {
        return ProviderMatch {
            id: "pan123",
            name: "123云盘",
            home: "https://www.123pan.com/",
            is_cloud: true,
        };
    }
    if h.contains("lanzou") || h == "woozooo.com" || h.ends_with(".woozooo.com") {
        return ProviderMatch {
            id: "lanzou",
            name: "蓝奏云",
            home: "https://pc.woozooo.com/",
            is_cloud: true,
        };
    }
    if h == "drive.uc.cn" || h == "fast.uc.cn" {
        return ProviderMatch {
            id: "uc",
            name: "UC网盘",
            home: "https://drive.uc.cn/",
            is_cloud: true,
        };
    }
    if h == "115.com"
        || h.ends_with(".115.com")
        || h == "115cdn.com"
        || h.ends_with(".115cdn.com")
        || h == "anxia.com"
        || h.ends_with(".anxia.com")
    {
        return ProviderMatch {
            id: "pan115",
            name: "115网盘",
            home: "https://115.com/",
            is_cloud: true,
        };
    }
    if h == "cloud.189.cn" || h.ends_with(".189.cn") {
        return ProviderMatch {
            id: "tianyi",
            name: "天翼云盘",
            home: "https://cloud.189.cn/",
            is_cloud: true,
        };
    }
    if h == "caiyun.139.com" || h == "yun.139.com" || h.ends_with(".139.com") {
        return ProviderMatch {
            id: "caiyun",
            name: "中国移动云盘",
            home: "https://yun.139.com/",
            is_cloud: true,
        };
    }
    if h == "pan.xunlei.com" || h.ends_with(".xunlei.com") {
        return ProviderMatch {
            id: "xunlei",
            name: "迅雷云盘",
            home: "https://pan.xunlei.com/",
            is_cloud: true,
        };
    }
    if h == "mypikpak.com" || h.ends_with(".mypikpak.com") || h == "pikpak.me" {
        return ProviderMatch {
            id: "pikpak",
            name: "PikPak",
            home: "https://mypikpak.com/",
            is_cloud: true,
        };
    }
    if h.contains("ctfile")
        || h.ends_with("474b.com")
        || h.ends_with("545c.com")
        || h.ends_with("72k.us")
        || h.ends_with("tc5.us")
    {
        return ProviderMatch {
            id: "ctfile",
            name: "城通网盘",
            home: "https://www.ctfile.com/",
            is_cloud: true,
        };
    }
    if h == "cowtransfer.com" || h.ends_with(".cowtransfer.com") {
        return ProviderMatch {
            id: "cowtransfer",
            name: "奶牛快传",
            home: "https://cowtransfer.com/",
            is_cloud: true,
        };
    }
    if h == "wenshushu.cn" || h.ends_with(".wenshushu.cn") || h == "wss.ink" || h == "ws28.cn" {
        return ProviderMatch {
            id: "wenshushu",
            name: "文叔叔",
            home: "https://www.wenshushu.cn/",
            is_cloud: true,
        };
    }
    if h == "drive.google.com" || h == "docs.google.com" {
        return ProviderMatch {
            id: "gdrive",
            name: "Google Drive",
            home: "https://drive.google.com/",
            is_cloud: true,
        };
    }
    if h == "1drv.ms" || h == "onedrive.live.com" || h.ends_with(".sharepoint.com") {
        return ProviderMatch {
            id: "onedrive",
            name: "OneDrive",
            home: "https://onedrive.live.com/",
            is_cloud: true,
        };
    }
    if h == "mega.nz" || h == "mega.co.nz" {
        return ProviderMatch {
            id: "mega",
            name: "MEGA",
            home: "https://mega.nz/",
            is_cloud: true,
        };
    }
    if h == "terabox.com"
        || h.ends_with(".terabox.com")
        || h == "1024tera.com"
        || h.ends_with(".1024tera.com")
        || h == "teraboxapp.com"
        || h.ends_with(".teraboxapp.com")
        || h == "freeterabox.com"
        || h.ends_with(".freeterabox.com")
    {
        return ProviderMatch {
            id: "terabox",
            name: "TeraBox",
            home: "https://www.terabox.com/",
            is_cloud: true,
        };
    }
    if h == "weiyun.com" || h.ends_with(".weiyun.com") {
        return ProviderMatch {
            id: "weiyun",
            name: "腾讯微云",
            home: "https://www.weiyun.com/",
            is_cloud: true,
        };
    }
    ProviderMatch {
        id: "direct_http",
        name: "HTTP 直链",
        home: "",
        is_cloud: false,
    }
}

fn trim_url_trailing_junk(raw: &str) -> &str {
    raw.trim_end_matches(|c: char| {
        matches!(
            c,
            ',' | '.'
                | ';'
                | '!'
                | '?'
                | ')'
                | ']'
                | '}'
                | '"'
                | '\''
                | '，'
                | '。'
                | '；'
                | '！'
                | '？'
                | '）'
                | '】'
                | '》'
                | '」'
                | '`'
        )
    })
}

fn extract_code_from_text(text: &str) -> Option<String> {
    let markers = [
        "提取码",
        "访问码",
        "分享码",
        "取件码",
        "密码",
        "口令",
        "pwd",
        "passcode",
        "password",
        "code",
    ];
    let lower = text.to_ascii_lowercase();
    for marker in markers {
        // Search case-insensitively in ASCII or verbatim in UTF-8
        let search_haystack = if marker.is_ascii() { &lower } else { text };
        let mut offset = 0usize;
        while let Some(pos) = search_haystack[offset..].find(marker) {
            let after_byte = offset + pos + marker.len();
            let rest = text.get(after_byte..).unwrap_or("");
            let trimmed = rest.trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        ':' | '：' | '=' | '-' | '—' | '为' | '是' | '[' | '【' | '(' | '（'
                    )
            });
            let code: String = trimmed
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if (3..=12).contains(&code.len()) {
                return Some(code);
            }
            offset = after_byte;
        }
    }
    None
}

fn extract_code_from_url_query(parsed: &Url) -> Option<String> {
    for (k, v) in parsed.query_pairs() {
        let kl = k.to_ascii_lowercase();
        if matches!(
            kl.as_str(),
            "pwd" | "code" | "pass" | "password" | "accesscode"
        ) {
            let clean = v.trim();
            if (3..=12).contains(&clean.len()) && clean.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Some(clean.to_owned());
            }
        }
    }
    None
}

fn find_token_url_end(s: &str) -> usize {
    for (idx, ch) in s.char_indices() {
        if ch.is_whitespace()
            || matches!(
                ch,
                '"' | '\''
                    | '<'
                    | '>'
                    | '，'
                    | '。'
                    | '；'
                    | '！'
                    | '）'
                    | '】'
                    | '》'
                    | '「'
                    | '」'
                    | '（'
                    | '【'
            )
            || !ch.is_ascii()
        {
            return idx;
        }
    }
    s.len()
}

/// Smartly extracts all cloud drive links, extract codes, direct HTTP/HTTPS URLs, and magnet/ed2k links
/// from messy multi-line share text.
pub fn parse_cloud_share_text(raw_text: &str) -> Vec<ParsedCloudLink> {
    let lines: Vec<&str> = raw_text.lines().collect();
    let mut results = Vec::new();
    let mut seen = HashSet::new();

    for (line_idx, line) in lines.iter().enumerate() {
        let mut cursor = 0usize;
        let next_line = lines.get(line_idx + 1).copied().unwrap_or("");
        while cursor < line.len() {
            let slice = &line[cursor..];
            let next_hit = ["https://", "http://", "magnet:?", "ed2k://"]
                .iter()
                .filter_map(|scheme| slice.find(scheme).map(|pos| (pos, *scheme)))
                .min_by_key(|(pos, _)| *pos);
            let Some((pos, scheme)) = next_hit else {
                break;
            };
            let start = cursor + pos;
            let tail = &line[start..];
            let end_rel = find_token_url_end(tail);
            let raw_token = trim_url_trailing_junk(&tail[..end_rel]);
            cursor = start + end_rel.max(scheme.len());

            if raw_token.len() <= scheme.len() {
                continue;
            }
            if scheme == "magnet:?" || scheme == "ed2k://" {
                if !seen.insert(raw_token.to_owned()) {
                    continue;
                }
                let is_mag = scheme == "magnet:?";
                results.push(ParsedCloudLink {
                    id: format!("cl-{}", results.len() + 1),
                    raw_snippet: line.trim().chars().take(120).collect(),
                    provider_id: if is_mag {
                        "magnet".into()
                    } else {
                        "ed2k".into()
                    },
                    provider_name: if is_mag {
                        "磁力链接".into()
                    } else {
                        "ED2K 链接".into()
                    },
                    clean_url: raw_token.to_owned(),
                    extract_code: String::new(),
                    link_kind: "magnet".into(),
                    supports_direct_download: false,
                    home_url: String::new(),
                });
                continue;
            }

            if !valid(raw_token) {
                continue;
            }
            let Ok(parsed) = Url::parse(raw_token) else {
                continue;
            };
            let Some(host) = parsed.host_str() else {
                continue;
            };
            let clean_url = raw_token.to_owned();
            if !seen.insert(clean_url.clone()) {
                continue;
            }

            let provider = classify_host(host);
            let rest_of_line = &line[cursor..];
            let code = extract_code_from_url_query(&parsed)
                .or_else(|| extract_code_from_text(rest_of_line))
                .or_else(|| {
                    if !next_line.contains("http://")
                        && !next_line.contains("https://")
                        && !next_line.contains("magnet:?")
                    {
                        extract_code_from_text(next_line)
                    } else {
                        None
                    }
                })
                .unwrap_or_default();

            let link_kind = if provider.is_cloud {
                "cloud_share"
            } else {
                "direct_http"
            };

            results.push(ParsedCloudLink {
                id: format!("cl-{}", results.len() + 1),
                raw_snippet: line.trim().chars().take(120).collect(),
                provider_id: provider.id.to_owned(),
                provider_name: provider.name.to_owned(),
                clean_url,
                extract_code: code,
                link_kind: link_kind.to_owned(),
                supports_direct_download: !provider.is_cloud,
                home_url: provider.home.to_owned(),
            });
        }
    }
    results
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_17_cloud_drives_extract_codes_direct_http_and_magnet() {
        let sample = r#"
链接：https://pan.baidu.com/s/1AbCdEfGhIjK 提取码：xy9z 复制这段内容
夸克资源 https://pan.quark.cn/s/9876543210ab?pwd=qwer
阿里云盘：https://www.alipan.com/s/aliyun123
访问码: 8899
123云盘：https://www.123865.com/s/demo-123 密码：2026
蓝奏云 https://wwx.lanzoul.com/iAbC123de 密码:abcd
UC网盘 https://drive.uc.cn/s/ucdemo123
115网盘 https://115.com/s/sw3demo?password=a1b2
天翼云盘 https://cloud.189.cn/t/ty123456（访问码：4567）
移动云盘 https://caiyun.139.com/m/i?123456 提取码: m139
迅雷云盘 https://pan.xunlei.com/s/VNdemo123 提取码：xl88
PikPak https://mypikpak.com/s/VOdemo123
TeraBox https://www.terabox.com/s/1TeraDemo888 提取码：tb66
腾讯微云 https://share.weiyun.com/WyDemo999 密码：wy77
城通网盘 https://url01.ctfile.com/f/12345-67890 密码：6666
奶牛快传 https://cowtransfer.com/s/demo9988 取件码: 7788
文叔叔 https://www.wenshushu.cn/f/demo123
Google Drive https://drive.google.com/file/d/1ABC/view
OneDrive https://1drv.ms/u/s!demo123
MEGA https://mega.nz/file/demo#key123
直链软件 https://releases.example.com/archive/LumaBrowse-v3.1.0.zip
磁力测试 magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567
"#;
        let parsed = parse_cloud_share_text(sample);
        let by_id: std::collections::HashMap<&str, &ParsedCloudLink> =
            parsed.iter().map(|p| (p.provider_id.as_str(), p)).collect();

        for expected in [
            "baidu",
            "quark",
            "aliyun",
            "pan123",
            "lanzou",
            "uc",
            "pan115",
            "tianyi",
            "caiyun",
            "xunlei",
            "pikpak",
            "terabox",
            "weiyun",
            "ctfile",
            "cowtransfer",
            "wenshushu",
            "gdrive",
            "onedrive",
            "mega",
            "direct_http",
            "magnet",
        ] {
            assert!(
                by_id.contains_key(expected),
                "Missing expected provider '{expected}' in parsed results: {parsed:?}"
            );
        }

        assert_eq!(by_id["baidu"].extract_code, "xy9z");
        assert_eq!(by_id["quark"].extract_code, "qwer");
        assert_eq!(by_id["aliyun"].extract_code, "8899");
        assert_eq!(by_id["pan123"].extract_code, "2026");
        assert_eq!(by_id["lanzou"].extract_code, "abcd");
        assert_eq!(by_id["tianyi"].extract_code, "4567");
        assert_eq!(by_id["caiyun"].extract_code, "m139");
        assert_eq!(by_id["xunlei"].extract_code, "xl88");
        assert_eq!(by_id["terabox"].extract_code, "tb66");
        assert_eq!(by_id["weiyun"].extract_code, "wy77");
        assert_eq!(by_id["ctfile"].extract_code, "6666");
        assert_eq!(by_id["cowtransfer"].extract_code, "7788");
        assert!(by_id["direct_http"].supports_direct_download);
        assert_eq!(by_id["magnet"].link_kind, "magnet");

        // Verify path traversal & reserved filename sanitization
        assert_eq!(sanitize_filename("../../evil.exe"), "evil.exe");
        assert_eq!(sanitize_filename(".."), "download.bin");
        assert!(sanitize_filename("CON").starts_with("file_"));
    }
}
