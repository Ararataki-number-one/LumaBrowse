//! Per-profile ProxyBridge rule engine:
//! - Zero-OS-pollution custom Hosts mapping (`domain -> target_ip`)
//! - Domain & built-in tracker/ad blocking (HTTP + HTTPS CONNECT)
//! - Direct HTTP response mocking (`status`, `content-type`, `body`)
//! - Bounded 100-entry in-memory request capture log (never written to disk)
use serde::Serialize;

pub const BUILTIN_TRACKER_DOMAINS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "google-analytics.com",
    "googletagmanager.com",
    "adservice.google.com",
    "connect.facebook.net",
    "analytics.tiktok.com",
    "bat.bing.com",
    "hotjar.com",
    "mixpanel.com",
    "segment.io",
    "sentry.io",
    "clarity.ms",
    "hm.baidu.com",
    "cnzz.com",
    "umeng.com",
];

#[derive(Clone, Debug, Default)]
pub struct HostRule {
    pub host: String,
    pub target: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HttpMockRule {
    pub url_pattern: String,
    pub status: u16,
    pub content_type: String,
    pub body: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RuleSet {
    pub enabled: bool,
    pub block_trackers: bool,
    pub block_domains: Vec<String>,
    pub hosts: Vec<HostRule>,
    pub mocks: Vec<HttpMockRule>,
    pub capture_requests: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkLogEntry {
    pub id: u64,
    pub at: u64,
    pub method: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub action: String,
    pub detail: String,
}

pub fn host_matches(host: &str, pattern: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let p = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || p.is_empty() {
        return false;
    }
    if let Some(suffix) = p.strip_prefix("*.") {
        h == suffix || h.ends_with(&format!(".{suffix}"))
    } else {
        h == p || h.ends_with(&format!(".{p}"))
    }
}

impl RuleSet {
    pub fn matched_block(&self, host: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }
        for pat in &self.block_domains {
            if host_matches(host, pat) {
                return Some(format!("domain:{pat}"));
            }
        }
        if self.block_trackers {
            for &tracker in BUILTIN_TRACKER_DOMAINS {
                if host_matches(host, tracker) {
                    return Some(format!("tracker:{tracker}"));
                }
            }
        }
        None
    }

    pub fn matched_host_override(&self, host: &str) -> Option<&str> {
        if !self.enabled {
            return None;
        }
        for rule in &self.hosts {
            if rule.enabled && host_matches(host, &rule.host) {
                return Some(rule.target.as_str());
            }
        }
        None
    }

    pub fn matched_mock(&self, host: &str, origin_path: &str) -> Option<&HttpMockRule> {
        if !self.enabled || self.mocks.is_empty() {
            return None;
        }
        let full = format!("{host}{origin_path}");
        let full_lower = full.to_ascii_lowercase();
        self.mocks.iter().find(|m| {
            m.enabled
                && !m.url_pattern.is_empty()
                && full_lower.contains(&m.url_pattern.to_ascii_lowercase())
        })
    }
}

pub fn format_mock_http_response(rule: &HttpMockRule) -> Vec<u8> {
    let status = if (100..=599).contains(&rule.status) {
        rule.status
    } else {
        200
    };
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Mock",
    };
    let body = rule.body.as_bytes();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-LumaBrowse-Rule: mocked\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        rule.content_type,
        body.len()
    );
    let mut out = Vec::with_capacity(head.len() + body.len());
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(body);
    out
}

pub fn blocked_http_response(rule_detail: &str) -> Vec<u8> {
    let body = format!("Blocked by LumaBrowse ProxyBridge rule ({rule_detail})");
    format!(
        "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nX-LumaBrowse-Rule: blocked\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}
