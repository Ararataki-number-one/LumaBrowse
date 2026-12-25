//! Pure-Rust async proxy & egress IP probing via reqwest + local ProxyBridge (supports HTTP & SOCKS5 auth).
use crate::browser::fingerprint::valid_timezone;
use crate::core::model::{label, now};
use crate::core::vault::Result;
use crate::network::{address, proxy_bridge::ProxyBridge};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::IpAddr;
use std::time::{Duration, Instant};

pub const GEO_URL: &str = "https://ipwho.is/";
pub const IP_URL: &str = "https://api64.ipify.org?format=json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub address_key: String,
    pub ok: bool,
    pub ip: String,
    pub country: String,
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub isp: String,
    pub asn: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub languages: Vec<String>,
    pub ms: u64,
    pub at: u64,
    pub error: String,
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
    let city = label(v["city"].as_str().unwrap_or_default(), 100, false)?;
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
    let asn = v["connection"]["asn"]
        .as_u64()
        .map(|n| format!("AS{n}"))
        .unwrap_or_default();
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
        city,
        timezone,
        isp,
        asn,
        latitude,
        longitude,
        languages,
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
    };

    bridge.shutdown();
    final_res.address_key = key;
    final_res.ms = started.elapsed().as_millis() as u64;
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
            "country": "Japan",
            "country_code": "jp",
            "city": "Tokyo",
            "latitude": 35.6762,
            "longitude": 139.6503,
            "connection": { "asn": 2516, "isp": "KDDI Corporation" },
            "timezone": { "id": "Asia/Tokyo" }
        }"#;
        let r = parse_geo_payload(raw).unwrap();
        assert!(r.ok);
        assert_eq!(r.country_code, "JP");
        assert_eq!(r.city, "Tokyo");
        assert_eq!(r.timezone, "Asia/Tokyo");
        assert_eq!(r.asn, "AS2516");
        assert_eq!(r.isp, "KDDI Corporation");
        assert_eq!(r.languages[0], "ja-JP");
        assert_eq!(parse_ip_payload(br#"{"ip":"1.2.3.4"}"#).unwrap(), "1.2.3.4");
    }
}
