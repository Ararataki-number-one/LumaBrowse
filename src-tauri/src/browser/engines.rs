//! Real browser engine discovery, priority resolution (Fingerprint-Chromium > local Chrome/Edge > Camoucat),
//! C++ fingerprint launch flag generation, and isolated process spawning.
//! WebView2 browsing shell is permanently removed in v2.0.
use crate::browser::engine_manager::InstalledKernel;
use crate::browser::fingerprint::FingerprintConfig;
use crate::browser::fingerprint_script;
use crate::browser::win32_layout::{self, BrowserProcess};
use crate::core::model::{Profile, normalize_runtime};
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    #[default]
    Visible,
    Headless,
    Stealth,
}

impl LaunchMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "headless" | "ai" | "background" => Self::Headless,
            "stealth" | "hidden" => Self::Stealth,
            _ => Self::Visible,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Headless => "headless",
            Self::Stealth => "stealth",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Chromium,
    Camoucat,
    Servo,
}

impl EngineKind {
    pub fn parse(s: &str) -> Self {
        match normalize_runtime(s).as_str() {
            "camoucat" => Self::Camoucat,
            "servo" => Self::Servo,
            _ => Self::Chromium,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chromium => "chromium",
            Self::Camoucat => "camoucat",
            Self::Servo => "servo",
        }
    }
}

pub const SYSTEM_KERNEL_ID: &str = "__system__";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedEngine {
    pub family: String,
    pub name: String,
    pub available: bool,
    pub version: String,
    pub path: String,
    pub custom_path: String,
    pub detected_name: String,
    pub is_fingerprint_patched: bool,
    pub capabilities: Vec<&'static str>,
    #[serde(default)]
    pub active_kernel_id: String,
    #[serde(default)]
    pub system_path: String,
    #[serde(default)]
    pub system_name: String,
    #[serde(default)]
    pub system_version: String,
    #[serde(default)]
    pub fallback_notice: String,
}

type Candidate = (&'static str, &'static str, &'static str);

const CHROMIUM_CANDIDATES: &[Candidate] = &[
    (
        "ProgramFiles",
        r"Google\Chrome\Application\chrome.exe",
        "Google Chrome",
    ),
    (
        "ProgramFiles(x86)",
        r"Google\Chrome\Application\chrome.exe",
        "Google Chrome",
    ),
    (
        "LOCALAPPDATA",
        r"Google\Chrome\Application\chrome.exe",
        "Google Chrome",
    ),
    (
        "LOCALAPPDATA",
        r"Chromium\Application\chrome.exe",
        "Chromium",
    ),
    (
        "ProgramFiles",
        r"BraveSoftware\Brave-Browser\Application\brave.exe",
        "Brave",
    ),
    (
        "ProgramFiles(x86)",
        r"Microsoft\Edge\Application\msedge.exe",
        "Microsoft Edge",
    ),
    (
        "ProgramFiles",
        r"Microsoft\Edge\Application\msedge.exe",
        "Microsoft Edge",
    ),
];

const CAMOUCAT_CANDIDATES: &[Candidate] = &[
    (
        "LOCALAPPDATA",
        r"camoucat\camoucat\Cache\camoucat.exe",
        "Camoucat",
    ),
    ("APPDATA", r"camoucat\camoucat.exe", "Camoucat"),
    ("ProgramFiles", r"Camoucat\camoucat.exe", "Camoucat"),
    (
        "LOCALAPPDATA",
        r"camoufox\camoufox\Cache\camoufox.exe",
        "Camoufox (Gecko)",
    ),
    ("APPDATA", r"camoufox\camoufox.exe", "Camoufox (Gecko)"),
    ("ProgramFiles", r"Camoufox\camoufox.exe", "Camoufox (Gecko)"),
];

const SERVO_CANDIDATES: &[Candidate] = &[
    ("LOCALAPPDATA", r"servo\servoshell.exe", "Servo (Rust)"),
    ("LOCALAPPDATA", r"servo\servo.exe", "Servo (Rust)"),
    ("ProgramFiles", r"Servo\servoshell.exe", "Servo (Rust)"),
    ("ProgramFiles", r"Servo\servo.exe", "Servo (Rust)"),
];

pub fn is_fingerprint_chromium_path(path: &Path, runtime_version: &str) -> bool {
    let lv = runtime_version.to_ascii_lowercase();
    let lp = path.to_string_lossy().to_ascii_lowercase();
    lv.starts_with("fp-chromium")
        || lp.contains("fp-chromium")
        || lp.contains("fingerprint-chromium")
}

fn chromium_label(path: &Path) -> &'static str {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("fp-chromium") || lower.contains("fingerprint-chromium") {
        "Fingerprint-Chromium"
    } else if lower.ends_with("msedge.exe") {
        "Microsoft Edge"
    } else if lower.ends_with("brave.exe") {
        "Brave"
    } else if lower.contains("ungoogled") {
        "Ungoogled-Chromium"
    } else if lower.contains(r"google\chrome\") {
        "Google Chrome"
    } else {
        "Chromium"
    }
}

pub fn probe_version(path: &Path, kind: EngineKind) -> Option<String> {
    let dir = path.parent()?;
    if kind == EngineKind::Servo {
        // Parse version from parent or grandparent directory name (e.g. `servo-0.9.0`) without spawning subprocesses.
        for anc in [Some(dir), dir.parent()] {
            if let Some(name) = anc.and_then(|d| d.file_name()).and_then(|s| s.to_str()) {
                let cleaned = name
                    .strip_prefix("servo-")
                    .or_else(|| name.strip_prefix("Servo-"))
                    .or_else(|| name.strip_prefix('v'));
                if let Some(ver) = cleaned
                    && ver.starts_with(|c: char| c.is_ascii_digit())
                    && ver.contains('.')
                    && ver.len() <= 32
                {
                    return Some(ver.to_owned());
                }
            }
        }
        return None;
    }
    if kind == EngineKind::Camoucat {
        let mut ini = String::new();
        fs::File::open(dir.join("application.ini"))
            .ok()?
            .take(64 * 1024)
            .read_to_string(&mut ini)
            .ok()?;
        return ini.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            (key.trim() == "Version" && !value.is_empty() && value.len() <= 64)
                .then(|| value.to_owned())
        });
    }
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let mut parts = name.split('.');
            let mut numbers = [0u32; 4];
            for n in &mut numbers {
                let part = parts.next()?;
                if !part.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                *n = part.parse().ok()?;
            }
            (parts.next().is_none() && entry.file_type().ok()?.is_dir()).then_some((numbers, name))
        })
        .max()
        .map(|(_, name)| name)
}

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

#[derive(Clone)]
pub struct LaunchSpec {
    pub profile_id: u32,
    pub kind: EngineKind,
    pub executable: PathBuf,
    pub engine_version: String,
    pub is_fingerprint_patched: bool,
    pub profile_dir: PathBuf,
    pub proxy_url: Option<String>,
    pub cdp_port: Option<u16>,
    pub webdriver_port: Option<u16>,
    pub extensions: Vec<String>,
    pub urls: Vec<String>,
    pub background: bool,
    pub launch_mode: LaunchMode,
    pub dark: bool,
    pub performance_mode: String,
}

