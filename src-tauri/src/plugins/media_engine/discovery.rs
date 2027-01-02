//! Find local tools and probe their versions without displaying a console.

use super::types::{CREATE_NO_WINDOW, MediaEngineStatus, ToolStatus};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub fn managed_yt_dlp_path(data_dir: &Path) -> PathBuf {
    data_dir.join("tools").join("yt-dlp").join("yt-dlp.exe")
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_ffmpeg_winget() -> Option<PathBuf> {
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let link = local_app
        .join("Microsoft")
        .join("WinGet")
        .join("Links")
        .join("ffmpeg.exe");
    if link.is_file() {
        return Some(link);
    }
    let pkgs = local_app.join("Microsoft").join("WinGet").join("Packages");
    let rd = fs::read_dir(pkgs).ok()?;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if !name_s.to_ascii_lowercase().contains("ffmpeg") {
            continue;
        }
        let root = entry.path();
        if let Ok(sub_rd) = fs::read_dir(&root) {
            for sub in sub_rd.flatten() {
                let candidate = sub.path().join("bin").join("ffmpeg.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        let direct = root.join("bin").join("ffmpeg.exe");
        if direct.is_file() {
            return Some(direct);
        }
    }
    None
}

fn probe_tool_version(exe: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let Ok(mut child) = cmd.spawn() else {
        return String::new();
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let Ok(out) = child.wait_with_output() else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    if let Some(rest) = first.strip_prefix("ffmpeg version ") {
        rest.split_whitespace().next().unwrap_or("").to_owned()
    } else {
        first.chars().take(48).collect()
    }
}

pub fn locate_yt_dlp(data_dir: &Path) -> Option<(PathBuf, bool)> {
    let managed = managed_yt_dlp_path(data_dir);
    if managed.is_file() {
        return Some((managed, true));
    }
    find_in_path("yt-dlp.exe").map(|p| (p, false))
}

pub fn locate_ffmpeg(data_dir: &Path) -> Option<(PathBuf, bool)> {
    let managed = data_dir.join("tools").join("ffmpeg").join("ffmpeg.exe");
    if managed.is_file() {
        return Some((managed, true));
    }
    if let Some(p) = find_in_path("ffmpeg.exe") {
        return Some((p, false));
    }
    find_ffmpeg_winget().map(|p| (p, false))
}

pub fn locate_node() -> Option<PathBuf> {
    if let Some(p) = find_in_path("node.exe") {
        return Some(p);
    }
    let std_path = PathBuf::from(r"C:\Program Files\nodejs\node.exe");
    std_path.is_file().then_some(std_path)
}

pub(super) fn media_command(path: &Path) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(path);
    cmd.env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .args(["--encoding", "utf-8", "--no-color", "--windows-filenames"]);
    if let Some(node) = locate_node() {
        let mut runtime = std::ffi::OsString::from("node:");
        runtime.push(node);
        cmd.arg("--js-runtimes").arg(runtime);
    }
    cmd
}

pub(super) fn format_spec(id: &str, merge: bool) -> &'static str {
    match (id, merge) {
        ("1080p", true) => "bv*[height<=1080]+ba/b[height<=1080]/b",
        ("720p", true) => "bv*[height<=720]+ba/b[height<=720]/b",
        ("audio_mp3", true) => "ba/b",
        (_, true) => "bv*+ba/b",
        ("1080p", false) => "b[height<=1080][ext=mp4]/b[height<=1080]/b",
        ("720p", false) => "b[height<=720][ext=mp4]/b[height<=720]/b",
        ("audio_mp3", false) => "ba[ext=m4a]/ba/b",
        (_, false) => "b[ext=mp4]/b",
    }
}

pub fn detect_media_engine(
    data_dir: &Path,
    download_dir: &Path,
    installing: bool,
) -> MediaEngineStatus {
    let yt_dlp = match locate_yt_dlp(data_dir) {
        Some((p, managed)) => {
            let ver = probe_tool_version(&p, &["--version"]);
            ToolStatus {
                installed: true,
                path: p.display().to_string(),
                version: ver,
                managed,
            }
        }
        None => ToolStatus {
            installed: false,
            path: String::new(),
            version: String::new(),
            managed: false,
        },
    };
    let ffmpeg = match locate_ffmpeg(data_dir) {
        Some((p, managed)) => {
            let ver = probe_tool_version(&p, &["-version"]);
            ToolStatus {
                installed: true,
                path: p.display().to_string(),
                version: ver,
                managed,
            }
        }
        None => ToolStatus {
            installed: false,
            path: String::new(),
            version: String::new(),
            managed: false,
        },
    };
    let node = match locate_node() {
        Some(p) => {
            let ver = probe_tool_version(&p, &["--version"]);
            ToolStatus {
                installed: true,
                path: p.display().to_string(),
                version: ver,
                managed: false,
            }
        }
        None => ToolStatus {
            installed: false,
            path: String::new(),
            version: String::new(),
            managed: false,
        },
    };

    MediaEngineStatus {
        installed: yt_dlp.installed,
        path: yt_dlp.path.clone(),
        version: yt_dlp.version.clone(),
        managed: yt_dlp.managed,
        download_dir: download_dir.display().to_string(),
        installing,
        yt_dlp,
        ffmpeg,
        node,
    }
}
