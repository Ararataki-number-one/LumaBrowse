//! Built-in 100-point Anti-Detect Environment Audit & One-Click Auto-Fix Engine.
//!
//! Audits 10 weighted privacy & anti-correlation dimensions across static config,
//! proxy geo alignment, active kernel tier, and optional live browser JS verification.
use crate::browser::fingerprint::{valid_language, valid_timezone};
use crate::browser::{engines::DetectedEngine, page_automation::LiveFingerprintProbe};
use crate::core::model::{Profile, ProfileConfig, Route, now};
use crate::core::vault::Result;
use crate::network::geo_policy::{ProbeResult, languages_for_country};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoAlignReport {
    pub profile_id: u32,
    pub source: String,
    pub exit_ip: String,
    pub country_code: String,
    pub timezone: String,
    pub languages: Vec<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub webrtc_mode: String,
    pub snapshot_id: Option<String>,
    pub changed_fields: Vec<String>,
}

/// Plan changes on a private copy. Untrusted probe data must never partially
/// change a profile, nor enable location access after the user blocked it.
pub(crate) fn plan_geo_alignment(
    profile_id: u32,
    cfg: &mut ProfileConfig,
    probe: &ProbeResult,
    source: &str,
) -> Result<GeoAlignReport> {
    if !probe.ok || probe.ip.parse::<std::net::IpAddr>().is_err() {
        return Err("代理出口探测失败，请检查代理连接".into());
    }
    if !valid_timezone(&probe.timezone) {
        return Err("代理出口未返回有效时区，未修改窗口".into());
    }
    let languages = if probe.languages.is_empty() {
        languages_for_country(&probe.country_code)
    } else {
        probe.languages.clone()
    };
    if !(1..=6).contains(&languages.len()) || !languages.iter().all(|v| valid_language(v)) {
        return Err("代理出口语言信息无效，未修改窗口".into());
    }
    let fp = &mut cfg.fingerprint;
    let coords = probe.latitude.zip(probe.longitude).filter(|(lat, lon)| {
        !cfg.restricted
            && fp.geolocation_mode != "block"
            && (-90.0..=90.0).contains(lat)
            && (-180.0..=180.0).contains(lon)
    });
    let mut changed_fields = Vec::new();
    macro_rules! update {
        ($field:ident, $key:literal, $value:expr) => {{
            let next = $value;
            if fp.$field != next {
                fp.$field = next;
                changed_fields.push($key.to_owned());
            }
        }};
    }
    update!(timezone_mode, "timezoneMode", String::from("custom"));
    update!(timezone, "timezone", probe.timezone.clone());
    update!(language_mode, "languageMode", String::from("custom"));
    update!(languages, "languages", languages);
    if let Some((lat, lon)) = coords {
        update!(geolocation_mode, "geolocationMode", String::from("custom"));
        update!(geo_latitude, "geoLatitude", lat);
        update!(geo_longitude, "geoLongitude", lon);
    }
    if matches!(fp.webrtc.as_str(), "real" | "") {
        update!(webrtc, "webrtc", String::from("proxy_only"));
    }
    Ok(GeoAlignReport {
        profile_id,
        source: source.into(),
        exit_ip: probe.ip.clone(),
        country_code: probe.country_code.clone(),
        timezone: fp.timezone.clone(),
        languages: fp.languages.clone(),
        latitude: coords.map(|c| c.0),
        longitude: coords.map(|c| c.1),
        webrtc_mode: fp.webrtc.clone(),
        snapshot_id: None,
        changed_fields,
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentAuditItem {
    pub id: String,
    pub category: String,
    pub title: String,
    pub status: String, // "pass" | "warn" | "fail"
    pub score: u8,
    pub max_score: u8,
    pub detail: String,
    pub fix_hint: String,
    pub auto_fixable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentAuditReport {
    pub audited_at: u64,
    pub score: u8,
    pub grade: String,
    pub summary: String,
    pub live_verified: bool,
    pub fixable_count: usize,
    pub checks: Vec<EnvironmentAuditItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetAuditProfileItem {
    pub profile_id: u32,
    pub name: String,
    pub score: u8,
    pub grade: String,
    pub fixable_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetAuditSummary {
    pub audited_at: u64,
    pub total_profiles: usize,
    pub average_score: u8,
    pub needs_fix_count: usize,
    pub a_plus_count: usize,
    pub items: Vec<FleetAuditProfileItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetAutoFixReport {
    pub fixed_profiles: usize,
    pub total_fixes_applied: usize,
    pub snapshots_created: usize,
    pub before_average_score: u8,
    pub after_average_score: u8,
    pub summary: FleetAuditSummary,
}

pub fn audit_fleet_profiles(
    profiles: &[Profile],
    routes: &[Route],
    detected: &[DetectedEngine],
) -> FleetAuditSummary {
    let mut items = Vec::new();
    let mut sum: u64 = 0;
    let mut needs_fix_count = 0usize;
    let mut a_plus_count = 0usize;
    for p in profiles.iter().filter(|p| p.trashed == 0 && !p.archived) {
        let linked = if p.config.proxy.is_empty() {
            None
        } else {
            let p_disp = crate::network::address::proxy_display(&p.config.proxy);
            routes.iter().find(|r| {
                r.address == p.config.proxy
                    || (!p_disp.is_empty()
                        && crate::network::address::proxy_display(&r.address) == p_disp)
            })
        };
        let rep = audit_profile_config(&p.config, linked, detected, None);
        sum += u64::from(rep.score);
        if rep.fixable_count > 0 {
            needs_fix_count += 1;
        }
        if rep.grade == "A+" {
            a_plus_count += 1;
        }
        items.push(FleetAuditProfileItem {
            profile_id: p.id,
            name: p.config.name.clone(),
            score: rep.score,
            grade: rep.grade,
            fixable_count: rep.fixable_count,
        });
    }
    let total_profiles = items.len();
    let average_score = if total_profiles == 0 {
        100
    } else {
        (sum / total_profiles as u64) as u8
    };
    FleetAuditSummary {
        audited_at: now(),
        total_profiles,
        average_score,
        needs_fix_count,
        a_plus_count,
        items,
    }
}

fn default_platform_for_os(os: &str) -> &'static str {
    match os {
        "macos" => "MacIntel",
        "linux" => "Linux x86_64",
        "android" => "Linux armv8l",
        "ios" => "iPhone",
        _ => "Win32",
    }
}

fn default_fonts_for_os(os: &str) -> Vec<String> {
    let slice: &[&str] = match os {
        "macos" => &[
            "SF Pro Text",
            "Helvetica Neue",
            "PingFang SC",
            "Menlo",
            "Arial",
            "Times",
        ],
        "linux" => &[
            "DejaVu Sans",
            "Liberation Sans",
            "Noto Sans CJK SC",
            "Ubuntu",
            "Monospace",
        ],
        "android" => &["Roboto", "Noto Sans", "Droid Sans", "Noto Sans CJK SC"],
        "ios" => &["SF Pro Text", "Helvetica Neue", "PingFang SC", "Arial"],
        _ => &[
            "Arial",
            "Segoe UI",
            "Microsoft YaHei",
            "Verdana",
            "Consolas",
            "Tahoma",
        ],
    };
    slice.iter().map(|s| (*s).to_owned()).collect()
}

fn default_geo_for_country(cc: &str) -> Option<(&'static str, &'static [&'static str])> {
    match cc {
        "JP" => Some(("Asia/Tokyo", &["ja-JP", "ja", "en-US"])),
        "US" => Some(("America/New_York", &["en-US", "en"])),
        "GB" => Some(("Europe/London", &["en-GB", "en"])),
        "DE" => Some(("Europe/Berlin", &["de-DE", "de", "en-US"])),
        "FR" => Some(("Europe/Paris", &["fr-FR", "fr", "en-US"])),
        "NL" => Some(("Europe/Amsterdam", &["nl-NL", "nl", "en-US"])),
        "SG" => Some(("Asia/Singapore", &["en-SG", "en", "zh-SG"])),
        "HK" => Some(("Asia/Hong_Kong", &["zh-HK", "zh", "en-US"])),
        "CN" => Some(("Asia/Shanghai", &["zh-CN", "zh"])),
        "KR" => Some(("Asia/Seoul", &["ko-KR", "ko", "en-US"])),
        "CA" => Some(("America/Toronto", &["en-CA", "en"])),
        "AU" => Some(("Australia/Sydney", &["en-AU", "en"])),
        _ => None,
    }
}

fn build_authentic_ua(os: &str, major: &str) -> String {
    let digits: String = major.chars().filter(char::is_ascii_digit).collect();
    let v = if digits.is_empty() { "148" } else { &digits };
    match os {
        "macos" => format!(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v}.0.0.0 Safari/537.36"
        ),
        "linux" => format!(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v}.0.0.0 Safari/537.36"
        ),
        "android" => format!(
            "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v}.0.0.0 Mobile Safari/537.36"
        ),
        "ios" => format!(
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/{v}.0.0.0 Mobile/15E148 Safari/604.1"
        ),
        _ => format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v}.0.0.0 Safari/537.36"
        ),
    }
}

fn live_check(cfg: &ProfileConfig, live: &LiveFingerprintProbe) -> (u8, &'static str, String) {
    let fp = &cfg.fingerprint;
    let mut issues = Vec::new();
    let mut unavailable = Vec::new();
    if live.webdriver {
        issues.push("浏览器报告 WebDriver 正在控制页面");
    }
    if live.user_agent_data_platform.is_empty() {
        unavailable.push("UA-CH");
    } else if fp.enabled && !live.user_agent_data_platform.eq_ignore_ascii_case(&fp.os) {
        issues.push("UA-CH 平台与配置不一致");
    }
    if fp.enabled && fp.timezone_mode == "custom" && live.timezone != fp.timezone {
        issues.push("Intl 时区与配置不一致");
    }
    if fp.enabled
        && fp.language_mode == "custom"
        && let Some(expected) = fp.languages.first()
        && (!live.intl_locale.eq_ignore_ascii_case(expected)
            || live
                .languages
                .first()
                .is_none_or(|l| !l.eq_ignore_ascii_case(expected)))
    {
        issues.push("默认语言或 Intl 区域与配置不一致");
    }
    if live.avail_height > live.screen_height
        || (fp.enabled
            && fp.screen_mode == "custom"
            && (live.screen_width != u64::from(fp.screen_width)
                || live.screen_height != u64::from(fp.screen_height)))
    {
        issues.push("屏幕尺寸或可用区域异常");
    }
    if live.webgl_renderer.is_empty() || live.webgl_vendor.is_empty() {
        unavailable.push("WebGL");
    } else if fp.enabled
        && fp.webgl_metadata == "custom"
        && (live.webgl_vendor != fp.webgl_vendor || live.webgl_renderer != fp.webgl_renderer)
    {
        issues.push("WebGL 设备信息与配置不一致");
    }
    if !live.iframe_available {
        unavailable.push("iframe");
    } else if !live.iframe_webdriver_clean {
        issues.push("iframe 的 WebDriver 状态异常");
    }
    match live.worker_consistent {
        Some(false) => issues.push("Worker 与主页面的环境不一致"),
        None => unavailable.push("Worker"),
        Some(true) => {}
    }
    let mut detail = if issues.is_empty() {
        format!(
            "已核对可读取的运行环境 · {} · {}C",
            live.timezone, live.hardware_concurrency
        )
    } else {
        issues.join("；")
    };
    if !unavailable.is_empty() {
        detail.push_str(&format!("；未验证 {}", unavailable.join("、")));
    }
    let score = 4u8.saturating_sub(issues.len() as u8);
    let status = if score < 4 {
        "fail"
    } else if !unavailable.is_empty() {
        "warn"
    } else {
        "pass"
    };
    (score, status, detail)
}

pub fn audit_profile_config(
    config: &ProfileConfig,
    linked_route: Option<&Route>,
    detected: &[DetectedEngine],
    live_probe: Option<&LiveFingerprintProbe>,
) -> EnvironmentAuditReport {
    let fp = &config.fingerprint;
    let has_proxy = !config.proxy.trim().is_empty() || linked_route.is_some();
    let mut checks = Vec::with_capacity(10);

    // 1. Core Fingerprint Protection & Seed Integrity (12 pts)
    let (s1, st1, d1, fix1) = if !fp.enabled {
        (
            0u8,
            "fail",
            "46 项防关联指纹处于关闭状态（裸奔原生模式）".to_owned(),
            true,
        )
    } else if fp.seed == 0 {
        (
            6u8,
            "warn",
            "指纹种子为 0，建议生成高熵随机种子防止多窗碰撞".to_owned(),
            true,
        )
    } else {
        (
            12u8,
            "pass",
            format!("46 项确定性指纹已开启（Seed {}）", fp.seed),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "fp-core".into(),
        category: "指纹底座".into(),
        title: "46 项指纹防护与种子唯一性".into(),
        status: st1.into(),
        score: s1,
        max_score: 12,
        detail: d1,
        fix_hint: "开启 46 项指纹保护并分配独立高熵随机种子".into(),
        auto_fixable: fix1,
    });

    // 2. Active Kernel Tier (14 pts)
    let eng = detected.iter().find(|e| e.family == config.runtime);
    let (s2, st2, d2) = match eng {
        Some(e) if e.available && e.is_fingerprint_patched => (
            14u8,
            "pass",
            format!("已命中 C++ 底层指纹核：{} {}", e.detected_name, e.version),
        ),
        Some(e) if e.available && e.family == "servo" => (
            12u8,
            "pass",
            format!(
                "Servo Rust {} 已就绪（原生 prefs.json + --userscripts 46 项注入）",
                e.version
            ),
        ),
        Some(e) if e.available => (
            10u8,
            "warn",
            format!(
                "当前使用系统浏览器 {}（CDP + Stealth 注入），高风控建议安装 Fingerprint-Chromium",
                e.detected_name
            ),
        ),
        _ => (
            0u8,
            "fail",
            format!("未检测到可用的 {} 内核，请先在内核中心安装", config.runtime),
        ),
    };
    checks.push(EnvironmentAuditItem {
        id: "kernel-tier".into(),
        category: "内核引擎".into(),
        title: "独立浏览器内核防检测等级".into(),
        status: st2.into(),
        score: s2,
        max_score: 14,
        detail: d2,
        fix_hint: "前往「内核中心」安装 Fingerprint-Chromium、Camoucat 或 Servo Rust".into(),
        auto_fixable: false,
    });

    // 3. WebRTC Leak Defense (14 pts)
    let (s3, st3, d3, fix3) = if has_proxy && fp.webrtc == "real" {
        (
            0u8,
            "fail",
            "已绑定代理但 WebRTC 设为 real，存在 STUN/ICE 暴露真实 IP 的高危风险".to_owned(),
            true,
        )
    } else if fp.webrtc == "real" {
        (
            8u8,
            "warn",
            "WebRTC 为直通模式，如后续绑定代理建议改用 disabled 或 proxy_only".to_owned(),
            true,
        )
    } else {
        (
            14u8,
            "pass",
            format!(
                "WebRTC 隔离策略生效（{}），已阻断非代理 UDP 泄漏",
                fp.webrtc
            ),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "webrtc-leak".into(),
        category: "网络防漏".into(),
        title: "WebRTC 真实 IP 防泄漏".into(),
        status: st3.into(),
        score: s3,
        max_score: 14,
        detail: d3,
        fix_hint: "将 WebRTC 策略切换为 disabled（完全阻断非代理 UDP）".into(),
        auto_fixable: fix3,
    });

    // 4. DNS & ProxyBridge Isolation (12 pts)
    let (s4, st4, d4, fix4) = if !config.bridge_always && has_proxy {
        (
            8u8,
            "warn",
            "未强制开启本地代理桥，建议开启 bridgeAlways 防止直连与 DNS 泄漏".to_owned(),
            true,
        )
    } else if let Some(route) = linked_route {
        if !route.last_error.is_empty() {
            (
                6u8,
                "warn",
                format!(
                    "代理节点「{}」上次探活异常：{}",
                    route.name, route.last_error
                ),
                false,
            )
        } else {
            (
                12u8,
                "pass",
                format!(
                    "已绑定隔离代理桥 → {} ({} · {})",
                    route.name,
                    if route.country_code.is_empty() {
                        "已解析"
                    } else {
                        &route.country_code
                    },
                    if route.last_ip.is_empty() {
                        "待探活"
                    } else {
                        &route.last_ip
                    }
                ),
                false,
            )
        }
    } else if has_proxy {
        (
            12u8,
            "pass",
            "已通过自定义代理接入独立 ProxyBridge 隧道，隔离本机 DNS".to_owned(),
            false,
        )
    } else {
        (
            9u8,
            "warn",
            "当前为直连出口（未绑定独立代理），多账号操作建议分配独立代理 IP".to_owned(),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "dns-proxy".into(),
        category: "网络防漏".into(),
        title: "独立代理桥与 DNS 隧道隔离".into(),
        status: st4.into(),
        score: s4,
        max_score: 12,
        detail: d4,
        fix_hint: "开启本地代理桥并绑定独立住宅代理节点".into(),
        auto_fixable: fix4,
    });

    // 5. OS / UA / Platform / Kernel Major Consistency (14 pts)
    let ua_lower = fp.user_agent.to_ascii_lowercase();
    let plat_lower = fp.platform.to_ascii_lowercase();
    let mut os_mismatches = Vec::new();
    match fp.os.as_str() {
        "windows" => {
            if !ua_lower.contains("windows nt") {
                os_mismatches.push("UA 未包含 Windows NT");
            }
            if !plat_lower.contains("win") {
                os_mismatches.push("Platform 与 Windows 冲突");
            }
        }
        "macos" => {
            if !ua_lower.contains("macintosh") && !ua_lower.contains("mac os x") {
                os_mismatches.push("UA 未包含 Macintosh");
            }
            if !plat_lower.contains("mac") {
                os_mismatches.push("Platform 与 macOS 冲突");
            }
        }
        "linux" => {
            if (!ua_lower.contains("linux") && !ua_lower.contains("x11"))
                || ua_lower.contains("android")
            {
                os_mismatches.push("UA 与 Linux 桌面不符");
            }
            if !plat_lower.contains("linux") {
                os_mismatches.push("Platform 与 Linux 冲突");
            }
        }
        "android" if !ua_lower.contains("android") => {
            os_mismatches.push("UA 未包含 Android");
        }
        "ios" if !ua_lower.contains("iphone") && !ua_lower.contains("ipad") => {
            os_mismatches.push("UA 未包含 iOS");
        }
        _ => {}
    }
    let cr_major = detected
        .iter()
        .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
        .and_then(|e| e.version.split('.').next());
    let mut version_drift = false;
    if config.runtime == "chromium"
        && let Some(maj) = cr_major
        && !fp.browser_version.is_empty()
        && fp.browser_version != maj
    {
        version_drift = true;
    }
    let (s5, st5, d5, fix5) = if !os_mismatches.is_empty() {
        (
            2u8,
            "fail",
            format!(
                "系统身份 ({}) 与 UA/Platform 存在矛盾：{}",
                fp.os,
                os_mismatches.join("；")
            ),
            true,
        )
    } else if version_drift {
        (
            9u8,
            "warn",
            format!(
                "配置主版本 v{} 与本机激活 Chromium v{} 存在 Client Hints 撕裂风险",
                fp.browser_version,
                cr_major.unwrap_or("")
            ),
            true,
        )
    } else {
        (
            14u8,
            "pass",
            format!(
                "OS ({}) / Platform ({}) / UA 主版本 v{} 完全一致",
                fp.os, fp.platform, fp.browser_version
            ),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "ua-os-consistency".into(),
        category: "身份一致".into(),
        title: "OS / UA / Platform / Client Hints 一致性".into(),
        status: st5.into(),
        score: s5,
        max_score: 14,
        detail: d5,
        fix_hint: "自动重写一致的 UA、Platform 与激活内核主版本号".into(),
        auto_fixable: fix5,
    });

    // 6. Proxy Geo vs Timezone / Language Alignment (10 pts)
    let (s6, st6, d6, fix6) = if let Some(route) = linked_route {
        let cc = route.country_code.to_ascii_uppercase();
        let expected = default_geo_for_country(&cc);
        let want_tz = if !route.timezone.is_empty() {
            route.timezone.as_str()
        } else {
            expected.map(|(tz, _)| tz).unwrap_or("")
        };
        let mut geo_warns = Vec::new();
        if !want_tz.is_empty()
            && fp.timezone_mode == "custom"
            && !fp.timezone.is_empty()
            && fp.timezone != want_tz
        {
            geo_warns.push(format!("时区 {} ≠ 代理出口 {}", fp.timezone, want_tz));
        }
        if let Some((_, langs)) = expected
            && fp.language_mode == "custom"
            && let Some(first_lang) = fp.languages.first()
        {
            let have_prefix = first_lang
                .split('-')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let want_prefix = langs[0]
                .split('-')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if have_prefix != want_prefix {
                geo_warns.push(format!("语言 {} 与 {} 出口地区偏差", first_lang, cc));
            }
        }
        if geo_warns.is_empty() {
            (
                10u8,
                "pass",
                format!(
                    "时区 ({}) 与语言 ({}) 已对齐代理出口地区 {}",
                    fp.timezone,
                    fp.languages.first().map(String::as_str).unwrap_or("auto"),
                    cc
                ),
                false,
            )
        } else {
            (4u8, "warn", geo_warns.join("；"), true)
        }
    } else {
        (
            10u8,
            "pass",
            format!(
                "时区 ({}) 与语言 ({}) 配置自洽",
                fp.timezone,
                fp.languages.first().map(String::as_str).unwrap_or("system")
            ),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "geo-tz-lang".into(),
        category: "地域一致".into(),
        title: "代理出口地域与时区 / 语言一致性".into(),
        status: st6.into(),
        score: s6,
        max_score: 10,
        detail: d6,
        fix_hint: "自动将窗口时区与语言同步为代理节点出口地区".into(),
        auto_fixable: fix6,
    });

    // 7. Canvas / WebGL / Audio / ClientRects Entropy Matrix (10 pts)
    let webgl_lower = fp.webgl_renderer.to_ascii_lowercase();
    let webgl_os_conflict = (fp.os == "windows" && webgl_lower.contains("apple"))
        || (fp.os == "macos" && webgl_lower.contains("direct3d"));
    let all_real = fp.canvas == "real" && fp.webgl_image == "real" && fp.audio == "real";
    let (s7, st7, d7, fix7) = if webgl_os_conflict {
        (
            3u8,
            "fail",
            format!(
                "WebGL 渲染器 ({}) 与系统 ({}) 明显矛盾",
                fp.webgl_renderer, fp.os
            ),
            true,
        )
    } else if all_real {
        (
            6u8,
            "warn",
            "Canvas / WebGL / Audio 均为零噪点直通，多开同一宿主机易产生硬件指纹关联".to_owned(),
            true,
        )
    } else {
        (
            10u8,
            "pass",
            format!(
                "确定性硬件噪点矩阵正常（Canvas={} / WebGL={} / Audio={}）",
                fp.canvas, fp.webgl_image, fp.audio
            ),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "entropy-matrix".into(),
        category: "硬件熵值".into(),
        title: "Canvas / WebGL / Audio 噪点与 GPU 真实性".into(),
        status: st7.into(),
        score: s7,
        max_score: 10,
        detail: d7,
        fix_hint: "切换均衡确定性噪点并按 OS 对齐真实 GPU Renderer".into(),
        auto_fixable: fix7,
    });

    // 8. Font Authenticity (6 pts)
    let win_only = ["segoe ui", "microsoft yahei", "consolas", "tahoma"];
    let mac_only = ["sf pro text", "pingfang sc", "menlo"];
    let font_conflict = fp.fonts_mode == "custom"
        && ((fp.os == "windows"
            && fp
                .fonts
                .iter()
                .any(|f| mac_only.contains(&f.trim().to_ascii_lowercase().as_str())))
            || (fp.os == "macos"
                && fp
                    .fonts
                    .iter()
                    .any(|f| win_only.contains(&f.trim().to_ascii_lowercase().as_str()))));
    let (s8, st8, d8, fix8) = if font_conflict {
        (
            1u8,
            "fail",
            format!("自定义字体列表混入了与 {} 不符的跨平台专属字体", fp.os),
            true,
        )
    } else {
        (
            6u8,
            "pass",
            format!(
                "字体集合与 {} 宿主机特征匹配（{} 项）",
                fp.os,
                fp.fonts.len()
            ),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "fonts-auth".into(),
        category: "字体指纹".into(),
        title: "字体白名单跨平台冲突检测".into(),
        status: st8.into(),
        score: s8,
        max_score: 6,
        detail: d8,
        fix_hint: "重置为当前操作系统原生常见字体组合".into(),
        auto_fixable: fix8,
    });

    // 9. Port-Scan Protection & Hardware Plausibility (4 pts)
    let hw_ok = fp.port_scan_protection
        && (2..=32).contains(&fp.cpu_cores)
        && (2..=64).contains(&fp.device_memory);
    let (s9, st9, d9, fix9) = if !fp.port_scan_protection {
        (
            1u8,
            "warn",
            "未开启本地端口扫描防护，恶意网页可能探测本机 127.0.0.1 端口".to_owned(),
            true,
        )
    } else if !hw_ok {
        (
            2u8,
            "warn",
            format!(
                "硬件参数非常规（{} 核 / {} GB），建议调整为常见消费级配置",
                fp.cpu_cores, fp.device_memory
            ),
            true,
        )
    } else {
        (
            4u8,
            "pass",
            format!(
                "端口扫描防护已开启，硬件规格自然（{}C / {}GB / {}×{}）",
                fp.cpu_cores, fp.device_memory, fp.screen_width, fp.screen_height
            ),
            false,
        )
    };
    checks.push(EnvironmentAuditItem {
        id: "ports-hw".into(),
        category: "边界防护".into(),
        title: "端口扫描防护与硬件规格自然度".into(),
        status: st9.into(),
        score: s9,
        max_score: 4,
        detail: d9,
        fix_hint: "开启本地端口扫描防护并将 CPU/内存对齐至消费级范围".into(),
        auto_fixable: fix9,
    });

    // 10. Optional live verification shares the existing four-point allocation.
    let live_verified = live_probe.is_some();
    let (s10, st10, d10) = match live_probe {
        Some(live) => live_check(config, live),
        None => (
            4u8,
            "pass",
            "仅检查配置，未取得实机数据。请在窗口启动后重新体检。".into(),
        ),
    };
    checks.push(EnvironmentAuditItem {
        id: "automation-stealth".into(),
        category: "实机复验".into(),
        title: "页面、嵌入框架与 Worker 运行环境".into(),
        status: st10.into(),
        score: s10,
        max_score: 4,
        detail: d10,
        fix_hint: "请核对地区、屏幕及图形设置。页面安全策略可能限制部分检查。".into(),
        auto_fixable: false,
    });

    let total: u16 = checks.iter().map(|c| u16::from(c.score)).sum();
    let score = total.min(100) as u8;
    let grade = match score {
        95..=100 => "A+",
        85..=94 => "A",
        72..=84 => "B",
        55..=71 => "C",
        _ => "D",
    }
    .to_owned();
    let fixable_count = checks
        .iter()
        .filter(|c| c.status != "pass" && c.auto_fixable)
        .count();
    let fail_count = checks.iter().filter(|c| c.status == "fail").count();
    let warn_count = checks.iter().filter(|c| c.status == "warn").count();
    let summary = if fail_count == 0 && warn_count == 0 {
        format!("综合评分 {score}/100 ({grade})：防关联配置高度一致，无冲突风险")
    } else {
        format!(
            "综合评分 {score}/100 ({grade})：{fail_count} 项高危、{warn_count} 项提醒，其中 {fixable_count} 项支持一键自动修复"
        )
    };

    EnvironmentAuditReport {
        audited_at: now(),
        score,
        grade,
        summary,
        live_verified,
        fixable_count,
        checks,
    }
}

/// Applies safe deterministic fixes to all auto-fixable audit items on a `ProfileConfig`.
pub fn auto_fix_profile_config(
    config: &mut ProfileConfig,
    linked_route: Option<&Route>,
    detected: &[DetectedEngine],
) -> usize {
    let mut fixed = 0usize;
    let fp = &mut config.fingerprint;
    let has_proxy = !config.proxy.trim().is_empty() || linked_route.is_some();

    if !fp.enabled {
        fp.enabled = true;
        fixed += 1;
    }
    if fp.seed == 0 {
        fp.seed = now().max(100_000_007);
        fixed += 1;
    }
    if has_proxy && !config.bridge_always {
        config.bridge_always = true;
        fixed += 1;
    }
    if fp.webrtc == "real" {
        fp.webrtc = "disabled".into();
        fixed += 1;
    }
    if config.runtime == "chromium"
        && let Some(maj) = detected
            .iter()
            .find(|e| e.family == "chromium" && e.available && !e.version.is_empty())
            .and_then(|e| e.version.split('.').next())
        && fp.browser_version != maj
    {
        fp.browser_version = maj.to_owned();
        fixed += 1;
    }
    let want_plat = default_platform_for_os(&fp.os);
    if fp.platform != want_plat {
        fp.platform = want_plat.into();
        fixed += 1;
    }
    let want_ua = build_authentic_ua(&fp.os, &fp.browser_version);
    let ua_lower = fp.user_agent.to_ascii_lowercase();
    let ua_bad = match fp.os.as_str() {
        "windows" => !ua_lower.contains("windows nt"),
        "macos" => !ua_lower.contains("macintosh") && !ua_lower.contains("mac os x"),
        "linux" => {
            (!ua_lower.contains("linux") && !ua_lower.contains("x11"))
                || ua_lower.contains("android")
        }
        "android" => !ua_lower.contains("android"),
        "ios" => !ua_lower.contains("iphone") && !ua_lower.contains("ipad"),
        _ => false,
    };
    if ua_bad || fp.user_agent.is_empty() {
        fp.user_agent = want_ua;
        fixed += 1;
    }
    if let Some(route) = linked_route {
        let cc = route.country_code.to_ascii_uppercase();
        let geo = default_geo_for_country(&cc);
        let want_tz = if !route.timezone.is_empty() {
            Some(route.timezone.as_str())
        } else {
            geo.map(|(tz, _)| tz)
        };
        if let Some(tz) = want_tz
            && fp.timezone != tz
        {
            fp.timezone_mode = "custom".into();
            fp.timezone = tz.into();
            fixed += 1;
        }
        if let Some((_, langs)) = geo
            && fp.languages.first().map(String::as_str) != Some(langs[0])
        {
            fp.language_mode = "custom".into();
            fp.languages = langs.iter().map(|s| (*s).to_owned()).collect();
            fixed += 1;
        }
    }
    if fp.canvas == "real" && fp.webgl_image == "real" && fp.audio == "real" {
        fp.canvas = "noise".into();
        fp.webgl_image = "noise".into();
        fp.audio = "noise".into();
        fixed += 1;
    }
    let webgl_lower = fp.webgl_renderer.to_ascii_lowercase();
    if fp.os == "windows" && webgl_lower.contains("apple") {
        fp.webgl_vendor = "Google Inc. (NVIDIA)".into();
        fp.webgl_renderer =
            "ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)".into();
        fixed += 1;
    } else if fp.os == "macos" && webgl_lower.contains("direct3d") {
        fp.webgl_vendor = "Google Inc. (Apple)".into();
        fp.webgl_renderer =
            "ANGLE (Apple, ANGLE Metal Renderer: Apple M3, Unspecified Version)".into();
        fixed += 1;
    }
    if fp.fonts_mode == "custom" {
        let want_fonts = default_fonts_for_os(&fp.os);
        let win_only = ["segoe ui", "microsoft yahei", "consolas", "tahoma"];
        let mac_only = ["sf pro text", "pingfang sc", "menlo"];
        let conflict = (fp.os == "windows"
            && fp
                .fonts
                .iter()
                .any(|f| mac_only.contains(&f.trim().to_ascii_lowercase().as_str())))
            || (fp.os == "macos"
                && fp
                    .fonts
                    .iter()
                    .any(|f| win_only.contains(&f.trim().to_ascii_lowercase().as_str())));
        if conflict {
            fp.fonts = want_fonts;
            fixed += 1;
        }
    }
    if !fp.port_scan_protection {
        fp.port_scan_protection = true;
        fixed += 1;
    }
    if !(2..=32).contains(&fp.cpu_cores) {
        fp.cpu_cores = 8;
        fixed += 1;
    }
    if !(2..=64).contains(&fp.device_memory) {
        fp.device_memory = 16;
        fixed += 1;
    }
    fixed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geo_alignment_respects_blocks_validates_input_and_preserves_stronger_rtc() -> Result<()> {
        let mut cfg = ProfileConfig::default();
        cfg.fingerprint.geolocation_mode = "block".into();
        let mut probe = ProbeResult {
            ok: true,
            ip: "192.0.2.1".into(),
            timezone: "Europe/Paris".into(),
            latitude: Some(48.86),
            longitude: Some(2.35),
            country_code: "FR".into(),
            languages: vec!["fr-CA".into(), "fr".into()],
            ..Default::default()
        };
        let result = plan_geo_alignment(7, &mut cfg, &probe, "live_probe")?;
        assert_eq!(result.languages, probe.languages);
        assert_eq!(result.webrtc_mode, "disabled");
        assert!(result.latitude.is_none() && result.longitude.is_none());
        assert_eq!(cfg.fingerprint.geolocation_mode, "block");
        let stable = cfg.clone();
        probe.timezone = "No/Such_City".into();
        assert!(plan_geo_alignment(7, &mut cfg, &probe, "live_probe").is_err());
        probe.timezone = "Asia/Tokyo".into();
        probe.languages = vec!["not a language".into()];
        assert!(plan_geo_alignment(7, &mut cfg, &probe, "live_probe").is_err());
        assert_eq!(cfg, stable);
        cfg.fingerprint.geolocation_mode = "prompt".into();
        cfg.fingerprint.webrtc.clear();
        probe.longitude = None;
        probe.languages.clear();
        let result = plan_geo_alignment(7, &mut cfg, &probe, "cached_route")?;
        assert_eq!(result.webrtc_mode, "proxy_only");
        assert_eq!(result.languages[0], "fr-FR");
        assert!(result.latitude.is_none() && result.longitude.is_none());
        assert_eq!(cfg.fingerprint.geolocation_mode, "prompt");
        Ok(())
    }

    #[test]
    fn live_probe_keeps_the_hundred_point_scale_and_reports_unavailable_capabilities() {
        let cfg = ProfileConfig::default();
        let fp = &cfg.fingerprint;
        let mut live = LiveFingerprintProbe {
            user_agent_data_platform: "Windows".into(),
            intl_locale: fp.languages[0].clone(),
            languages: fp.languages.clone(),
            timezone: fp.timezone.clone(),
            screen_width: fp.screen_width.into(),
            screen_height: fp.screen_height.into(),
            avail_height: fp.screen_height.into(),
            webgl_vendor: fp.webgl_vendor.clone(),
            webgl_renderer: fp.webgl_renderer.clone(),
            iframe_available: true,
            iframe_webdriver_clean: true,
            worker_consistent: Some(true),
            ..Default::default()
        };
        let baseline = audit_profile_config(&cfg, None, &[], Some(&live));
        assert!(baseline.live_verified);
        assert_eq!(
            baseline
                .checks
                .iter()
                .map(|c| u16::from(c.max_score))
                .sum::<u16>(),
            100
        );
        assert_eq!(live_check(&cfg, &live).1, "pass");
        live.worker_consistent = None;
        let skipped = live_check(&cfg, &live);
        assert_eq!((skipped.0, skipped.1), (4, "warn"));
        assert!(skipped.2.contains("未验证 Worker"));
        live.worker_consistent = Some(false);
        assert_eq!(live_check(&cfg, &live).0, 3);
        live.iframe_webdriver_clean = false;
        live.intl_locale = "zh-CN".into();
        live.avail_height = live.screen_height + 1;
        live.user_agent_data_platform = "Android".into();
        live.webgl_vendor = "other".into();
        let bad = audit_profile_config(&cfg, None, &[], Some(&live));
        assert_eq!(bad.score + 4, baseline.score);
        let item = bad.checks.last().unwrap();
        assert_eq!(item.status, "fail");
        for term in ["iframe", "Worker", "Intl", "UA-CH", "屏幕", "WebGL"] {
            assert!(item.detail.contains(term));
        }
        assert!(!audit_profile_config(&cfg, None, &[], None).live_verified);
    }

    #[test]
    fn audit_detects_conflicts_and_auto_fix_raises_score_to_a_plus() {
        let mut cfg = ProfileConfig {
            proxy: "http://127.0.0.1:8080".into(),
            ..Default::default()
        };
        cfg.fingerprint.os = "windows".into();
        cfg.fingerprint.platform = "MacIntel".into();
        cfg.fingerprint.user_agent =
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/120.0.0.0".into();
        cfg.fingerprint.webrtc = "real".into();
        cfg.fingerprint.port_scan_protection = false;
        cfg.fingerprint.fonts_mode = "custom".into();
        cfg.fingerprint.fonts = vec!["SF Pro Text".into(), "PingFang SC".into()];
        cfg.fingerprint.webgl_renderer = "ANGLE (Apple, Apple M3)".into();

        let route = Route {
            id: "r1".into(),
            name: "Tokyo".into(),
            address: "http://127.0.0.1:8080".into(),
            country_code: "JP".into(),
            timezone: "Asia/Tokyo".into(),
            ..Default::default()
        };
        let detected = vec![DetectedEngine {
            family: "chromium".into(),
            name: "FP".into(),
            available: true,
            version: "148.0.7778.215".into(),
            path: "chrome.exe".into(),
            custom_path: String::new(),
            detected_name: "Fingerprint-Chromium".into(),
            is_fingerprint_patched: true,
            capabilities: vec![],
            active_kernel_id: String::new(),
            system_path: String::new(),
            system_name: String::new(),
            system_version: String::new(),
            fallback_notice: String::new(),
        }];

        let before = audit_profile_config(&cfg, Some(&route), &detected, None);
        assert!(
            before.score < 60,
            "expected low score before fix: {before:?}"
        );
        assert!(before.fixable_count >= 5);

        let fixed = auto_fix_profile_config(&mut cfg, Some(&route), &detected);
        assert!(fixed >= 5);
        let after = audit_profile_config(&cfg, Some(&route), &detected, None);
        assert_eq!(after.score, 100, "expected 100 after auto-fix: {after:?}");
        assert_eq!(after.grade, "A+");
        assert_eq!(after.fixable_count, 0);

        let fleet = audit_fleet_profiles(
            &[Profile {
                id: 1,
                config: after_cfg_clone(cfg),
                ..Default::default()
            }],
            &[route],
            &detected,
        );
        assert_eq!(fleet.total_profiles, 1);
        assert_eq!(fleet.average_score, 100);
        assert_eq!(fleet.a_plus_count, 1);
        assert_eq!(fleet.needs_fix_count, 0);
    }

    fn after_cfg_clone(c: ProfileConfig) -> ProfileConfig {
        c
    }
}
