use super::candidates::is_fingerprint_chromium_path;
use super::types::{DetectedEngine, EngineKind, SYSTEM_KERNEL_ID};
use crate::browser::engine_manager::InstalledKernel;
use crate::core::vault::Result;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct ResolvedEngine {
    pub kind: EngineKind,
    pub executable: PathBuf,
    pub label: String,
    pub version: String,
    pub is_fingerprint_patched: bool,
    pub fallback_notice: Option<String>,
}

/// Priority resolution:
/// 1) Pinned `runtime_version` (falls back smoothly with notice if deleted from disk)
/// 2) `active_kernels[family]`
/// 3) Installed `Fingerprint-Chromium` (for chromium) / installed `Camoucat` (for camoucat)
/// 4) Local detected Chrome/Edge/Brave (or fallback to Camoucat if Chromium unavailable)
pub fn resolve_executable(
    requested: EngineKind,
    runtime_version: &str,
    active_kernels: &BTreeMap<String, String>,
    installed: &[InstalledKernel],
    detected: &[DetectedEngine],
) -> Result<ResolvedEngine> {
    let family = requested.as_str();
    let pinned = runtime_version.trim();
    let mut fallback_notice: Option<String> = detected
        .iter()
        .find(|e| e.family == family && !e.fallback_notice.is_empty())
        .map(|e| e.fallback_notice.clone());

    if !pinned.is_empty() {
        if let Some(k) = installed
            .iter()
            .find(|k| k.id == pinned && k.family == family && Path::new(&k.executable).is_file())
        {
            return Ok(ResolvedEngine {
                kind: requested,
                executable: PathBuf::from(&k.executable),
                label: k.name.clone(),
                version: k.version.clone(),
                is_fingerprint_patched: k.is_fingerprint_patched,
                fallback_notice,
            });
        }
        fallback_notice = Some(format!(
            "窗口绑定的内核版本「{pinned}」文件缺失，已平滑回退至当前可用真实内核"
        ));
    }
    if let Some(active_id) = active_kernels
        .get(family)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
    {
        if active_id == SYSTEM_KERNEL_ID {
            if let Some(d) = detected.iter().find(|e| {
                e.family == family
                    && !e.system_path.is_empty()
                    && Path::new(&e.system_path).is_file()
            }) {
                let p = PathBuf::from(&d.system_path);
                let patched =
                    requested == EngineKind::Camoucat || is_fingerprint_chromium_path(&p, "");
                return Ok(ResolvedEngine {
                    kind: requested,
                    executable: p,
                    label: if d.system_name.is_empty() {
                        d.name.clone()
                    } else {
                        d.system_name.clone()
                    },
                    version: d.system_version.clone(),
                    is_fingerprint_patched: patched,
                    fallback_notice,
                });
            }
        } else if let Some(k) = installed
            .iter()
            .find(|k| k.id == active_id && k.family == family && Path::new(&k.executable).is_file())
        {
            return Ok(ResolvedEngine {
                kind: requested,
                executable: PathBuf::from(&k.executable),
                label: k.name.clone(),
                version: k.version.clone(),
                is_fingerprint_patched: k.is_fingerprint_patched,
                fallback_notice,
            });
        }
    }
    if requested == EngineKind::Chromium
        && let Some(fp_k) = installed.iter().find(|k| {
            k.family == "chromium" && k.is_fingerprint_patched && Path::new(&k.executable).is_file()
        })
    {
        return Ok(ResolvedEngine {
            kind: EngineKind::Chromium,
            executable: PathBuf::from(&fp_k.executable),
            label: fp_k.name.clone(),
            version: fp_k.version.clone(),
            is_fingerprint_patched: true,
            fallback_notice,
        });
    }
    if let Some(d) = detected
        .iter()
        .find(|e| e.family == family && e.available && Path::new(&e.path).is_file())
    {
        return Ok(ResolvedEngine {
            kind: requested,
            executable: PathBuf::from(&d.path),
            label: if d.detected_name.is_empty() {
                d.name.clone()
            } else {
                d.detected_name.clone()
            },
            version: d.version.clone(),
            is_fingerprint_patched: d.is_fingerprint_patched,
            fallback_notice,
        });
    }
    // Smooth fallback if Chromium was requested but only Camoucat is available (or vice versa)
    if let Some(other) = detected
        .iter()
        .find(|e| e.available && Path::new(&e.path).is_file())
    {
        let notice = fallback_notice.unwrap_or_else(|| {
            format!(
                "请求的 {} 内核不可用，已平滑回退至 {}",
                family, other.detected_name
            )
        });
        return Ok(ResolvedEngine {
            kind: EngineKind::parse(&other.family),
            executable: PathBuf::from(&other.path),
            label: other.detected_name.clone(),
            version: other.version.clone(),
            is_fingerprint_patched: other.is_fingerprint_patched,
            fallback_notice: Some(notice),
        });
    }
    Err("未检测到可用浏览器内核，请在「内核中心」一键下载 Fingerprint-Chromium 或 Camoucat".into())
}
