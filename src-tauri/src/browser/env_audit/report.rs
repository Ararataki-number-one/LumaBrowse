//! Assemble the ten checks in their stable API order and grade the result.
use super::{hardware, identity, live, network, types::EnvironmentAuditReport};
use crate::browser::{
    engines::DetectedEngine, fingerprint::validate_fingerprint_coherence,
    page_automation::LiveFingerprintProbe,
};
use crate::core::model::{ProfileConfig, Route, now};

pub fn audit_profile_config(
    config: &ProfileConfig,
    linked_route: Option<&Route>,
    detected: &[DetectedEngine],
    live_probe: Option<&LiveFingerprintProbe>,
) -> EnvironmentAuditReport {
    let fp = &config.fingerprint;
    let has_proxy = !config.proxy.trim().is_empty() || linked_route.is_some();
    let issues = validate_fingerprint_coherence(fp);
    let verification = live_probe.map(|live| live::live_check(config, live));
    let live_verified = live_probe.is_some();
    let verified = matches!(verification, Some((_, "pass", _)));
    let checks = vec![
        identity::protection(fp),
        identity::kernel_tier(config, detected, verified),
        network::webrtc(fp, has_proxy),
        network::isolation(config, linked_route, has_proxy),
        identity::platform(config, detected, &issues),
        network::region(fp, linked_route),
        hardware::graphics(fp, &issues),
        hardware::fonts(fp, &issues),
        hardware::ports_and_hardware(fp, &issues),
        live::verification(verification),
    ];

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
