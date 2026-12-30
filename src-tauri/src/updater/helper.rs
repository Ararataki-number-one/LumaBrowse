use super::archive::verify_checked;
use super::swap::is_dir_writable;
use crate::core::vault::Result;
use crate::extensions::hub::reject_link;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

// Only move the files in the verified manifest. The process runs without a console and waits
// for the original process to release its executable before validating and replacing files.
pub(super) const APPLY_UPDATE_PS1: &str = include_str!("apply.ps1");

pub(super) fn spawn_portable_swap_helper(
    data_dir: &Path,
    install_dir: &Path,
    staged_root: &Path,
    expected: &str,
    relaunch: bool,
) -> Result<()> {
    if !is_dir_writable(install_dir) {
        return Err("安装目录无写入权限".into());
    }
    let staging = crate::core::paths::managed(data_dir, Path::new("updates/staging"))?;
    crate::core::paths::managed(&staging, staged_root.strip_prefix(&staging)?)?;
    verify_pending(staged_root, expected)?;
    let updates_dir = crate::core::paths::managed(data_dir, Path::new("updates"))?;
    fs::create_dir_all(&updates_dir)?;
    let script_path = updates_dir.join(format!("apply-{}.ps1", uuid::Uuid::new_v4()));
    use std::io::Write;
    let pid = std::process::id().to_string();
    use std::os::windows::process::CommandExt;
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法访问系统目录")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut script = fs::File::create_new(&script_path)?;
    let written = script
        .write_all(APPLY_UPDATE_PS1.as_bytes())
        .and_then(|()| script.sync_all());
    drop(script);
    let started = written.and_then(|()| {
        std::process::Command::new(shell)
            .env_remove("PSModulePath")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&script_path)
            .args(["-ParentPid", &pid, "-InstallDir"])
            .arg(install_dir)
            .arg("-StagedDir")
            .arg(staged_root)
            .args([
                "-OldVersion",
                env!("CARGO_PKG_VERSION"),
                "-ExpectedManifest",
                expected,
                "-Relaunch",
                if relaunch { "1" } else { "0" },
            ])
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    });
    if let Err(error) = started {
        let _ = fs::remove_file(&script_path);
        return Err(error.into());
    }
    Ok(())
}

pub(super) fn verify_pending(root: &Path, expected: &str) -> Result<()> {
    reject_link(root)?;
    let (verified, digest) = verify_checked(root, &std::sync::atomic::AtomicBool::new(false))?;
    if !digest.eq_ignore_ascii_case(expected) || verified != root {
        return Err("待安装清单已改变，请重新下载".into());
    }
    Ok(())
}
