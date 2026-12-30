//! Local isolated-browser startup dashboard (`工作台`) served safely on each profile's loopback
//! `ProxyBridge` with per-launch CSPRNG token authentication, zero external CDN dependencies,
//! and strict credential masking (proxy username/password NEVER enter `DashboardSnapshot`).
use crate::core::RecoverLock;
use crate::core::model::{Profile, Route};
use crate::network::{address, geo_policy::ProbeResult};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

const DASHBOARD_HTML_TEMPLATE: &str = include_str!("dashboard.html");

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintSummary {
    pub canvas: String,
    pub webgl: String,
    pub audio: String,
    pub client_rects: String,
    pub webrtc: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSnapshot {
    pub profile_id: u32,
    pub profile_code: String,
    pub name: String,
    pub project: String,
    pub tags: Vec<String>,
    pub note: String,
    pub os_label: String,
    pub kernel_label: String,
    pub kernel_version: String,
    pub proxy_mode: String,
    pub proxy_masked: String,
    pub configured_timezone: String,
    pub configured_languages: Vec<String>,
    pub fingerprint_mode: String,
    pub fp_summary: FingerprintSummary,
    pub cached_probe: Option<ProbeResult>,
    #[serde(default)]
    pub audit_score: u8,
    #[serde(default)]
    pub audit_grade: String,
    #[serde(default)]
    pub network_rules_summary: String,
}

pub type DashboardProbeFn = Arc<dyn Fn() -> (ProbeResult, Option<(String, String)>) + Send + Sync>;

#[derive(Clone)]
pub struct DashboardServerContext {
    pub token: String,
    pub snapshot: Arc<Mutex<DashboardSnapshot>>,
    pub probe_fn: DashboardProbeFn,
}

impl DashboardServerContext {
    pub fn new(snapshot: DashboardSnapshot, probe_fn: DashboardProbeFn) -> Self {
        Self {
            token: generate_dashboard_token(),
            snapshot: Arc::new(Mutex::new(snapshot)),
            probe_fn,
        }
    }

    /// Constant-time token verification to prevent timing leaks on the local loopback endpoint.
    pub fn verify_token(&self, candidate: &str) -> bool {
        let a = self.token.as_bytes();
        let b = candidate.as_bytes();
        if a.len() != b.len() || a.is_empty() {
            return false;
        }
        let mut diff = 0u8;
        for (&x, &y) in a.iter().zip(b.iter()) {
            diff |= x ^ y;
        }
        diff == 0
    }

    pub fn update_proxy_summary(&self, proxy_mode: String, proxy_masked: String) {
        if let Ok(mut snap) = self.snapshot.lock() {
            snap.proxy_mode = proxy_mode;
            snap.proxy_masked = proxy_masked;
        }
    }

    pub fn snapshot_json(&self) -> String {
        let snap = self.snapshot.lock().or_recover().clone();
        serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into())
    }

    pub fn run_live_probe_json(&self) -> String {
        let (probe, proxy_override) = (self.probe_fn)();
        let updated_snap = {
            let mut snap = self.snapshot.lock().or_recover();
            if let Some((mode, masked)) = proxy_override {
                snap.proxy_mode = mode;
                snap.proxy_masked = masked;
            }
            if probe.ok {
                snap.cached_probe = Some(probe.clone());
            }
            snap.clone()
        };
        serde_json::to_string(&serde_json::json!({
            "probe": probe,
            "snapshot": updated_snap,
        }))
        .unwrap_or_else(|_| "{}".into())
    }
}

pub fn generate_dashboard_token() -> String {
    token_from(|bytes| getrandom::fill(bytes).is_ok())
}

