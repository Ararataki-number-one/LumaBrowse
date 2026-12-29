use super::types::EngineKind;
use std::fs;
use std::io::Read;
use std::path::Path;

type Candidate = (&'static str, &'static str, &'static str);

pub(super) const CHROMIUM_CANDIDATES: &[Candidate] = &[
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

pub(super) const CAMOUCAT_CANDIDATES: &[Candidate] = &[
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

pub(super) const SERVO_CANDIDATES: &[Candidate] = &[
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

pub(super) fn chromium_label(path: &Path) -> &'static str {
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