impl LaunchSpec {
    fn directory(&self) -> Result<&str> {
        self.profile_dir
            .to_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "环境目录无效".into())
    }

    fn bridge_port(&self) -> Result<Option<u16>> {
        self.proxy_url
            .as_deref()
            .map(|url| {
                url.strip_prefix("http://127.0.0.1:")
                    .filter(|port| port.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|port| port.parse().ok())
                    .filter(|&port| port != 0)
                    .ok_or_else(|| "本地代理桥地址无效".into())
            })
            .transpose()
    }

    fn append_urls(&self, args: &mut Vec<String>) -> Result<()> {
        if self.urls.is_empty() {
            args.push("about:blank".into());
        } else {
            for url in &self.urls {
                if url != "about:blank" && !valid(url) {
                    return Err("启动页网址无效".into());
                }
                args.push(url.clone());
            }
        }
        Ok(())
    }
}

fn format_accept_lang(langs: &[String]) -> String {
    // adryfish/fingerprint-chromium parses `--accept-lang` directly into `navigator.languages`
    // and builds HTTP `Accept-Language` q-weights automatically, so pass clean comma-separated tags.
    langs
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

fn fp_platform_version(os: &str, os_version: &str) -> String {
    match os {
        "windows" => match os_version.trim() {
            "11" => "15.0.0".into(),
            "10" | "" => "10.0.19045".into(),
            other if other.contains('.') => other.to_owned(),
            other => format!("{other}.0.0"),
        },
        "macos" => {
            let v = os_version.trim();
            if v.is_empty() {
                "15.2.0".into()
            } else if v.matches('.').count() >= 2 {
                v.to_owned()
            } else {
                format!("{v}.0")
            }
        }
        "linux" => "6.8.0".into(),
        _ => "15.0.0".into(),
    }
}

pub fn build_chromium_flags(profile: &Profile, spec: &LaunchSpec) -> Result<Vec<String>> {
    let config = &profile.config;
    let fp = &config.fingerprint;
    let is_fp = spec.is_fingerprint_patched
        || is_fingerprint_chromium_path(&spec.executable, &config.runtime_version);
    let mut args = vec![
        format!("--user-data-dir={}", spec.directory()?),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-sync".into(),
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--disable-domain-reliability".into(),
        "--disable-breakpad".into(),
        "--disable-client-side-phishing-detection".into(),
        "--metrics-recording-only".into(),
        "--no-pings".into(),
        format!("--window-size={},{}", config.width, config.height),
    ];
    // Strip zero-fingerprint-impact Chrome background daemons (spare renderer, ML optimization
    // downloads, Cast/MediaRouter, Translate) so every window is BOTH faster and lighter (-60~100 MB).
    // Never pass `--optimize-for-size` or `--disable-gpu-shader-disk-cache`: they cause V8 GC
    // stop-the-world pauses and CPU shader recompilation hitches on modern web apps.
    let perf = match spec.performance_mode.as_str() {
        "balanced" => "balanced",
        "ultra" => "ultra",
        _ => "eco",
    };
    let mut disable_features = vec![
        "SpareRendererForSitePerProcess",
        "OptimizationHints",
        "OptimizationGuideModelDownloading",
        "MediaRouter",
        "DialMediaRouteProvider",
        "InterestFeedContentSuggestions",
        "Translate",
        "PreloadMediaEngagementData",
    ];
    if perf != "balanced" {
        disable_features.push("SkiaGraphite");
        disable_features.push("Vulkan");
        disable_features.push("UseVulkan");
        args.push("--enable-features=HighEfficiencyModeAvailable,MemoryPurgeInBackground".into());
    }
    if perf == "ultra" {
        disable_features.push("BackForwardCache");
        args.push("--disable-back-forward-cache".into());
    }
    args.push(format!("--disable-features={}", disable_features.join(",")));
    let is_ultra_headless = spec.launch_mode == LaunchMode::Headless && perf == "ultra";
    match perf {
        "ultra" => {
            args.push("--renderer-process-limit=3".into());
            args.push("--process-per-site".into());
            args.push("--disk-cache-size=33554432".into());
            args.push("--media-cache-size=33554432".into());
        }
        "eco" => {
            // Keep full V8 TurboFan speed & generous renderer isolation so heavy AI/SaaS apps
            // stay 100% silky while Chrome's native Memory Saver reclaims idle background tabs.
            args.push("--disk-cache-size=134217728".into());
            args.push("--media-cache-size=67108864".into());
        }
        _ => {}
    }
    if is_ultra_headless {
        // Ultra Headless skips the GPU process completely for maximum multi-instance RAM savings.
        args.push("--disable-gpu".into());
        args.push("--disable-gpu-compositing".into());
        if !config.mute {
            args.push("--mute-audio".into());
        }
    } else if !(fp.enabled && !fp.hardware_acceleration) {
        // Native ANGLE D3D11 with disk shader cache enabled = butter-smooth 60/120Hz scrolling.
        // In eco/ultra prefer low-power iGPU on dual-GPU laptops without affecting WebGL fingerprints.
        if perf != "balanced" {
            args.push("--force_low_power_gpu".into());
            args.push("--use-angle=d3d11".into());
        }
        args.push("--enable-gpu-rasterization".into());
        if spec.launch_mode == LaunchMode::Headless && !config.mute {
            args.push("--mute-audio".into());
        }
    }
    // Fingerprint-Chromium natively suppresses webdriver without triggering the unsupported-flag infobar;
    // keep the flag only for standard system Chrome/Edge fallback engines.
    if !is_fp {
        args.push("--disable-blink-features=AutomationControlled".into());
    }
    if fp.language_mode != "system"
        && let Some(language) = fp.languages.first()
    {
        args.push(format!("--lang={language}"));
        if is_fp {
            let accept = format_accept_lang(&fp.languages);
            if !accept.is_empty() {
                args.push(format!("--accept-lang={accept}"));
            }
        }
    }
    // On Fingerprint-Chromium with auto UA, let C++ --fingerprint-brand/platform synthesize 100% native UA + Client Hints + GREASE
    if fp.enabled && (!is_fp || fp.user_agent_mode == "custom") && !fp.user_agent.is_empty() {
        args.push(format!("--user-agent={}", fp.effective_user_agent()));
    }
    if fp.enabled && !fp.hardware_acceleration {
        args.push("--disable-gpu".into());
    }
    if fp.enabled && matches!(fp.webrtc.as_str(), "disabled" | "proxy_only" | "replace") {
        args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into());
        args.push("--enforce-webrtc-ip-permission-check".into());
        if is_fp {
            args.push("--disable-non-proxied-udp".into());
        }
    }
    if fp.enabled && is_fp {
        let seed32 = ((fp.seed ^ (fp.seed >> 32)) as u32).max(1);
        let plat = match fp.os.as_str() {
            "macos" => "macos",
            "linux" => "linux",
            _ => "windows",
        };
        let plat_ver = fp_platform_version(plat, &fp.os_version);
        let brand_ver = if fp.user_agent_mode == "auto" && !spec.engine_version.trim().is_empty() {
            spec.engine_version.trim().to_owned()
        } else if !fp.browser_version.trim().is_empty() {
            format!("{}.0.0.0", fp.browser_version.trim())
        } else {
            String::new()
        };
        args.push(format!("--fingerprint={seed32}"));
        args.push(format!("--fingerprint-platform={plat}"));
        args.push(format!("--fingerprint-platform-version={plat_ver}"));
        args.push("--fingerprint-brand=Chrome".into());
        if !brand_ver.is_empty() {
            args.push(format!("--fingerprint-brand-version={brand_ver}"));
        }
        if fp.cpu_cores > 0 {
            args.push(format!(
                "--fingerprint-hardware-concurrency={}",
                fp.cpu_cores
            ));
        }
        if fp.timezone_mode != "system" && !fp.timezone.is_empty() {
            args.push(format!("--timezone={}", fp.timezone));
        }
        // Adryfish Chrome 144+ granular --disable-spoofing=<font,audio,canvas,clientrects,gpu>
        let mut disabled_spoofs = Vec::new();
        if fp.fonts_mode == "real" {
            disabled_spoofs.push("font");
        }
        if fp.audio == "real" {
            disabled_spoofs.push("audio");
        }
        if fp.canvas == "real" || spec.engine_version.trim() == "150.0.7871.186" {
            // 150.0.7871.186 has an upstream canvas readback crash regression; guard it automatically.
            disabled_spoofs.push("canvas");
        }
        if fp.client_rects == "real" {
            disabled_spoofs.push("clientrects");
        }
        if fp.webgl_image == "real" && fp.webgl_metadata == "real" {
            disabled_spoofs.push("gpu");
        }
        if !disabled_spoofs.is_empty() {
            args.push(format!("--disable-spoofing={}", disabled_spoofs.join(",")));
        }
    }
    if spec.dark {
        args.push("--force-dark-mode".into());
    }
    if config.mute {
        args.push("--mute-audio".into());
    }
    if let Some(port) = spec.bridge_port()? {
        args.push(format!("--proxy-server=http://127.0.0.1:{port}"));
        args.push("--proxy-bypass-list=<-loopback>".into());
    }
    if let Some(port) = spec.cdp_port {
        args.push(format!("--remote-debugging-port={port}"));
    }
    match spec.launch_mode {
        LaunchMode::Headless => {
            args.push("--headless=new".into());
            args.push("--disable-backgrounding-occluded-windows".into());
            args.push("--disable-renderer-backgrounding".into());
        }
        LaunchMode::Stealth => {
            args.push("--disable-backgrounding-occluded-windows".into());
            args.push("--disable-renderer-backgrounding".into());
            if spec.background {
                args.push("--window-position=0,0".into());
            } else {
                args.push(format!(
                    "--window-position={},{}",
                    win32_layout::OFFSCREEN,
                    win32_layout::OFFSCREEN
                ));
            }
        }
        LaunchMode::Visible => {
            if spec.background {
                // Real headed pipeline on dedicated hidden Win32 desktop (`WinSta0\LumaBrowseBg`) — no --headless=new!
                args.push("--window-position=0,0".into());
            }
        }
    }
    Ok(args)
}

