//! Pure-Rust async proxy & egress IP probing via reqwest + local ProxyBridge (supports HTTP & SOCKS5 auth).
use crate::browser::fingerprint::valid_timezone;
use crate::core::model::{label, now};
use crate::core::vault::Result;
use crate::network::{
    address,
    proxy_bridge::{ProxyBridge, system_proxy_url_for_host},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::IpAddr;
use std::time::{Duration, Instant};

pub const GEO_URL: &str = "https://ipwho.is/";
pub const GEO_FALLBACK_URL: &str = "https://ipapi.co/json/";
pub const IP_URL: &str = "https://api64.ipify.org?format=json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub address_key: String,
    pub ok: bool,
    pub ip: String,
    pub country: String,
    pub country_code: String,
    #[serde(default)]
    pub region: String,
    pub city: String,
    #[serde(default)]
    pub postal: String,
    pub timezone: String,
    pub isp: String,
    #[serde(default)]
    pub org: String,
    pub asn: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub languages: Vec<String>,
    #[serde(default)]
    pub is_datacenter: bool,
    #[serde(default)]
    pub risk_score: u8,
    #[serde(default)]
    pub ip_type_label: String,
    #[serde(default)]
    pub source: String,
    pub ms: u64,
    pub at: u64,
    pub error: String,
}

const DATACENTER_ASNS: &[&str] = &[
    "AS16509", "AS14618", "AS15169", "AS396982", "AS8075", "AS14061", "AS24940", "AS16276",
    "AS63949", "AS20473", "AS13335", "AS45102", "AS132203", "AS37963", "AS9009", "AS212238",
    "AS60068", "AS174", "AS51167", "AS12876", "AS31898", "AS20940", "AS54113", "AS60781",
];

const DATACENTER_KEYWORDS: &[&str] = &[
    "amazon",
    "aws",
    "digitalocean",
    "hetzner",
    "ovh",
    "linode",
    "vultr",
    "cloudflare",
    "alibaba",
    "aliyun",
    "tencent",
    "choopa",
    "datacenter",
    "data center",
    "hosting",
    "vps",
    "cloud",
    "server",
    "colocation",
    "m247",
    "datacamp",
    "contabo",
    "kamatera",
    "scaleway",
    "oracle",
    "azure",
    "google llc",
    "akamai",
    "fastly",
    "leaseweb",
    "psychz",
    "rackspace",
    "zenlayer",
    "buyvm",
    "frantech",
];

pub fn detect_datacenter(isp: &str, org: &str, asn: &str, extra_hint: &str) -> bool {
    let asn_upper = asn.trim().to_ascii_uppercase();
    if DATACENTER_ASNS.contains(&asn_upper.as_str()) {
        return true;
    }
    let combined = format!(
        "{} {} {}",
        isp.to_ascii_lowercase(),
        org.to_ascii_lowercase(),
        extra_hint.to_ascii_lowercase()
    );
    DATACENTER_KEYWORDS.iter().any(|kw| combined.contains(kw))
}

pub fn compute_ip_risk_score(is_datacenter: bool, has_geo: bool, ms: u64) -> u8 {
    let base: u8 = if !has_geo {
        35
    } else if is_datacenter {
        42
    } else {
        4
    };
    let latency_penalty: u8 = if ms > 1500 {
        12
    } else if ms > 800 {
        6
    } else if ms > 400 {
        2
    } else {
        0
    };
    base.saturating_add(latency_penalty).min(100)
}

pub fn classify_ip_type_label(
    is_datacenter: bool,
    is_direct: bool,
    sys_proxy_active: bool,
) -> String {
    if is_datacenter {
        "数据中心 / 机房 IP".into()
    } else if is_direct && sys_proxy_active {
        "本机网络 · 系统代理".into()
    } else {
        "原生 IP · 家庭宽带".into()
    }
}

