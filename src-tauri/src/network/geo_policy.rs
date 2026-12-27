use serde::{Deserialize, Serialize};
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