fn camoucat_config(fp: &FingerprintConfig) -> Value {
    if !fp.enabled {
        return json!({});
    }
    let mut config = json!({
        "os": fp.os,
        "navigator.userAgent": fp.effective_user_agent(),
        "navigator.platform": fp.platform,
        "navigator.hardwareConcurrency": fp.cpu_cores,
        "navigator.deviceMemory": fp.device_memory,
        "webrtc": fp.webrtc,
    });
    if fp.language_mode != "system" {
        config["navigator.languages"] = json!(fp.languages);
        config["navigator.language"] = json!(fp.languages.first());
    }
    if fp.timezone_mode != "system" {
        config["timezone"] = json!(fp.timezone);
    }
    if fp.screen_mode != "real" {
        config["screen.width"] = json!(fp.screen_width);
        config["screen.height"] = json!(fp.screen_height);
    }
    if fp.webgl_metadata != "real" {
        config["webGl:vendor"] = json!(fp.webgl_vendor);
        config["webGl:renderer"] = json!(fp.webgl_renderer);
    }
    if fp.webrtc == "replace" && !fp.webrtc_public_ip.is_empty() {
        let key = if fp.webrtc_public_ip.contains(':') {
            "webrtc:ipv6"
        } else {
            "webrtc:ipv4"
        };
        config[key] = json!(fp.webrtc_public_ip);
    }
    config
}

pub type LaunchOptions = (Vec<String>, Vec<(String, String)>);

pub fn prepare_camoucat_profile(profile: &Profile, spec: &LaunchSpec) -> Result<LaunchOptions> {
    let mut args = vec![
        "-no-remote".into(),
        "-profile".into(),
        spec.directory()?.into(),
    ];
    if spec.launch_mode == LaunchMode::Headless {
        args.push("-headless".into());
    }
    spec.append_urls(&mut args)?;
    let fp = &profile.config.fingerprint;
    let mut prefs = if let Some(port) = spec.bridge_port()? {
        format!(
            r#"user_pref("network.proxy.type", 1);
user_pref("network.proxy.http", "127.0.0.1");
user_pref("network.proxy.http_port", {port});
user_pref("network.proxy.ssl", "127.0.0.1");
user_pref("network.proxy.ssl_port", {port});
user_pref("network.proxy.no_proxies_on", "");
user_pref("network.proxy.allow_hijacking_localhost", true);
"#
        )
    } else {
        "user_pref(\"network.proxy.type\", 0);\n".into()
    };
    let rtc = !fp.enabled || !matches!(fp.webrtc.as_str(), "disable" | "disabled");
    let proxy_only = fp.enabled && fp.webrtc == "proxy_only";
    let dnt = fp.enabled && fp.do_not_track == "on";
    let theme = i32::from(!spec.dark);
    prefs.push_str(&format!(
        r#"user_pref("media.peerconnection.enabled", {rtc});
user_pref("media.peerconnection.ice.proxy_only", {proxy_only});
user_pref("privacy.donottrackheader.enabled", {dnt});
user_pref("layout.css.prefers-color-scheme.content-override", {theme});
"#
    ));
    fs::create_dir_all(&spec.profile_dir)?;
    fs::write(spec.profile_dir.join("user.js"), prefs)?;
    let config = camoucat_config(fp);
    let config_str = serde_json::to_string(&config)?;
    let mut env = vec![
        ("CAMOU_CONFIG".into(), config_str.clone()),
        ("CAMOUFOX_CONFIG".into(), config_str),
    ];
    if let Some(tz) = config["timezone"].as_str() {
        env.push(("TZ".into(), tz.into()));
    }
    Ok((args, env))
}