pub fn languages_for_country(code: &str) -> Vec<String> {
    let list: &[&str] = match code.to_ascii_uppercase().as_str() {
        "GB" => &["en-GB", "en"],
        "CA" => &["en-CA", "en"],
        "AU" => &["en-AU", "en"],
        "CN" => &["zh-CN", "zh", "en-US", "en"],
        "TW" => &["zh-TW", "zh", "en-US", "en"],
        "HK" => &["zh-HK", "zh", "en-US", "en"],
        "JP" => &["ja-JP", "ja", "en-US", "en"],
        "KR" => &["ko-KR", "ko", "en-US", "en"],
        "DE" => &["de-DE", "de", "en-US", "en"],
        "FR" => &["fr-FR", "fr", "en-US", "en"],
        "ES" => &["es-ES", "es", "en-US", "en"],
        "BR" => &["pt-BR", "pt", "en-US", "en"],
        "IT" => &["it-IT", "it", "en-US", "en"],
        "MX" => &["es-MX", "es", "en-US", "en"],
        "NL" => &["nl-NL", "nl", "en-US", "en"],
        "IN" => &["en-IN", "en", "hi-IN", "hi"],
        "SG" => &["en-SG", "en", "zh-SG", "zh"],
        _ => &["en-US", "en"],
    };
    list.iter().map(|s| (*s).to_owned()).collect()
}

pub fn parse_geo_payload(bytes: &[u8]) -> Result<ProbeResult> {
    if bytes.len() > 32 * 1024 {
        return Err("返回内容过长".into());
    }
    let v: Value = serde_json::from_slice(bytes)?;
    if v["success"] == false {
        return Err("IP 区域查询失败".into());
    }
    let ip: IpAddr = v["ip"].as_str().ok_or("未返回有效 IP")?.parse()?;
    let country = label(v["country"].as_str().unwrap_or_default(), 100, false)?;
    let region = label(v["region"].as_str().unwrap_or_default(), 100, false)?;
    let city = label(v["city"].as_str().unwrap_or_default(), 100, false)?;
    let postal = label(v["postal"].as_str().unwrap_or_default(), 32, false)?;
    let code = v["country_code"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !code.is_empty() && (code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase())) {
        return Err("无效的国家代码".into());
    }
    let timezone = v["timezone"]["id"]
        .as_str()
        .filter(|s| valid_timezone(s))
        .unwrap_or_default()
        .to_owned();
    let isp = label(
        v["connection"]["isp"].as_str().unwrap_or_default(),
        120,
        false,
    )?;
    let org = label(
        v["connection"]["org"].as_str().unwrap_or_default(),
        120,
        false,
    )?;
    let asn = v["connection"]["asn"]
        .as_u64()
        .map(|n| format!("AS{n}"))
        .unwrap_or_default();
    let conn_hint = format!(
        "{} {} {}",
        v["type"].as_str().unwrap_or_default(),
        v["connection"]["domain"].as_str().unwrap_or_default(),
        if v["security"]["hosting"].as_bool() == Some(true) {
            "hosting"
        } else {
            ""
        }
    );
    let is_datacenter = detect_datacenter(&isp, &org, &asn, &conn_hint);
    let risk_score = compute_ip_risk_score(is_datacenter, !country.is_empty(), 0);
    let ip_type_label = classify_ip_type_label(is_datacenter, false, false);
    let latitude = v["latitude"]
        .as_f64()
        .filter(|n| (-90.0..=90.0).contains(n));
    let longitude = v["longitude"]
        .as_f64()
        .filter(|n| (-180.0..=180.0).contains(n));
    let languages = if code.is_empty() {
        vec![]
    } else {
        languages_for_country(&code)
    };
    Ok(ProbeResult {
        address_key: String::new(),
        ok: true,
        ip: ip.to_string(),
        country,
        country_code: code,
        region,
        city,
        postal,
        timezone,
        isp,
        org,
        asn,
        latitude,
        longitude,
        languages,
        is_datacenter,
        risk_score,
        ip_type_label,
        source: "ipwho.is".into(),
        ms: 0,
        at: now(),
        error: String::new(),
    })
}

