use super::bookmarks::sync_chromium_bookmarks;
use super::camoucat::prepare_camoucat_profile;
use super::chromium::build_chromium_flags;
use super::servo::prepare_servo_profile;
use super::types::{EngineKind, LaunchMode, LaunchSpec};
use crate::browser::win32_layout;
use crate::browser::win32_layout::BrowserProcess;
use crate::core::model::Profile;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::process::Command;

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
            let mut command = win32_layout::browser_command(exe);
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

pub(super) fn local_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        && matches!(parts.next(),Some(Component::RootDir))
        && parts.all(|c| matches!(c,Component::Normal(name) if !name.to_string_lossy().contains([':', '"']) && !name.to_string_lossy().chars().any(char::is_control)))
}

pub fn spawn_engine(
    profile: &Profile,
    spec: &LaunchSpec,
) -> Result<(BrowserProcess, Option<ChromeControl>)> {
    if !local_path(&spec.executable)
        || !spec
            .executable
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("请选择浏览器的 .exe 程序".into());
    }
    crate::extensions::hub::reject_link(&spec.executable)?;
    if !crate::browser::engine_manager::is_valid_pe_executable(&spec.executable) {
        return Err("内核文件无效".into());
    }
    for ext in &spec.extensions {
        let path = Path::new(ext);
        if !local_path(path) || !path.is_dir() {
            return Err("扩展目录无效".into());
        }
        crate::extensions::hub::reject_link(path)?;
        crate::extensions::hub::reject_link(&path.join("manifest.json"))?;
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
                    let mut command = win32_layout::browser_command(&spec.executable);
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
