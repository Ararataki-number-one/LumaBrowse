//! Hardware, graphics, font and local port protection checks.
use super::types::EnvironmentAuditItem;
use crate::browser::fingerprint::{CoherenceIssue, FingerprintConfig};

/// 7. Canvas / WebGL / Audio / ClientRects Entropy Matrix (10 pts)
pub(super) fn graphics(fp: &FingerprintConfig, issues: &[CoherenceIssue]) -> EnvironmentAuditItem {
    let webgl_os_conflict = issues.contains(&CoherenceIssue::Gpu);
    let all_real = fp.canvas == "real" && fp.webgl_image == "real" && fp.audio == "real";
    let (score, status, detail, auto_fixable) = if webgl_os_conflict {
        (
            3u8,
            "fail",
            format!(
                "WebGL 厂商或渲染器 ({}) 与系统 ({}) 不匹配",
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
    EnvironmentAuditItem {
        id: "entropy-matrix".into(),
        category: "硬件熵值".into(),
        title: "Canvas / WebGL / Audio 噪点与 GPU 真实性".into(),
        status: status.into(),
        score,
        max_score: 10,
        detail,
        fix_hint: "切换均衡确定性噪点并按 OS 对齐真实 GPU Renderer".into(),
        auto_fixable,
    }
}

/// 8. Font Authenticity (6 pts)
pub(super) fn fonts(fp: &FingerprintConfig, issues: &[CoherenceIssue]) -> EnvironmentAuditItem {
    let font_conflict = issues.contains(&CoherenceIssue::Fonts);
    let (score, status, detail, auto_fixable) = if font_conflict {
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
    EnvironmentAuditItem {
        id: "fonts-auth".into(),
        category: "字体指纹".into(),
        title: "字体白名单跨平台冲突检测".into(),
        status: status.into(),
        score,
        max_score: 6,
        detail,
        fix_hint: "重置为当前操作系统原生常见字体组合".into(),
        auto_fixable,
    }
}

/// 9. Port-Scan Protection & Hardware Plausibility (4 pts)
pub(super) fn ports_and_hardware(
    fp: &FingerprintConfig,
    issues: &[CoherenceIssue],
) -> EnvironmentAuditItem {
    let hw_ok = !issues.iter().any(|i| {
        matches!(
            i,
            CoherenceIssue::Cores | CoherenceIssue::Memory | CoherenceIssue::Screen
        )
    });
    let (score, status, detail, auto_fixable) = if !fp.port_scan_protection {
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
                "硬件或屏幕与系统不符（{} 核 / {} GB / {}×{} / DPR {}）",
                fp.cpu_cores,
                fp.device_memory,
                fp.screen_width,
                fp.screen_height,
                fp.device_pixel_ratio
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
    EnvironmentAuditItem {
        id: "ports-hw".into(),
        category: "边界防护".into(),
        title: "端口扫描防护与硬件规格自然度".into(),
        status: status.into(),
        score,
        max_score: 4,
        detail,
        fix_hint: "开启本地端口扫描防护，按系统修复 CPU、内存与屏幕参数".into(),
        auto_fixable,
    }
}