pub fn parse_ipapi_payload(bytes: &[u8]) -> Result<ProbeResult> {
    if bytes.len() > 32 * 1024 {
        return Err("返回内容过长".into());
    }
    let v: Value = serde_json::from_slice(bytes)?;
    if v["error"] == true {
        return Err("IP 区域查询失败".into());
    }
    let ip: IpAddr = v["ip"].as_str().ok_or("未返回有效 IP")?.parse()?;
    let country = label(v["country_name"].as_str().unwrap_or_default(), 100, false)?;
    let region = label(v["region"].as_str().unwrap_or_default(), 100, false)?;
    let city = label(v["city"].as_str().unwrap_or_default(), 100, false)?;
    let postal = label(v["postal"].as_str().unwrap_or_default(), 32, false)?;
    let code = v["country_code"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !code.is_empty() && (code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase())) {
        return Err("无效的国家代码".into());
    }
    let timezone = v["timezone"]
        .as_str()
        .filter(|s| valid_timezone(s))
        .unwrap_or_default()
        .to_owned();
    let org = label(v["org"].as_str().unwrap_or_default(), 120, false)?;
    let isp = org.clone();
    let asn = label(v["asn"].as_str().unwrap_or_default(), 32, false)?;
    let is_datacenter = detect_datacenter(&isp, &org, &asn, "");
    let risk_score = compute_ip_risk_score(is_datacenter, !country.is_empty(), 0);
    let ip_type_label = classify_ip_type_label(is_datacenter, false, false);
    let latitude = v["latitude"]
        .as_f64()
        .filter(|n| (-90.0..=90.0).contains(n));
    let longitude = v["longitude"]
        .as_f64()
        .filter(|n| (-180.0..=180.0).contains(n));
    let languages = if code.is_empty() {
        vec![]
    } else {
        languages_for_country(&code)
    };
    Ok(ProbeResult {
        address_key: String::new(),
        ok: true,
        ip: ip.to_string(),
        country,
        country_code: code,
        region,
        city,
        postal,
        timezone,
        isp,
        org,
        asn,
        latitude,
        longitude,
        languages,
        is_datacenter,
        risk_score,
        ip_type_label,
        source: "ipapi.co".into(),
        ms: 0,
        at: now(),
        error: String::new(),
    })
}

pub fn parse_ip_payload(bytes: &[u8]) -> Result<String> {
    if bytes.len() > 2048 {
        return Err("返回内容过长".into());
    }
    let v: Value = serde_json::from_slice(bytes)?;
    let ip: IpAddr = v["ip"].as_str().ok_or("未返回 IP 地址")?.parse()?;
    Ok(ip.to_string())
}

/// Probes a direct or authenticated HTTP/SOCKS5 proxy without leaking credentials.
/// Uses a short-lived local `ProxyBridge` for authenticated/SOCKS5 proxies so all protocols behave identically.
pub async fn probe_proxy(proxy_str: &str, timeout_secs: u64) -> ProbeResult {
    let key = address::proxy_probe_key(proxy_str);
    let started = Instant::now();

    // Always route through a short-lived local ProxyBridge:
    // - Explicit proxy: strictly isolated through that HTTP/SOCKS5 proxy (never falls back to system proxy)
    // - Direct (""): automatically follows Windows system proxy when enabled and falls back to direct TCP
    let bridge = match ProxyBridge::start(proxy_str) {
        Ok(b) => b,
        Err(e) => {
            return ProbeResult {
                address_key: key,
                ok: false,
                at: now(),
                error: e.to_string(),
                ..Default::default()
            };
        }
    };

    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(timeout_secs.min(6)))
        .user_agent("LumaBrowse/3.1");

    match reqwest::Proxy::all(bridge.local_url()) {
        Ok(p) => builder = builder.proxy(p),
        Err(e) => {
            bridge.shutdown();
            return ProbeResult {
                address_key: key,
                ok: false,
                at: now(),
                error: format!("本地代理桥配置失败: {e}"),
                ..Default::default()
            };
        }
    }

    let client = match builder.build() {
        Ok(c) => c,
        Err(e) => {
            bridge.shutdown();
            return ProbeResult {
                address_key: key,
                ok: false,
                at: now(),
                error: format!("网络客户端初始化失败: {e}"),
                ..Default::default()
            };
        }
    };

    let geo_res = async {
        let resp = client.get(GEO_URL).send().await?.error_for_status()?;
        let bytes = resp.bytes().await?;
        parse_geo_payload(&bytes)
    }
    .await;

    let mut final_res = match geo_res {
        Ok(r) => r,
        Err(geo_err) => {
            let ipapi_res = async {
                let resp = client
                    .get(GEO_FALLBACK_URL)
                    .send()
                    .await?
                    .error_for_status()?;
                let bytes = resp.bytes().await?;
                parse_ipapi_payload(&bytes)
            }
            .await;
            match ipapi_res {
                Ok(r) => r,
                Err(_) => {
                    let ip_res = async {
                        let resp = client.get(IP_URL).send().await?.error_for_status()?;
                        let bytes = resp.bytes().await?;
                        parse_ip_payload(&bytes)
                    }
                    .await;
                    match ip_res {
                        Ok(ip) => ProbeResult {
                            ok: true,
                            ip,
                            source: "api64.ipify.org".into(),
                            at: now(),
                            ..Default::default()
                        },
                        Err(_) => ProbeResult {
                            ok: false,
                            at: now(),
                            error: sanitize_probe_error(&geo_err.to_string()),
                            ..Default::default()
                        },
                    }
                }
            }
        }
    };

    bridge.shutdown();
    final_res.address_key = key;
    final_res.ms = started.elapsed().as_millis() as u64;
    if final_res.ok {
        let is_direct = proxy_str.trim().is_empty();
        let sys_proxy_active =
            is_direct && system_proxy_url_for_host("ipwho.is", 443, true).is_some();
        final_res.risk_score = compute_ip_risk_score(
            final_res.is_datacenter,
            !final_res.country.is_empty(),
            final_res.ms,
        );
        final_res.ip_type_label =
            classify_ip_type_label(final_res.is_datacenter, is_direct, sys_proxy_active);
    }
    final_res
}

