//! Seed integrity, active engine tier and operating system consistency.
use super::types::EnvironmentAuditItem;
use crate::browser::{
    engines::DetectedEngine,
    fingerprint::{CoherenceIssue, FingerprintConfig},
};
use crate::core::model::ProfileConfig;

/// 1. Core Fingerprint Protection & Seed Integrity (12 pts)
pub(super) fn protection(fp: &FingerprintConfig) -> EnvironmentAuditItem {
    let (score, status, detail, auto_fixable) = if !fp.enabled {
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
    EnvironmentAuditItem {
        id: "fp-core".into(),
        category: "指纹底座".into(),
        title: "46 项指纹防护与种子唯一性".into(),
        status: status.into(),
        score,
        max_score: 12,
        detail,
        fix_hint: "开启 46 项指纹保护并分配独立高熵随机种子".into(),
        auto_fixable,
    }
}

/// 2. Active Kernel Tier (14 pts)
pub(super) fn kernel_tier(
    config: &ProfileConfig,
    detected: &[DetectedEngine],
    verified: bool,
) -> EnvironmentAuditItem {
    let fp = &config.fingerprint;
    let eng = detected.iter().find(|e| e.family == config.runtime);
    let (score, status, detail) = match eng {
        Some(e) if e.available && e.is_fingerprint_patched => (
            14u8,
            "pass",
            format!("已命中 C++ 底层指纹核：{} {}", e.detected_name, e.version),
        ),
        // Stock engines can earn the remaining points only on a complete,
        // matching live sample. Static, blocked and failed probes keep their tier.
        Some(e)
            if e.available
                && matches!(e.family.as_str(), "chromium" | "servo")
                && fp.enabled
                && verified =>
        {
            (
                14u8,
                "pass",
                format!(
                    "{} {} 已通过主页面、iframe 和 Worker 实机一致性复验",
                    e.detected_name, e.version
                ),
            )
        }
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
            format!("系统浏览器 {} 尚未通过完整实机复验", e.detected_name),
        ),
        _ => (
            0u8,
            "fail",
            format!("未检测到可用的 {} 内核，请先在内核中心安装", config.runtime),
        ),
    };
    EnvironmentAuditItem {
        id: "kernel-tier".into(),
        category: "内核引擎".into(),
        title: "内核能力与运行环境验证".into(),
        status: status.into(),
        score,
        max_score: 14,
        detail,
        fix_hint: "请在可用内核中打开支持 WebGL、iframe 和 Worker 的页面再体检".into(),
        auto_fixable: false,
    }
}

/// 5. OS / UA / Platform / Kernel Major Consistency (14 pts)
pub(super) fn platform(
    config: &ProfileConfig,
    detected: &[DetectedEngine],
    issues: &[CoherenceIssue],
) -> EnvironmentAuditItem {
    let fp = &config.fingerprint;
    let mut os_mismatches = Vec::new();
    if issues.contains(&CoherenceIssue::Platform) {
        os_mismatches.push("Platform 与系统冲突");
    }
    if issues.contains(&CoherenceIssue::UserAgent) {
        os_mismatches.push("UA 与系统或浏览器版本冲突");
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
    let (score, status, detail, auto_fixable) = if !os_mismatches.is_empty() {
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
    EnvironmentAuditItem {
        id: "ua-os-consistency".into(),
        category: "身份一致".into(),
        title: "OS / UA / Platform / Client Hints 一致性".into(),
        status: status.into(),
        score,
        max_score: 14,
        detail,
        fix_hint: "自动重写一致的 UA、Platform 与激活内核主版本号".into(),
        auto_fixable,
    }
}
