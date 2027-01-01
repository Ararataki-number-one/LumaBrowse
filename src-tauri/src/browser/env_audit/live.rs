//! Live observations remain separate from static configuration checks.
use super::types::EnvironmentAuditItem;
use crate::browser::{fingerprint_script, page_automation::LiveFingerprintProbe};
use crate::core::model::ProfileConfig;

pub(super) fn live_check(
    cfg: &ProfileConfig,
    live: &LiveFingerprintProbe,
) -> (u8, &'static str, String) {
    let fp = &cfg.fingerprint;
    let mut issues = Vec::new();
    let mut unavailable = Vec::new();
    if live.webdriver {
        issues.push("浏览器报告 WebDriver 正在控制页面");
    }
    if live.date_string_offset_ok == Some(false) {
        issues.push("Date.toString() 的 GMT 偏移与 getTimezoneOffset() 不一致");
    }
    if live.stealth_to_string_ok == Some(false) {
        issues.push("userAgent 读取器或 Function.prototype.toString 缺少原生代码标记");
    }
    if fp.enabled {
        if live.platform != fp.platform || live.user_agent != fp.effective_user_agent() {
            issues.push("User-Agent 或平台与配置不一致");
        }
        if let Some(version) = live.ua_ch_platform_version.as_deref()
            && !version.is_empty()
            && version != fingerprint_script::platform_version(&fp.os, &fp.os_version)
        {
            issues.push("UA-CH 平台版本与配置不一致");
        }
        if live.hardware_concurrency != u64::from(fp.cpu_cores) {
            issues.push("CPU 核数与配置不一致");
        }
        match live.device_memory {
            None => unavailable.push("设备内存"),
            Some(ram) if ram != fp.device_memory => issues.push("设备内存与配置不一致"),
            _ => {}
        }
    }
    if live.user_agent_data_platform.is_empty() {
        unavailable.push("UA-CH");
    } else if fp.enabled && !live.user_agent_data_platform.eq_ignore_ascii_case(&fp.os) {
        issues.push("UA-CH 平台与配置不一致");
    }
    if fp.enabled && fp.timezone_mode != "system" && live.timezone != fp.timezone {
        issues.push("Intl 时区与配置不一致");
    }
    if fp.enabled
        && fp.language_mode != "system"
        && let Some(expected) = fp.languages.first()
        && ([
            &live.intl_locale,
            &live.number_locale,
            &live.collator_locale,
        ]
        .iter()
        .any(|locale| !locale.eq_ignore_ascii_case(expected))
            || live.languages != fp.languages)
    {
        issues.push("默认语言或 Intl 区域与配置不一致");
    }
    if live.avail_height > live.screen_height
        || (fp.enabled
            && fp.screen_mode == "custom"
            && (live.screen_width != u64::from(fp.screen_width)
                || live.screen_height != u64::from(fp.screen_height)
                || live.avail_height != u64::from(fp.avail_height())
                || (live.device_pixel_ratio - fp.device_pixel_ratio).abs() > 0.0001))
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
    } else if !live.iframe_consistent {
        issues.push("iframe 与主页面的环境不一致");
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

/// 10. Optional live verification shares the existing four-point allocation.
pub(super) fn verification(
    verification: Option<(u8, &'static str, String)>,
) -> EnvironmentAuditItem {
    let (score, status, detail) = match verification {
        Some(result) => result,
        None => (
            4u8,
            "pass",
            "仅检查配置，未取得实机数据。请在窗口启动后重新体检。".into(),
        ),
    };
    EnvironmentAuditItem {
        id: "automation-stealth".into(),
        category: "实机复验".into(),
        title: "页面、嵌入框架与 Worker 运行环境".into(),
        status: status.into(),
        score,
        max_score: 4,
        detail,
        fix_hint: "请核对地区、屏幕及图形设置。页面安全策略可能限制部分检查。".into(),
        auto_fixable: false,
    }
}
