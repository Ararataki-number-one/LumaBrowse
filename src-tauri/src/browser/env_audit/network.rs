//! Network privacy, proxy isolation and regional consistency checks.
use super::{geo::default_geo_for_country, types::EnvironmentAuditItem};
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::{ProfileConfig, Route};

/// 3. WebRTC Leak Defense (14 pts)
pub(super) fn webrtc(fp: &FingerprintConfig, has_proxy: bool) -> EnvironmentAuditItem {
    let (score, status, detail, auto_fixable) = if has_proxy && fp.webrtc == "real" {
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
    EnvironmentAuditItem {
        id: "webrtc-leak".into(),
        category: "网络防漏".into(),
        title: "WebRTC 真实 IP 防泄漏".into(),
        status: status.into(),
        score,
        max_score: 14,
        detail,
        fix_hint: "将 WebRTC 策略切换为 disabled（完全阻断非代理 UDP）".into(),
        auto_fixable,
    }
}

/// 4. DNS & ProxyBridge Isolation (12 pts)
pub(super) fn isolation(
    config: &ProfileConfig,
    linked_route: Option<&Route>,
    has_proxy: bool,
) -> EnvironmentAuditItem {
    let (score, status, detail, auto_fixable) = if !config.bridge_always && has_proxy {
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
    EnvironmentAuditItem {
        id: "dns-proxy".into(),
        category: "网络防漏".into(),
        title: "独立代理桥与 DNS 隧道隔离".into(),
        status: status.into(),
        score,
        max_score: 12,
        detail,
        fix_hint: "开启本地代理桥并绑定独立住宅代理节点".into(),
        auto_fixable,
    }
}

/// 6. Proxy Geo vs Timezone / Language Alignment (10 pts)
pub(super) fn region(fp: &FingerprintConfig, linked_route: Option<&Route>) -> EnvironmentAuditItem {
    let (score, status, detail, auto_fixable) = if let Some(route) = linked_route {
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
    EnvironmentAuditItem {
        id: "geo-tz-lang".into(),
        category: "地域一致".into(),
        title: "代理出口地域与时区 / 语言一致性".into(),
        status: status.into(),
        score,
        max_score: 10,
        detail,
        fix_hint: "自动将窗口时区与语言同步为代理节点出口地区".into(),
        auto_fixable,
    }
}