/// Prepares isolated `<profile_dir>/prefs.json`, document-start 46-item fingerprint userscript
/// (`<profile_dir>/userscripts/00-luma-fingerprint.js`), CLI arguments, and environment variables
/// for official Servo (`servoshell.exe` v0.9.0+), combining:
/// 1) Native Servo Rust prefs (`network_http_proxy_uri`, `intl_locale_override`, `dom_webrtc_enabled`,
///    `dom_geolocation_enabled` / test coordinates, `user_agent`)
/// 2) Native CLI flags (`--config-dir`, `--window-size`, `--screen-size`, `--device-pixel-ratio`,
///    `--user-agent`, `--layout-threads`, `--userscripts`, `--headless`)
/// 3) Document-start deterministic 46-item fingerprint script (Canvas/WebGL/Audio/Rects/Navigator/Timezone/Fonts/Ports).
pub fn prepare_servo_profile(profile: &Profile, spec: &LaunchSpec) -> Result<LaunchOptions> {
    let config = &profile.config;
    let fp = &config.fingerprint;
    let dir = spec.directory()?;

    fs::create_dir_all(&spec.profile_dir)?;
    let mut prefs_map = serde_json::Map::new();
    let mut env = Vec::new();
    if let Some(port) = spec.bridge_port()? {
        let proxy_uri = format!("http://127.0.0.1:{port}");
        prefs_map.insert("network_http_proxy_uri".into(), json!(proxy_uri));
        prefs_map.insert("network_https_proxy_uri".into(), json!(proxy_uri));
        prefs_map.insert("network_http_no_proxy".into(), json!(""));
        env.push(("HTTP_PROXY".into(), proxy_uri.clone()));
        env.push(("HTTPS_PROXY".into(), proxy_uri));
        env.push(("NO_PROXY".into(), String::new()));
    } else {
        prefs_map.insert("network_http_proxy_uri".into(), json!(""));
        prefs_map.insert("network_https_proxy_uri".into(), json!(""));
    }
    if fp.enabled {
        if !fp.user_agent.is_empty() {
            prefs_map.insert("user_agent".into(), json!(fp.effective_user_agent()));
        }
        if fp.language_mode != "system"
            && let Some(lang) = fp.languages.first()
            && !lang.trim().is_empty()
        {
            prefs_map.insert("intl_locale_override".into(), json!(lang.trim()));
        }
        if fp.webrtc == "disabled" {
            prefs_map.insert("dom_webrtc_enabled".into(), json!(false));
        }
        if config.restricted || fp.denies_location() {
            prefs_map.insert("dom_geolocation_enabled".into(), json!(false));
        } else if fp.emulates_location() {
            prefs_map.insert("dom_geolocation_enabled".into(), json!(true));
            prefs_map.insert("dom_geolocation_test_position_enabled".into(), json!(true));
            prefs_map.insert(
                "dom_geolocation_test_latitude".into(),
                json!(fp.geo_latitude),
            );
            prefs_map.insert(
                "dom_geolocation_test_longitude".into(),
                json!(fp.geo_longitude),
            );
            prefs_map.insert(
                "dom_geolocation_test_accuracy".into(),
                json!(fp.geo_accuracy),
            );
        }
    }
    fs::write(
        spec.profile_dir.join("prefs.json"),
        serde_json::to_vec_pretty(&Value::Object(prefs_map))?,
    )?;

    // Generate or remove document-start 46-item fingerprint userscript for Servo's `--userscripts`
    let userscripts_dir = spec.profile_dir.join("userscripts");
    let fp_script_path = userscripts_dir.join("00-luma-fingerprint.js");
    let mut use_userscripts = false;
    if let Some(script) = fingerprint_script::privacy_script(fp, config.restricted) {
        fs::create_dir_all(&userscripts_dir)?;
        fs::write(&fp_script_path, script)?;
        use_userscripts = true;
    } else if fp_script_path.is_file() {
        let _ = fs::remove_file(&fp_script_path);
    }

    if fp.timezone_mode != "system" && !fp.timezone.is_empty() {
        env.push(("TZ".into(), fp.timezone.clone()));
    }

    let mut args = vec![
        "--config-dir".into(),
        dir.into(),
        "--window-size".into(),
        format!(
            "{}x{}",
            config.width.clamp(320, 7680),
            config.height.clamp(240, 4320)
        ),
    ];
    if fp.enabled && fp.screen_mode == "custom" {
        args.push("--screen-size".into());
        args.push(format!("{}x{}", fp.screen_width, fp.screen_height));
    }
    if fp.enabled && fp.device_pixel_ratio > 0.0 && fp.device_pixel_ratio.is_finite() {
        args.push("--device-pixel-ratio".into());
        args.push(format!("{:.2}", fp.device_pixel_ratio.clamp(0.5, 4.0)));
    }
    if fp.enabled && fp.cpu_cores > 0 {
        args.push("--layout-threads".into());
        args.push(fp.cpu_cores.clamp(1, 16).to_string());
    }
    if fp.enabled && !fp.user_agent.is_empty() {
        args.push("--user-agent".into());
        args.push(fp.effective_user_agent());
    }
    if use_userscripts
        && let Some(us_str) = userscripts_dir.to_str()
        && !us_str.is_empty()
    {
        args.push("--userscripts".into());
        args.push(us_str.to_owned());
    }
    if spec.launch_mode == LaunchMode::Headless {
        args.push("--headless".into());
    }
    if let Some(wd_port) = spec.webdriver_port.filter(|&p| p > 0) {
        args.push(format!("--webdriver={wd_port}"));
    }
    // `servoshell` accepts a single positional URL argument.
    let target_url = spec
        .urls
        .iter()
        .find(|u| !u.trim().is_empty())
        .map(String::as_str)
        .unwrap_or("about:blank");
    if target_url != "about:blank" && !valid(target_url) {
        return Err("启动页网址无效".into());
    }
    args.push(target_url.into());

    Ok((args, env))
}

pub struct ChromeControl(std::io::PipeWriter);
impl ChromeControl {
    pub fn close(&mut self) {
        use std::io::Write;
        let _ = self
            .0
            .write_all(b"{\"id\":100,\"method\":\"Browser.close\"}\0");
    }
}

fn configure_chrome(
    mut input: std::io::PipeWriter,
    output: std::io::PipeReader,
    extensions: Vec<String>,
    urls: Vec<String>,
) -> Result<ChromeControl> {
    use std::io::{BufRead, BufReader, Write};
    let mut replies = BufReader::new(output);
    let mut id = 0;
    let mut call = |method: &str, params: Value| -> Result<Value> {
        id += 1;
        let msg = json!({"method":method,"params":params,"id":id});
        write!(input, "{msg}\0")?;
        loop {
            let mut buf = Vec::new();
            (&mut replies)
                .take(4 * 1024 * 1024)
                .read_until(0, &mut buf)?;
            if buf.pop() != Some(0) {
                return Err("内核调试管道已断开".into());
            }
            let reply: Value = serde_json::from_slice(&buf)?;
            if reply["id"] == id {
                if reply.get("error").is_some() {
                    return Err(format!("内核启动失败 · {method}").into());
                }
                return Ok(reply["result"].clone());
            }
        }
    };
    for path in extensions {
        call("Extensions.loadUnpacked", json!({"path":path}))?;
    }
    if !urls.is_empty() {
        let targets = call("Target.getTargets", json!({}))?;
        for (i, url) in urls.iter().enumerate() {
            call("Target.createTarget", json!({"url":url,"background":i>0}))?;
        }
        if let Some(blank) = targets["targetInfos"].as_array().and_then(|items| {
            items
                .iter()
                .find(|t| t["type"] == "page" && t["url"] == "about:blank")
        }) {
            call("Target.closeTarget", json!({"targetId":blank["targetId"]}))?;
        }
    }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut replies, &mut std::io::sink());
    });
    Ok(ChromeControl(input))
}

