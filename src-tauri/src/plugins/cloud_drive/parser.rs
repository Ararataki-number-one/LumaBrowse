use super::catalog::classify_host;
use crate::network::address::valid;
use serde::Serialize;
use std::collections::HashSet;
use url::Url;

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