fn sanitize_probe_error(msg: &str) -> String {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        "代理连接或请求超时".into()
    } else if lower.contains("502") || lower.contains("tunnel") || lower.contains("proxy") {
        "代理握手或认证失败，请核对地址与账密".into()
    } else if lower.contains("dns") || lower.contains("resolve") {
        "域名解析失败".into()
    } else {
        "网络探测失败，请检查代理连通性".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ipwho_and_country_languages() {
        let raw = br#"{
            "success": true,
            "ip": "38.47.105.48",
            "type": "IPv4",
            "country": "Japan",
            "country_code": "jp",
            "region": "Tokyo",
            "city": "Tokyo",
            "postal": "100-0001",
            "latitude": 35.6762,
            "longitude": 139.6503,
            "connection": { "asn": 2516, "org": "KDDI Corporation", "isp": "KDDI Corporation" },
            "timezone": { "id": "Asia/Tokyo" }
        }"#;
        let r = parse_geo_payload(raw).unwrap();
        assert!(r.ok);
        assert_eq!(r.country_code, "JP");
        assert_eq!(r.region, "Tokyo");
        assert_eq!(r.city, "Tokyo");
        assert_eq!(r.postal, "100-0001");
        assert_eq!(r.timezone, "Asia/Tokyo");
        assert_eq!(r.asn, "AS2516");
        assert_eq!(r.isp, "KDDI Corporation");
        assert_eq!(r.org, "KDDI Corporation");
        assert!(!r.is_datacenter);
        assert!(r.risk_score <= 10);
        assert_eq!(r.ip_type_label, "原生 IP · 家庭宽带");
        assert_eq!(r.languages[0], "ja-JP");
        assert_eq!(parse_ip_payload(br#"{"ip":"1.2.3.4"}"#).unwrap(), "1.2.3.4");
    }

    #[test]
    fn detects_datacenter_ip_and_risk_scoring() {
        let dc_raw = br#"{
            "success": true,
            "ip": "13.230.10.20",
            "country": "Japan",
            "country_code": "JP",
            "region": "Tokyo",
            "city": "Tokyo",
            "postal": "102-0082",
            "latitude": 35.6895,
            "longitude": 139.6917,
            "connection": { "asn": 16509, "org": "Amazon Data Services Japan", "isp": "Amazon.com, Inc." },
            "timezone": { "id": "Asia/Tokyo" }
        }"#;
        let dc = parse_geo_payload(dc_raw).unwrap();
        assert!(dc.is_datacenter);
        assert!(dc.risk_score >= 40);
        assert_eq!(dc.ip_type_label, "数据中心 / 机房 IP");

        assert!(detect_datacenter("DigitalOcean, LLC", "", "AS14061", ""));
        assert!(detect_datacenter("Hetzner Online GmbH", "", "AS24940", ""));
        assert!(!detect_datacenter(
            "Internet Initiative Japan Inc.",
            "IIJ",
            "AS2497",
            ""
        ));
    }
}