fn chrome_with_pipe(
    exe: &Path,
    mut flags: Vec<String>,
    extensions: Vec<String>,
    urls: Vec<String>,
    background: bool,
    launch_mode: LaunchMode,
) -> Result<(BrowserProcess, Option<ChromeControl>)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    let (read, input) = std::io::pipe()?;
    let (output, write) = std::io::pipe()?;
    let handles = [read.as_raw_handle(), write.as_raw_handle()];
    for h in handles {
        // SAFETY: owned child ends of freshly created pipes, closed immediately after spawn.
        unsafe {
            SetHandleInformation(HANDLE(h), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
    }
    flags.push("--remote-debugging-pipe".into());
    flags.push(format!(
        "--remote-debugging-io-pipes={},{}",
        handles[0] as usize, handles[1] as usize
    ));
    if !extensions.is_empty() {
        flags.push("--enable-unsafe-extension-debugging".into());
    }
    flags.push("about:blank".into());
    let mut child = match launch_mode {
        LaunchMode::Headless => win32_layout::spawn_headless_with_env(exe, &flags, true, &[])?,
        LaunchMode::Stealth => win32_layout::spawn_stealth_with_env(exe, &flags, true, &[])?,
        LaunchMode::Visible if background => win32_layout::spawn_no_activate(exe, &flags, true)?,
        LaunchMode::Visible => {
            let mut command = Command::new(exe);
            command.args(&flags);
            BrowserProcess::Std(command.spawn()?)
        }
    };
    drop((read, write));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ =
            tx.send(configure_chrome(input, output, extensions, urls).map_err(|e| e.to_string()));
    });
    match rx.recv_timeout(std::time::Duration::from_secs(12)) {
        Ok(Ok(control)) => Ok((child, Some(control))),
        result => {
            if child.kill().is_ok() {
                let _ = child.wait();
            }
            Err(match result {
                Ok(Err(msg)) => msg,
                _ => "内核启动超时".to_owned(),
            }
            .into())
        }
    }
}

fn chromium_filetime_us() -> String {
    let unix_secs = crate::core::model::now();
    let chrome_secs = unix_secs.saturating_add(11_644_473_600);
    format!("{}", chrome_secs.saturating_mul(1_000_000))
}

fn max_bookmark_node_id(node: &Value) -> u64 {
    let mut best = node
        .get("id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for ch in children {
            best = best.max(max_bookmark_node_id(ch));
        }
    }
    best
}

/// Losslessly merges a profile's managed bookmarks into `<profile_dir>/Default/Bookmarks`
/// (preserving all user-created bookmarks inside Chromium) and enables `bookmark_bar.show_on_all_tabs`
/// in `<profile_dir>/Default/Preferences`.
pub fn sync_chromium_bookmarks(profile_dir: &Path, profile: &Profile) -> Result<()> {
    let items = profile.bookmarks_list();
    if items.is_empty() {
        return Ok(());
    }
    let default_dir = profile_dir.join("Default");
    fs::create_dir_all(&default_dir)?;

    let bm_path = default_dir.join("Bookmarks");
    let ts = chromium_filetime_us();
    let mut doc: Value = fs::read(&bm_path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .filter(|v: &Value| v.get("roots").and_then(Value::as_object).is_some())
        .unwrap_or_else(|| {
            json!({
                "checksum": "",
                "roots": {
                    "bookmark_bar": {
                        "children": [],
                        "date_added": ts,
                        "date_last_used": "0",
                        "date_modified": ts,
                        "guid": "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
                        "id": "1",
                        "name": "Bookmarks bar",
                        "type": "folder"
                    },
                    "other": {
                        "children": [],
                        "date_added": ts,
                        "date_last_used": "0",
                        "date_modified": "0",
                        "guid": "82b081ec-3dd3-529c-8475-ab6c344590dd",
                        "id": "2",
                        "name": "Other bookmarks",
                        "type": "folder"
                    },
                    "synced": {
                        "children": [],
                        "date_added": ts,
                        "date_last_used": "0",
                        "date_modified": "0",
                        "guid": "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
                        "id": "3",
                        "name": "Mobile bookmarks",
                        "type": "folder"
                    }
                },
                "version": 1
            })
        });

    let mut next_id = 10u64;
    if let Some(roots) = doc.get("roots").and_then(Value::as_object) {
        for v in roots.values() {
            next_id = next_id.max(max_bookmark_node_id(v).saturating_add(1));
        }
    }

    if let Some(bar) = doc.pointer_mut("/roots/bookmark_bar") {
        if bar.get("children").and_then(Value::as_array).is_none() {
            bar["children"] = json!([]);
        }
        let children = bar["children"].as_array_mut().ok_or("无效的书签列表")?;
        let existing_urls: std::collections::HashSet<String> = children
            .iter()
            .filter_map(|c| c.get("url").and_then(Value::as_str).map(str::to_owned))
            .collect();

        for item in &items {
            if existing_urls.contains(&item.url) {
                continue;
            }
            let id_num = next_id;
            next_id += 1;
            let guid = format!("a1b2c3d4-0000-4000-8000-{id_num:012x}");
            children.push(json!({
                "date_added": ts,
                "date_last_used": "0",
                "guid": guid,
                "id": id_num.to_string(),
                "name": item.title,
                "type": "url",
                "url": item.url,
            }));
        }
        bar["date_modified"] = json!(ts);
    }
    // Clear stale MD5 checksum so Chromium accepts merged Bookmarks cleanly on boot
    doc["checksum"] = json!("");
    fs::write(&bm_path, serde_json::to_vec_pretty(&doc)?)?;

    // Ensure bookmark bar is shown on all tabs in Default/Preferences (preserving existing keys)
    let pref_path = default_dir.join("Preferences");
    let mut prefs: Value = fs::read(&pref_path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}));
    if let Some(obj) = prefs.as_object_mut() {
        let bar_entry = obj.entry("bookmark_bar").or_insert_with(|| json!({}));
        if !bar_entry.is_object() {
            *bar_entry = json!({});
        }
        if let Some(bar_obj) = bar_entry.as_object_mut() {
            bar_obj.insert("show_on_all_tabs".into(), json!(true));
        }
    }
    fs::write(&pref_path, serde_json::to_vec(&prefs)?)?;
    Ok(())
}