fn token_from(fill: impl FnOnce(&mut [u8]) -> bool) -> String {
    let mut raw = zeroize::Zeroizing::new([0u8; 16]);
    // An empty token is always rejected by verify_token. Do not turn a
    // failed or partial OS random read into a valid credential.
    if !fill(&mut raw[..]) {
        return String::new();
    }
    let mut out = String::with_capacity(32);
    for b in raw.iter() {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn render_dashboard_html(token: &str) -> String {
    let safe_token: String = token
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    DASHBOARD_HTML_TEMPLATE.replace("__LUMA_DASHBOARD_TOKEN__", &safe_token)
}

pub fn masked_proxy_summary(raw_proxy: &str) -> (String, String) {
    match address::proxy_parts(raw_proxy).ok().flatten() {
        None => ("direct".into(), "本机网络 · 自动跟随系统代理".into()),
        Some(parts) => {
            let mode = parts.scheme.clone();
            let auth_tag = if parts.credentials.is_some() {
                " (已认证)"
            } else {
                ""
            };
            let masked = format!(
                "{} · {}{}",
                parts.scheme.to_ascii_uppercase(),
                parts.host_port,
                auth_tag
            );
            (mode, masked)
        }
    }
}

pub fn build_dashboard_snapshot(
    profile: &Profile,
    kernel_label: &str,
    kernel_version: &str,
    is_fingerprint_patched: bool,
    matched_route: Option<&Route>,
) -> DashboardSnapshot {
    let fp = &profile.config.fingerprint;
    let os_label = match fp.os.as_str() {
        "macos" => {
            if fp.os_version.is_empty() {
                "macOS".into()
            } else {
                format!("macOS {}", fp.os_version)
            }
        }
        "linux" => "Linux".into(),
        "android" => "Android".into(),
        "ios" => "iOS".into(),
        _ => {
            if fp.os_version.is_empty() {
                "Windows 10/11".into()
            } else {
                format!("Windows {}", fp.os_version)
            }
        }
    };

    let (proxy_mode, proxy_masked) = masked_proxy_summary(&profile.config.proxy);

    let cached_probe = matched_route.and_then(|r| {
        if r.last_ip.is_empty() || !r.last_error.is_empty() {
            return None;
        }
        let is_dc = crate::network::geo_policy::detect_datacenter(&r.isp, "", &r.asn, "");
        let ms = r.last_latency_ms.unwrap_or(0);
        let risk =
            crate::network::geo_policy::compute_ip_risk_score(is_dc, !r.country.is_empty(), ms);
        let ip_type = crate::network::geo_policy::classify_ip_type_label(is_dc, false, false);
        Some(ProbeResult {
            address_key: r.address_display_key(),
            ok: true,
            ip: r.last_ip.clone(),
            country: r.country.clone(),
            country_code: r.country_code.clone(),
            region: String::new(),
            city: r.city.clone(),
            postal: String::new(),
            timezone: r.timezone.clone(),
            isp: r.isp.clone(),
            org: String::new(),
            asn: r.asn.clone(),
            latitude: None,
            longitude: None,
            languages: if r.country_code.is_empty() {
                vec![]
            } else {
                crate::network::geo_policy::languages_for_country(&r.country_code)
            },
            is_datacenter: is_dc,
            risk_score: risk,
            ip_type_label: ip_type,
            source: "cached-route".into(),
            ms,
            at: r.last_checked_at,
            error: String::new(),
        })
    });

    let nr = &profile.config.network_rules;
    let mut rule_parts = Vec::new();
    if nr.block_trackers {
        rule_parts.push("内置广告与追踪器拦截".to_owned());
    }
    let hosts_cnt = nr.hosts.iter().filter(|h| h.enabled).count();
    if hosts_cnt > 0 {
        rule_parts.push(format!("{hosts_cnt} 条自定义 Hosts"));
    }
    let block_cnt = nr
        .block_domains
        .iter()
        .filter(|d| !d.trim().is_empty())
        .count();
    if block_cnt > 0 {
        rule_parts.push(format!("{block_cnt} 条域名屏蔽"));
    }
    let mock_cnt = nr.mocks.iter().filter(|m| m.enabled).count();
    if mock_cnt > 0 {
        rule_parts.push(format!("{mock_cnt} 条 HTTP Mock"));
    }
    let network_rules_summary = if rule_parts.is_empty() {
        "默认放行（支持实时热更新规则）".into()
    } else {
        rule_parts.join(" · ")
    };

    DashboardSnapshot {
        profile_id: profile.id,
        profile_code: format!("LB-{:03}", profile.id),
        name: profile.config.name.clone(),
        project: if profile.config.group.trim().is_empty() {
            "默认项目".into()
        } else {
            profile.config.group.clone()
        },
        tags: profile.config.tags.clone(),
        note: profile.config.note.clone(),
        os_label,
        kernel_label: kernel_label.to_owned(),
        kernel_version: kernel_version.to_owned(),
        proxy_mode,
        proxy_masked,
        configured_timezone: fp.timezone.clone(),
        configured_languages: fp.languages.clone(),
        fingerprint_mode: if is_fingerprint_patched {
            "passthrough".into()
        } else {
            "balanced".into()
        },
        fp_summary: FingerprintSummary {
            canvas: fp.canvas.clone(),
            webgl: fp.webgl_image.clone(),
            audio: fp.audio.clone(),
            client_rects: fp.client_rects.clone(),
            webrtc: fp.webrtc.clone(),
        },
        cached_probe,
        audit_score: 0,
        audit_grade: String::new(),
        network_rules_summary,
    }
}

trait RouteKeyExt {
    fn address_display_key(&self) -> String;
}

impl RouteKeyExt for Route {
    fn address_display_key(&self) -> String {
        address::proxy_probe_key(&self.address)
    }
}

pub use super::dashboard_url::{filter_dashboard_urls, is_dashboard_url};
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::ProfileConfig;

    #[test]
    fn failed_random_source_disables_dashboard_authentication() {
        let ctx = DashboardServerContext {
            token: token_from(|buf| {
                buf[0] = 1;
                false
            }),
            snapshot: Arc::default(),
            probe_fn: Arc::new(|| (ProbeResult::default(), None)),
        };
        assert!(!ctx.verify_token(""));
        assert!(!ctx.verify_token(&"0".repeat(32)));
        assert!(ctx.token.is_empty());
    }

    #[test]
    fn filters_stale_dashboard_urls_while_preserving_user_tabs() {
        let input = vec![
            "http://127.0.0.1:48716/dashboard.html?t=deadbeef".to_string(),
            "https://claude.ai/".to_string(),
            "http://localhost:52010/dashboard.html?t=1234".to_string(),
            "http://127.0.0.1:8080/my-local-dev-app".to_string(),
            "https://example.com/dashboard.html".to_string(),
        ];
        let filtered = filter_dashboard_urls(input);
        assert_eq!(
            filtered,
            vec![
                "https://claude.ai/",
                "http://127.0.0.1:8080/my-local-dev-app",
                "https://example.com/dashboard.html",
            ]
        );
    }

    #[test]
    fn snapshot_never_leaks_proxy_credentials() {
        let profile = Profile {
            id: 7,
            config: ProfileConfig {
                name: "东京店铺 07".into(),
                group: "跨境运营".into(),
                proxy: "socks5://secret_user:SuperSecretPass99!@jp.proxy.example:1080".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let snap = build_dashboard_snapshot(
            &profile,
            "Fingerprint-Chromium 148",
            "148.0.7000.1",
            true,
            None,
        );
        let json = serde_json::to_string(&snap).unwrap();
        assert!(!json.contains("secret_user"));
        assert!(!json.contains("SuperSecretPass99!"));
        assert_eq!(snap.profile_code, "LB-007");
        assert_eq!(snap.proxy_mode, "socks5");
        assert!(snap.proxy_masked.contains("jp.proxy.example:1080"));
    }

    #[test]
    fn renders_clean_html_with_token_and_zero_external_cdns() {
        let html = render_dashboard_html("abcdef0123456789abcdef0123456789");
        assert!(html.contains("<title>工作台</title>"));
        assert!(html.contains("窗口信息"));
        assert!(html.contains("IP 信息"));
        assert!(html.contains("指纹信息"));
        assert!(html.contains("abcdef0123456789abcdef0123456789"));
        assert!(!html.contains("__LUMA_DASHBOARD_TOKEN__"));
        assert!(!html.contains("cdn.jsdelivr.net"));
        assert!(!html.contains("unpkg.com"));
        assert!(!html.contains("fonts.googleapis.com"));
    }
}
