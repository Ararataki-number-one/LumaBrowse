//! Launch on the isolated desktop, in a nonactivating window, or headlessly.
use super::{
    desktop::{background_test_mode, ensure_background_desktop},
    environment,
    process::BrowserProcess,
};
use crate::core::vault::Result;
use std::path::Path;
use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW,
        },
        UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNOACTIVATE},
    },
    core::PWSTR,
};

fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"'))
    {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

enum Mode {
    Isolated,
    Stealth,
    Headless,
}

fn spawn(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
    mode: Mode,
) -> Result<BrowserProcess> {
    let mut cmdline = quote_windows_arg(&exe.to_string_lossy());
    for a in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(a));
    }
    let mut cmd_wide: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
    let app_wide: Vec<u16> = exe
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let desktop = if matches!(mode, Mode::Isolated) {
        let desktop = ensure_background_desktop();
        // A null lpDesktop inherits the interactive desktop. A test must never fall back to it.
        if background_test_mode() && desktop.is_none() {
            return Err("Unable to create an isolated desktop for the browser test".into());
        }
        desktop
    } else {
        None
    };
    let mut desktop_wide: Option<Vec<u16>> =
        desktop.map(|d| d.encode_utf16().chain(std::iter::once(0)).collect());
    let env_block = environment::child_block(exe, env_overrides);
    let headless = matches!(mode, Mode::Headless);
    let flags = if headless {
        CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
    } else {
        CREATE_NEW_PROCESS_GROUP
    };
    let flags = if env_block.is_some() {
        flags | CREATE_UNICODE_ENVIRONMENT
    } else {
        flags
    };
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop_wide
            .as_mut()
            .map(|v| PWSTR(v.as_mut_ptr()))
            .unwrap_or(PWSTR::null()),
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: if headless { SW_HIDE } else { SW_SHOWNOACTIVATE }.0 as u16,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: UTF-16 buffers live through CreateProcessW. The thread handle closes here and BrowserProcess owns the process handle.
    unsafe {
        CreateProcessW(
            windows::core::PCWSTR(app_wide.as_ptr()),
            Some(PWSTR(cmd_wide.as_mut_ptr())),
            None,
            None,
            inherit_handles,
            flags,
            env_block.as_ref().map(|b| b.as_ptr().cast()),
            None,
            &si,
            &mut pi,
        )?;
        let _ = CloseHandle(pi.hThread);
    }
    Ok(BrowserProcess::Win32 {
        handle: pi.hProcess.0 as isize,
        pid: pi.dwProcessId,
    })
}

/// Spawns an external headed browser process on the dedicated hidden Win32 desktop (`WinSta0\LumaBrowseBg`)
/// with optional custom environment variables and strictly 0 foreground activations on the interactive desktop.
pub fn spawn_no_activate_with_env(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
) -> Result<BrowserProcess> {
    spawn(exe, args, inherit_handles, env_overrides, Mode::Isolated)
}

/// Spawns an external browser process in `Stealth` mode:
/// - Under `LUMA_TEST_BACKGROUND=1`, uses the isolated hidden desktop (`WinSta0\LumaBrowseBg`, 0 focus steals).
/// - On an interactive desktop, spawns on the current desktop with `SW_SHOWNOACTIVATE` (paired with
///   offscreen `--window-position`), allowing instant 0ms `Stealth ⇄ Visible` switching without restart.
pub fn spawn_stealth_with_env(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
) -> Result<BrowserProcess> {
    if background_test_mode() {
        return spawn_no_activate_with_env(exe, args, inherit_handles, env_overrides);
    }
    spawn(exe, args, inherit_handles, env_overrides, Mode::Stealth)
}

/// Spawns a headless browser process with `CREATE_NO_WINDOW` (0 console flash, 0 focus activations).
pub fn spawn_headless_with_env(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
) -> Result<BrowserProcess> {
    spawn(exe, args, inherit_handles, env_overrides, Mode::Headless)
}

/// Spawns an external headed Chromium/Fingerprint-Chromium process without foreground activation.
pub fn spawn_no_activate(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
) -> Result<BrowserProcess> {
    spawn_no_activate_with_env(exe, args, inherit_handles, &[])
}