pub fn spawn_engine(
    profile: &Profile,
    spec: &LaunchSpec,
) -> Result<(BrowserProcess, Option<ChromeControl>)> {
    if !spec
        .executable
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("请选择浏览器的 .exe 程序".into());
    }
    match spec.kind {
        EngineKind::Chromium => {
            let _ = sync_chromium_bookmarks(&spec.profile_dir, profile);
            let mut flags = build_chromium_flags(profile, spec)?;
            if !spec.extensions.is_empty() {
                if spec.urls.iter().any(|u| u != "about:blank" && !valid(u)) {
                    return Err("启动页网址无效".into());
                }
                return chrome_with_pipe(
                    &spec.executable,
                    flags,
                    spec.extensions.clone(),
                    spec.urls.clone(),
                    spec.background,
                    spec.launch_mode,
                );
            }
            spec.append_urls(&mut flags)?;
            match spec.launch_mode {
                LaunchMode::Headless => Ok((
                    win32_layout::spawn_headless_with_env(&spec.executable, &flags, false, &[])?,
                    None,
                )),
                LaunchMode::Stealth => Ok((
                    win32_layout::spawn_stealth_with_env(&spec.executable, &flags, false, &[])?,
                    None,
                )),
                LaunchMode::Visible if spec.background => Ok((
                    win32_layout::spawn_no_activate(&spec.executable, &flags, false)?,
                    None,
                )),
                LaunchMode::Visible => {
                    let mut command = Command::new(&spec.executable);
                    command.args(flags);
                    Ok((BrowserProcess::Std(command.spawn()?), None))
                }
            }
        }
        EngineKind::Camoucat => {
            let (args, env) = prepare_camoucat_profile(profile, spec)?;
            match spec.launch_mode {
                LaunchMode::Headless => Ok((
                    win32_layout::spawn_headless_with_env(&spec.executable, &args, false, &env)?,
                    None,
                )),
                LaunchMode::Stealth => Ok((
                    win32_layout::spawn_stealth_with_env(&spec.executable, &args, false, &env)?,
                    None,
                )),
                LaunchMode::Visible if spec.background => Ok((
                    win32_layout::spawn_no_activate_with_env(&spec.executable, &args, false, &env)?,
                    None,
                )),
                LaunchMode::Visible => {
                    let mut command = Command::new(&spec.executable);
                    command.args(args);
                    for (k, v) in env {
                        command.env(k, v);
                    }
                    Ok((BrowserProcess::Std(command.spawn()?), None))
                }
            }
        }
        EngineKind::Servo => {
            let (args, env) = prepare_servo_profile(profile, spec)?;
            match spec.launch_mode {
                LaunchMode::Headless => Ok((
                    win32_layout::spawn_headless_with_env(&spec.executable, &args, false, &env)?,
                    None,
                )),
                LaunchMode::Stealth => Ok((
                    win32_layout::spawn_stealth_with_env(&spec.executable, &args, false, &env)?,
                    None,
                )),
                LaunchMode::Visible if spec.background => Ok((
                    win32_layout::spawn_no_activate_with_env(&spec.executable, &args, false, &env)?,
                    None,
                )),
                LaunchMode::Visible => {
                    let mut command = Command::new(&spec.executable);
                    command.args(args);
                    for (k, v) in env {
                        command.env(k, v);
                    }
                    Ok((BrowserProcess::Std(command.spawn()?), None))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_installed_fingerprint_chromium_and_emits_cpp_flags() {
        let mut profile = Profile {
            id: 1,
            ..Default::default()
        };
        profile.config.fingerprint.seed = 424242;
        profile.config.fingerprint.os = "macos".into();
        profile.config.fingerprint.os_version = "15.2".into();
        profile.config.fingerprint.browser_version = "148".into();
        profile.config.fingerprint.timezone = "Asia/Tokyo".into();
        profile.config.fingerprint.languages = vec!["ja-JP".into(), "ja".into(), "en-US".into()];
        let spec = LaunchSpec {
            profile_id: 1,
            kind: EngineKind::Chromium,
            executable: PathBuf::from(r"C:\engines\fp-chromium-148\chrome.exe"),
            engine_version: "148.0.7778.215".into(),
            is_fingerprint_patched: true,
            profile_dir: PathBuf::from(r"C:\data\sessions\1"),
            proxy_url: Some("http://127.0.0.1:19001".into()),
            cdp_port: Some(19002),
            webdriver_port: None,
            extensions: vec![],
            urls: vec!["https://example.com/".into()],
            background: true,
            launch_mode: LaunchMode::Visible,
            dark: false,
            performance_mode: "eco".into(),
        };
        let flags = build_chromium_flags(&profile, &spec).unwrap();
        assert!(flags.iter().any(|a| a.starts_with("--fingerprint=")));
        assert!(flags.contains(&"--force_low_power_gpu".into()));
        assert!(flags.contains(&"--use-angle=d3d11".into()));
        assert!(flags.contains(&"--disk-cache-size=134217728".into()));
        let balanced = build_chromium_flags(
            &profile,
            &LaunchSpec {
                performance_mode: "balanced".into(),
                ..spec.clone()
            },
        )
        .unwrap();
        assert!(
            !balanced
                .iter()
                .any(|arg| arg.starts_with("--disk-cache-size="))
        );
        for arg in flags.iter().chain(&balanced) {
            for forbidden in [
                "--optimize-for-size",
                "max-old-space-size=512",
                "--disable-gpu-shader-disk-cache",
                "--enable-zero-copy",
            ] {
                assert!(!arg.contains(forbidden), "unexpected Chromium flag: {arg}");
            }
        }
        assert!(
            flags
                .iter()
                .any(|a| a.contains("HighEfficiencyModeAvailable"))
        );
        assert!(
            flags
                .iter()
                .any(|a| a.contains("SpareRendererForSitePerProcess"))
        );
        assert!(flags.contains(&"--enable-gpu-rasterization".into()));
        let ultra_headless_spec = LaunchSpec {
            launch_mode: LaunchMode::Headless,
            performance_mode: "ultra".into(),
            ..spec.clone()
        };
        let headless_flags = build_chromium_flags(&profile, &ultra_headless_spec).unwrap();
        assert!(headless_flags.contains(&"--disable-gpu".into()));
        assert!(headless_flags.contains(&"--renderer-process-limit=3".into()));
        let ultra_spec = LaunchSpec {
            performance_mode: "ultra".into(),
            ..spec.clone()
        };
        let ultra_flags = build_chromium_flags(&profile, &ultra_spec).unwrap();
        assert!(ultra_flags.contains(&"--renderer-process-limit=3".into()));
        assert!(ultra_flags.contains(&"--process-per-site".into()));
        assert!(ultra_flags.contains(&"--disk-cache-size=33554432".into()));
        assert!(flags.contains(&"--fingerprint-platform=macos".into()));
        assert!(flags.contains(&"--fingerprint-brand=Chrome".into()));
        assert!(flags.contains(&"--fingerprint-brand-version=148.0.7778.215".into()));
        assert!(flags.contains(&"--accept-lang=ja-JP,ja,en-US".into()));
        assert!(!flags.contains(&"--disable-blink-features=AutomationControlled".into()));
        assert!(flags.contains(&"--timezone=Asia/Tokyo".into()));
        assert!(flags.contains(&"--proxy-server=http://127.0.0.1:19001".into()));
        assert!(!flags.iter().any(|a| a == "--headless=new"));
        assert!(!flags.iter().any(|a| a.starts_with("--user-agent=")));
        assert!(!flags.iter().any(|a| a.starts_with("--disable-spoofing=")));

        // Non-FP system Chrome fallback keeps --disable-blink-features=AutomationControlled
        let mut sys_spec = spec.clone();
        sys_spec.is_fingerprint_patched = false;
        sys_spec.executable =
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        let sys_flags = build_chromium_flags(&profile, &sys_spec).unwrap();
        assert!(sys_flags.contains(&"--disable-blink-features=AutomationControlled".into()));

        // Verify automatic canvas crash guard for upstream regression 150.0.7871.186
        let mut reg_spec = spec;
        reg_spec.engine_version = "150.0.7871.186".into();
        let reg_flags = build_chromium_flags(&profile, &reg_spec).unwrap();
        assert!(reg_flags.contains(&"--disable-spoofing=canvas".into()));
    }

    #[test]
    fn resolves_fingerprint_chromium_over_system_chrome_and_prepares_camoucat() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v2-eng-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        let fp_exe = dir.join("fp_chrome.exe");
        let sys_exe = dir.join("sys_chrome.exe");
        fs::write(&fp_exe, b"fp")?;
        fs::write(&sys_exe, b"sys")?;

        let installed = vec![InstalledKernel {
            id: "fp-chromium-150.0.7871.186".into(),
            family: "chromium".into(),
            name: "Fingerprint-Chromium".into(),
            version: "150.0.7871.186".into(),
            executable: fp_exe.display().to_string(),
            sha256: String::new(),
            is_fingerprint_patched: true,
            installed_at: 1,
            disk_size_bytes: 0,
        }];
        let detected = vec![DetectedEngine {
            family: "chromium".into(),
            name: "Chrome".into(),
            available: true,
            version: "159.0.0.0".into(),
            path: sys_exe.display().to_string(),
            custom_path: String::new(),
            detected_name: "Google Chrome".into(),
            is_fingerprint_patched: false,
            capabilities: vec![],
            active_kernel_id: SYSTEM_KERNEL_ID.into(),
            system_path: sys_exe.display().to_string(),
            system_name: "Google Chrome".into(),
            system_version: "159.0.0.0".into(),
            fallback_notice: String::new(),
        }];
        let resolved = resolve_executable(
            EngineKind::Chromium,
            "",
            &BTreeMap::new(),
            &installed,
            &detected,
        )?;
        assert_eq!(resolved.executable, fp_exe);
        assert!(resolved.is_fingerprint_patched);

        // Missing pinned kernel smoothly falls back to Fingerprint-Chromium with a clear notice
        let resolved_missing_pin = resolve_executable(
            EngineKind::Chromium,
            "deleted-kernel-v999",
            &BTreeMap::new(),
            &installed,
            &detected,
        )?;
        assert_eq!(resolved_missing_pin.executable, fp_exe);
        assert!(
            resolved_missing_pin
                .fallback_notice
                .as_deref()
                .is_some_and(|m| m.contains("deleted-kernel-v999"))
        );

        // Switching active kernel explicitly to SYSTEM_KERNEL_ID selects system Google Chrome
        let mut active_sys = BTreeMap::new();
        active_sys.insert("chromium".into(), SYSTEM_KERNEL_ID.into());
        let resolved_sys =
            resolve_executable(EngineKind::Chromium, "", &active_sys, &installed, &detected)?;
        assert_eq!(resolved_sys.executable, sys_exe);
        assert!(!resolved_sys.is_fingerprint_patched);

        let mut profile = Profile {
            id: 2,
            ..Default::default()
        };
        profile.config.fingerprint.timezone = "Asia/Tokyo".into();
        profile.config.fingerprint.webrtc = "replace".into();
        profile.config.fingerprint.webrtc_public_ip = "203.0.113.42".into();
        profile.config.fingerprint.do_not_track = "on".into();
        let spec = LaunchSpec {
            profile_id: 2,
            kind: EngineKind::Camoucat,
            executable: dir.join("camoucat.exe"),
            engine_version: "159.0".into(),
            is_fingerprint_patched: true,
            profile_dir: dir.join("camou_prof"),
            proxy_url: Some("http://127.0.0.1:19010".into()),
            cdp_port: None,
            webdriver_port: None,
            extensions: vec![],
            urls: vec!["https://example.com/".into()],
            background: true,
            launch_mode: LaunchMode::Visible,
            dark: true,
            performance_mode: "eco".into(),
        };
        let (args, env) = prepare_camoucat_profile(&profile, &spec)?;
        assert!(args.contains(&"-no-remote".into()));
        assert!(args.contains(&"https://example.com/".into()));
        let camou_cfg_str = env
            .iter()
            .find(|(k, _)| k == "CAMOU_CONFIG")
            .map(|(_, v)| v.as_str())
            .expect("CAMOU_CONFIG missing");
        let camou_cfg: Value = serde_json::from_str(camou_cfg_str)?;
        assert_eq!(camou_cfg["timezone"], "Asia/Tokyo");
        assert_eq!(camou_cfg["webrtc:ipv4"], "203.0.113.42");
        assert!(camou_cfg["navigator.userAgent"].as_str().is_some());
        assert!(camou_cfg["webGl:renderer"].as_str().is_some());
        assert!(env.iter().any(|(k, _)| k == "CAMOUFOX_CONFIG"));
        assert!(env.iter().any(|(k, v)| k == "TZ" && v == "Asia/Tokyo"));
        let user_js = fs::read_to_string(spec.profile_dir.join("user.js"))?;
        assert!(user_js.contains("network.proxy.http_port\", 19010"));
        assert!(user_js.contains("privacy.donottrackheader.enabled\", true"));
        assert!(user_js.contains("layout.css.prefers-color-scheme.content-override\", 0"));

        // Verify Chromium Default/Bookmarks lossless merge preserves user's own bookmarks
        let bm_dir = dir.join("cr_bm_prof");
        fs::create_dir_all(bm_dir.join("Default"))?;
        fs::write(
            bm_dir.join("Default").join("Bookmarks"),
            json!({
                "checksum": "old",
                "roots": {
                    "bookmark_bar": {
                        "children": [{
                            "date_added": "1",
                            "id": "5",
                            "name": "Existing User Bookmark",
                            "type": "url",
                            "url": "https://user-kept.example.test/"
                        }],
                        "id": "1",
                        "name": "Bookmarks bar",
                        "type": "folder"
                    }
                },
                "version": 1
            })
            .to_string(),
        )?;
        profile.set_bookmarks(vec![
            crate::core::model::BookmarkItem {
                title: "Amazon Seller".into(),
                url: "https://sellercentral.amazon.com/".into(),
            },
            crate::core::model::BookmarkItem {
                title: "Existing User Bookmark".into(),
                url: "https://user-kept.example.test/".into(),
            },
        ])?;
        sync_chromium_bookmarks(&bm_dir, &profile)?;
        let merged: Value =
            serde_json::from_slice(&fs::read(bm_dir.join("Default").join("Bookmarks"))?)?;
        let bar_children = merged["roots"]["bookmark_bar"]["children"]
            .as_array()
            .unwrap();
        assert_eq!(bar_children.len(), 2);
        assert!(
            bar_children
                .iter()
                .any(|c| c["url"] == "https://user-kept.example.test/")
        );
        assert!(
            bar_children
                .iter()
                .any(|c| c["url"] == "https://sellercentral.amazon.com/")
        );
        let cr_prefs: Value =
            serde_json::from_slice(&fs::read(bm_dir.join("Default").join("Preferences"))?)?;
        assert_eq!(cr_prefs["bookmark_bar"]["show_on_all_tabs"], true);

        // Verify zero-noise passthrough emits all 5 --disable-spoofing tokens while preserving --fingerprint & --timezone
        let mut zero_noise_profile = profile.clone();
        zero_noise_profile.config.fingerprint.enabled = true;
        zero_noise_profile.config.fingerprint.os = "windows".into();
        zero_noise_profile.config.fingerprint.os_version = "11".into();
        zero_noise_profile.config.fingerprint.timezone_mode = "custom".into();
        zero_noise_profile.config.fingerprint.timezone = "Asia/Tokyo".into();
        zero_noise_profile.config.fingerprint.fonts_mode = "real".into();
        zero_noise_profile.config.fingerprint.audio = "real".into();
        zero_noise_profile.config.fingerprint.canvas = "real".into();
        zero_noise_profile.config.fingerprint.client_rects = "real".into();
        zero_noise_profile.config.fingerprint.webgl_image = "real".into();
        zero_noise_profile.config.fingerprint.webgl_metadata = "real".into();
        let zero_spec = LaunchSpec {
            profile_id: 9,
            kind: EngineKind::Chromium,
            executable: dir.join("fp-chromium").join("chrome.exe"),
            engine_version: "148.0.7778.215".into(),
            is_fingerprint_patched: true,
            profile_dir: dir.join("zero_noise_prof"),
            proxy_url: None,
            cdp_port: Some(19222),
            webdriver_port: None,
            extensions: vec![],
            urls: vec![],
            background: true,
            launch_mode: LaunchMode::Visible,
            dark: false,
            performance_mode: "eco".into(),
        };
        let zero_flags = build_chromium_flags(&zero_noise_profile, &zero_spec)?;
        assert!(
            zero_flags
                .iter()
                .any(|f| f == "--disable-spoofing=font,audio,canvas,clientrects,gpu"),
            "expected all 5 disable-spoofing tokens, got: {zero_flags:?}"
        );
        assert!(zero_flags.iter().any(|f| f.starts_with("--fingerprint=")));
        assert!(zero_flags.iter().any(|f| f == "--timezone=Asia/Tokyo"));

        // Verify AI Headless & Stealth flags preserve full fingerprint + proxy isolation
        let mut headless_spec = zero_spec.clone();
        headless_spec.launch_mode = LaunchMode::Headless;
        let headless_flags = build_chromium_flags(&zero_noise_profile, &headless_spec)?;
        assert!(headless_flags.contains(&"--headless=new".into()));
        assert!(headless_flags.contains(&"--disable-backgrounding-occluded-windows".into()));
        assert!(
            headless_flags
                .iter()
                .any(|f| f.starts_with("--fingerprint="))
        );

        let mut stealth_spec = zero_spec;
        stealth_spec.background = false;
        stealth_spec.launch_mode = LaunchMode::Stealth;
        let stealth_flags = build_chromium_flags(&zero_noise_profile, &stealth_spec)?;
        assert!(!stealth_flags.contains(&"--headless=new".into()));
        assert!(stealth_flags.contains(&"--disable-backgrounding-occluded-windows".into()));
        assert!(
            stealth_flags
                .iter()
                .any(|f| f.starts_with("--window-position=-24000,-24000"))
        );

        // Verify Servo (Rust parallel rendering engine) profile preparation, prefs.json proxy wiring & headless flag
        assert_eq!(EngineKind::parse("servo"), EngineKind::Servo);
        assert_eq!(EngineKind::parse("servoshell"), EngineKind::Servo);
        let servo_dir = dir.join("servo_prof");
        let servo_spec = LaunchSpec {
            profile_id: 10,
            kind: EngineKind::Servo,
            executable: dir.join("servo-0.9.0").join("servoshell.exe"),
            engine_version: "0.9.0".into(),
            is_fingerprint_patched: false,
            profile_dir: servo_dir.clone(),
            proxy_url: Some("http://127.0.0.1:19888".into()),
            cdp_port: None,
            webdriver_port: Some(19444),
            extensions: vec![],
            urls: vec![
                "https://servo.org/".into(),
                "https://ignored-second.example/".into(),
            ],
            background: true,
            launch_mode: LaunchMode::Headless,
            dark: false,
            performance_mode: "eco".into(),
        };
        let (sv_args, sv_env) = prepare_servo_profile(&zero_noise_profile, &servo_spec)?;
        assert!(sv_args.contains(&"--config-dir".into()));
        assert!(sv_args.contains(&"--headless".into()));
        assert!(sv_args.contains(&"--window-size".into()));
        assert!(sv_args.contains(&"--userscripts".into()));
        assert!(sv_args.contains(&"--layout-threads".into()));
        assert!(sv_args.contains(&"--webdriver=19444".into()));
        assert_eq!(
            sv_args.last().map(String::as_str),
            Some("https://servo.org/")
        );
        assert!(!sv_args.iter().any(|a| a.contains("ignored-second")));
        assert!(
            sv_env
                .iter()
                .any(|(k, v)| k == "HTTP_PROXY" && v == "http://127.0.0.1:19888")
        );
        assert!(
            sv_env
                .iter()
                .any(|(k, v)| k == "HTTPS_PROXY" && v == "http://127.0.0.1:19888")
        );
        assert!(sv_env.iter().any(|(k, v)| k == "TZ" && v == "Asia/Tokyo"));
        let sv_prefs: Value = serde_json::from_slice(&fs::read(servo_dir.join("prefs.json"))?)?;
        assert_eq!(sv_prefs["network_http_proxy_uri"], "http://127.0.0.1:19888");
        assert_eq!(
            sv_prefs["network_https_proxy_uri"],
            "http://127.0.0.1:19888"
        );
        assert_eq!(sv_prefs["network_http_no_proxy"], "");
        assert_eq!(
            sv_prefs["intl_locale_override"],
            zero_noise_profile.config.fingerprint.languages[0]
        );
        let sv_script =
            fs::read_to_string(servo_dir.join("userscripts").join("00-luma-fingerprint.js"))?;
        assert_eq!(
            Some(sv_script.as_str()),
            fingerprint_script::privacy_script(
                &zero_noise_profile.config.fingerprint,
                zero_noise_profile.config.restricted,
            )
            .as_deref()
        );
        assert!(sv_script.contains("Asia/Tokyo"));
        assert!(sv_script.contains(&zero_noise_profile.config.fingerprint.seed.to_string()));

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
