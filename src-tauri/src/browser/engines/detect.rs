use super::candidates::{
    CAMOUCAT_CANDIDATES, CHROMIUM_CANDIDATES, SERVO_CANDIDATES, chromium_label,
    is_fingerprint_chromium_path, probe_version,
};
use super::types::{DetectedEngine, EngineKind, SYSTEM_KERNEL_ID};
use crate::browser::engine_manager::InstalledKernel;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn detect_engines(
    exe_dir: &Path,
    custom_paths: &BTreeMap<String, String>,
    active_kernels: &BTreeMap<String, String>,
    installed: &[InstalledKernel],
) -> Vec<DetectedEngine> {
    detect_with(exe_dir, custom_paths, active_kernels, installed, |key| {
        std::env::var_os(key).map(PathBuf::from)
    })
}

fn detect_with(
    exe_dir: &Path,
    custom_paths: &BTreeMap<String, String>,
    active_kernels: &BTreeMap<String, String>,
    installed: &[InstalledKernel],
    env_dir: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<DetectedEngine> {
    let mut engines = Vec::with_capacity(3);

    // 1. Chromium family: detect system browser separately so user can always switch between managed & system kernels
    let custom_cr = custom_paths
        .get("chromium")
        .map(|s| s.trim())
        .unwrap_or_default();
    let system_cr = [
        PathBuf::from(custom_cr),
        exe_dir.join(r"engines\fp-chromium\chrome.exe"),
        exe_dir.join(r"engines\chromium\chrome.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .map(|p| {
        let patched = is_fingerprint_chromium_path(&p, "");
        let ver = probe_version(&p, EngineKind::Chromium).unwrap_or_default();
        (p.clone(), chromium_label(&p).to_owned(), ver, patched)
    })
    .or_else(|| {
        CHROMIUM_CANDIDATES.iter().find_map(|&(key, rel, label)| {
            let base = env_dir(key).filter(|p| !p.as_os_str().is_empty())?;
            let p = base.join(rel);
            if p.is_file() {
                let ver = probe_version(&p, EngineKind::Chromium).unwrap_or_default();
                Some((p, label.to_owned(), ver, false))
            } else {
                None
            }
        })
    });

    let active_cr_pref = active_kernels
        .get("chromium")
        .map(|s| s.trim())
        .unwrap_or_default();
    let cr_selected = if active_cr_pref == SYSTEM_KERNEL_ID {
        system_cr
            .clone()
            .map(|(p, lbl, ver, patched)| (p, lbl, ver, patched, SYSTEM_KERNEL_ID.to_owned()))
    } else {
        let chosen_managed = if !active_cr_pref.is_empty() {
            installed.iter().find(|k| {
                k.family == "chromium"
                    && k.id == active_cr_pref
                    && Path::new(&k.executable).is_file()
            })
        } else {
            None
        }
        .or_else(|| {
            installed.iter().find(|k| {
                k.family == "chromium"
                    && k.is_fingerprint_patched
                    && Path::new(&k.executable).is_file()
            })
        })
        .or_else(|| {
            installed
                .iter()
                .find(|k| k.family == "chromium" && Path::new(&k.executable).is_file())
        });
        chosen_managed
            .map(|k| {
                (
                    PathBuf::from(&k.executable),
                    k.name.clone(),
                    k.version.clone(),
                    k.is_fingerprint_patched,
                    k.id.clone(),
                )
            })
            .or_else(|| {
                system_cr.clone().map(|(p, lbl, ver, patched)| {
                    (p, lbl, ver, patched, SYSTEM_KERNEL_ID.to_owned())
                })
            })
    };
    let (cr_avail, cr_path, cr_label, cr_ver, cr_patched, cr_active_id) = match cr_selected {
        Some((p, lbl, ver, patched, aid)) => (
            true,
            p.to_string_lossy().into_owned(),
            lbl,
            ver,
            patched,
            aid,
        ),
        None => (
            false,
            String::new(),
            String::new(),
            String::new(),
            false,
            String::new(),
        ),
    };
    let (sys_cr_path, sys_cr_name, sys_cr_ver) = match system_cr {
        Some((p, lbl, ver, _)) => (p.to_string_lossy().into_owned(), lbl, ver),
        None => (String::new(), String::new(), String::new()),
    };
    let mut cr_fallback_notice = String::new();
    if !custom_cr.is_empty() && !Path::new(custom_cr).is_file() {
        cr_fallback_notice = if cr_avail {
            format!("自定义 Chromium 内核路径缺失（{custom_cr}），已自动回退至 {cr_label}")
        } else {
            format!("自定义 Chromium 内核路径缺失（{custom_cr}），请在「内核中心」重新指定或下载")
        };
    } else if !active_cr_pref.is_empty()
        && active_cr_pref != SYSTEM_KERNEL_ID
        && !installed.iter().any(|k| {
            k.family == "chromium" && k.id == active_cr_pref && Path::new(&k.executable).is_file()
        })
        && cr_avail
    {
        cr_fallback_notice =
            format!("已配置的托管内核「{active_cr_pref}」文件缺失，已平滑回退至 {cr_label}");
    }
    engines.push(DetectedEngine {
        family: "chromium".into(),
        name: "Fingerprint-Chromium / Chrome".into(),
        available: cr_avail,
        version: cr_ver,
        path: cr_path,
        custom_path: custom_cr.into(),
        detected_name: cr_label,
        is_fingerprint_patched: cr_patched,
        capabilities: vec![
            "C++ 指纹内核优先",
            "持久 CDP 标签与 Cookie",
            "原生扩展加载",
            "SOCKS5 认证",
            "热切代理",
        ],
        active_kernel_id: cr_active_id,
        system_path: sys_cr_path,
        system_name: sys_cr_name,
        system_version: sys_cr_ver,
        fallback_notice: cr_fallback_notice,
    });

    // 2. Camoucat / Camoufox (Gecko C++ fingerprint family)
    let custom_cc = custom_paths
        .get("camoucat")
        .or_else(|| custom_paths.get("camoufox"))
        .map(|s| s.trim())
        .unwrap_or_default();
    let system_cc = [
        PathBuf::from(custom_cc),
        exe_dir.join(r"engines\camoucat\camoucat.exe"),
        exe_dir.join(r"engines\camoufox\camoufox.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .map(|p| {
        let lbl = if p
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("camoufox.exe"))
        {
            "Camoufox (Gecko)"
        } else {
            "Camoucat (Gecko)"
        };
        let ver = probe_version(&p, EngineKind::Camoucat).unwrap_or_default();
        (p, lbl.to_owned(), ver)
    })
    .or_else(|| {
        CAMOUCAT_CANDIDATES.iter().find_map(|&(key, rel, label)| {
            let base = env_dir(key).filter(|p| !p.as_os_str().is_empty())?;
            let p = base.join(rel);
            if p.is_file() {
                let ver = probe_version(&p, EngineKind::Camoucat).unwrap_or_default();
                Some((p, label.to_owned(), ver))
            } else {
                None
            }
        })
    });
    let active_cc_pref = active_kernels
        .get("camoucat")
        .map(|s| s.trim())
        .unwrap_or_default();
    let cc_selected = if active_cc_pref == SYSTEM_KERNEL_ID {
        system_cc
            .clone()
            .map(|(p, lbl, ver)| (p, lbl, ver, SYSTEM_KERNEL_ID.to_owned()))
    } else {
        let chosen_managed = if !active_cc_pref.is_empty() {
            installed.iter().find(|k| {
                k.family == "camoucat"
                    && k.id == active_cc_pref
                    && Path::new(&k.executable).is_file()
            })
        } else {
            None
        }
        .or_else(|| {
            installed
                .iter()
                .find(|k| k.family == "camoucat" && Path::new(&k.executable).is_file())
        });
        chosen_managed
            .map(|k| {
                (
                    PathBuf::from(&k.executable),
                    k.name.clone(),
                    k.version.clone(),
                    k.id.clone(),
                )
            })
            .or_else(|| {
                system_cc
                    .clone()
                    .map(|(p, lbl, ver)| (p, lbl, ver, SYSTEM_KERNEL_ID.to_owned()))
            })
    };
    let (cc_avail, cc_path, cc_label, cc_ver, cc_active_id) = match cc_selected {
        Some((p, lbl, ver, aid)) => (true, p.to_string_lossy().into_owned(), lbl, ver, aid),
        None => (
            false,
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ),
    };
    let (sys_cc_path, sys_cc_name, sys_cc_ver) = match system_cc {
        Some((p, lbl, ver)) => (p.to_string_lossy().into_owned(), lbl, ver),
        None => (String::new(), String::new(), String::new()),
    };
    let mut cc_fallback_notice = String::new();
    if !custom_cc.is_empty() && !Path::new(custom_cc).is_file() {
        cc_fallback_notice = if cc_avail {
            format!("自定义 Camoucat 内核路径缺失（{custom_cc}），已自动回退至 {cc_label}")
        } else {
            format!("自定义 Camoucat 内核路径缺失（{custom_cc}），请在「内核中心」重新指定或下载")
        };
    }
    engines.push(DetectedEngine {
        family: "camoucat".into(),
        name: "Camoucat (Gecko C++ 指纹)".into(),
        available: cc_avail,
        version: cc_ver,
        path: cc_path,
        custom_path: custom_cc.into(),
        detected_name: cc_label,
        is_fingerprint_patched: true,
        capabilities: vec![
            "Gecko C++ 底层指纹",
            "高风控站点推荐",
            "SOCKS5 认证",
            "热切代理",
        ],
        active_kernel_id: cc_active_id,
        system_path: sys_cc_path,
        system_name: sys_cc_name,
        system_version: sys_cc_ver,
        fallback_notice: cc_fallback_notice,
    });

    // 3. Servo (Linux Foundation / Rust native parallel layout & WebRender GPU engine)
    let custom_sv = custom_paths
        .get("servo")
        .map(|s| s.trim())
        .unwrap_or_default();
    let system_sv = [
        PathBuf::from(custom_sv),
        exe_dir.join(r"engines\servo\servoshell.exe"),
        exe_dir.join(r"engines\servo\servo.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .map(|p| {
        let ver = probe_version(&p, EngineKind::Servo).unwrap_or_default();
        (p, "Servo (Rust)".to_owned(), ver)
    })
    .or_else(|| {
        SERVO_CANDIDATES.iter().find_map(|&(key, rel, label)| {
            let base = env_dir(key).filter(|p| !p.as_os_str().is_empty())?;
            let p = base.join(rel);
            if p.is_file() {
                let ver = probe_version(&p, EngineKind::Servo).unwrap_or_default();
                Some((p, label.to_owned(), ver))
            } else {
                None
            }
        })
    });
    let active_sv_pref = active_kernels
        .get("servo")
        .map(|s| s.trim())
        .unwrap_or_default();
    let sv_selected = if active_sv_pref == SYSTEM_KERNEL_ID {
        system_sv
            .clone()
            .map(|(p, lbl, ver)| (p, lbl, ver, SYSTEM_KERNEL_ID.to_owned()))
    } else {
        let chosen_managed = if !active_sv_pref.is_empty() {
            installed.iter().find(|k| {
                k.family == "servo" && k.id == active_sv_pref && Path::new(&k.executable).is_file()
            })
        } else {
            None
        }
        .or_else(|| {
            installed
                .iter()
                .find(|k| k.family == "servo" && Path::new(&k.executable).is_file())
        });
        chosen_managed
            .map(|k| {
                (
                    PathBuf::from(&k.executable),
                    k.name.clone(),
                    k.version.clone(),
                    k.id.clone(),
                )
            })
            .or_else(|| {
                system_sv
                    .clone()
                    .map(|(p, lbl, ver)| (p, lbl, ver, SYSTEM_KERNEL_ID.to_owned()))
            })
    };
    let (sv_avail, sv_path, sv_label, sv_ver, sv_active_id) = match sv_selected {
        Some((p, lbl, ver, aid)) => (true, p.to_string_lossy().into_owned(), lbl, ver, aid),
        None => (
            false,
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ),
    };
    let (sys_sv_path, sys_sv_name, sys_sv_ver) = match system_sv {
        Some((p, lbl, ver)) => (p.to_string_lossy().into_owned(), lbl, ver),
        None => (String::new(), String::new(), String::new()),
    };
    let mut sv_fallback_notice = String::new();
    if !custom_sv.is_empty() && !Path::new(custom_sv).is_file() {
        sv_fallback_notice = if sv_avail {
            format!("自定义 Servo 内核路径缺失（{custom_sv}），已自动回退至 {sv_label}")
        } else {
            format!("自定义 Servo 内核路径缺失（{custom_sv}），请在「内核中心」重新指定或下载")
        };
    }
    engines.push(DetectedEngine {
        family: "servo".into(),
        name: "Servo (Rust 并行渲染内核)".into(),
        available: sv_avail,
        version: sv_ver,
        path: sv_path,
        custom_path: custom_sv.into(),
        detected_name: sv_label,
        is_fingerprint_patched: false,
        capabilities: vec![
            "Rust 内存安全并行排版",
            "46 项指纹注入 + 原生 prefs",
            "WebRTC / 地理 / 语言隔离",
            "本地代理桥热切",
            "定时拉取更新与一键维修",
        ],
        active_kernel_id: sv_active_id,
        system_path: sys_sv_path,
        system_name: sys_sv_name,
        system_version: sys_sv_ver,
        fallback_notice: sv_fallback_notice,
    });

    engines
}
