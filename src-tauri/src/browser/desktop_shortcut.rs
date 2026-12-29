//! Single-profile Windows Desktop Shortcut generator (`.lnk` launching `LumaBrowse.exe --open-profile <id>`)
//! plus authenticated loopback single-instance IPC relay so double-clicking a shortcut while
//! LumaBrowse is already running seamlessly opens that profile instead of hitting `DatabaseBusy`.
use crate::core::vault::Result;
use serde::{Deserialize, Serialize};
use std::time::Instant;
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use zeroize::{Zeroize, Zeroizing};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const IPC_FILE_NAME: &str = "instance_ipc.json";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstanceIpcEndpoint {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstanceIpcMessage {
    token: String,
    open_profile: Option<u32>,
}

impl Drop for InstanceIpcMessage {
    fn drop(&mut self) {
        self.token.zeroize()
    }
}
impl Drop for InstanceIpcEndpoint {
    fn drop(&mut self) {
        self.token.zeroize()
    }
}

/// One bounded newline-terminated frame. A partial read never extends the deadline.
fn read_frame(mut sock: &TcpStream, limit: usize, budget: Duration) -> Option<Zeroizing<Vec<u8>>> {
    let started = Instant::now();
    let mut line = Zeroizing::new(Vec::with_capacity(limit));
    let mut chunk = Zeroizing::new([0u8; 512]);
    while line.len() < limit {
        let remaining = budget.checked_sub(started.elapsed())?;
        sock.set_read_timeout(Some(remaining)).ok()?;
        let n = sock.read(&mut chunk[..]).ok()?;
        if n == 0 || line.len() + n > limit || started.elapsed() > budget {
            return None;
        }
        line.extend_from_slice(&chunk[..n]);
        if line.contains(&b'\n') {
            return line.ends_with(b"\n").then_some(line);
        }
    }
    None
}

fn generate_ipc_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Windows 随机数生成失败")?;
    use std::fmt::Write as _;
    let mut token = String::with_capacity(64);
    for b in bytes {
        let _ = write!(token, "{b:02x}");
    }
    bytes.zeroize();
    Ok(token)
}

fn constant_time_eq(expected: &str, actual: &str) -> bool {
    let eb = expected.as_bytes();
    let ab = actual.as_bytes();
    let mut diff = eb.len() ^ ab.len();
    for (i, &b) in eb.iter().enumerate() {
        let a = ab.get(i).copied().unwrap_or(0);
        diff |= usize::from(std::hint::black_box(b ^ a));
    }
    diff == 0
}

pub struct InstanceIpcServer {
    data_dir: PathBuf,
    port: u16,
    stop: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl InstanceIpcServer {
    pub fn start<F>(data_dir: &Path, on_request: F) -> Result<Self>
    where
        F: Fn(Option<u32>) + Send + Sync + 'static,
    {
        fs::create_dir_all(data_dir)?;
        let token = Zeroizing::new(generate_ipc_token()?);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;

        let ep = InstanceIpcEndpoint {
            port,
            token: token.to_string(),
        };
        let path = data_dir.join(IPC_FILE_NAME);
        let bytes = Zeroizing::new(serde_json::to_vec(&ep)?);
        crate::core::storage::atomic_write(&path, &bytes)?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let cb = Arc::new(on_request);
        let worker = thread::Builder::new()
            .name("instance-ipc".into())
            .spawn(move || {
                while !stop_flag.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut sock, _)) => {
                            let _ = sock.set_nonblocking(false);
                            let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
                            let _ = sock.set_write_timeout(Some(Duration::from_secs(2)));
                            if let Some(line) = read_frame(&sock, 2048, Duration::from_secs(2))
                                && let Ok(msg) = serde_json::from_slice::<InstanceIpcMessage>(&line)
                                && constant_time_eq(&token, &msg.token)
                            {
                                (cb)(msg.open_profile.filter(|&id| id > 0));
                                let _ = sock.write_all(b"OK\n");
                                let _ = sock.flush();
                            } else {
                                let _ = sock.write_all(b"ERR\n");
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break,
                    }
                }
            })?;

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            port,
            stop,
            worker: Mutex::new(Some(worker)),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        let worker = self.worker.lock().ok().and_then(|mut g| g.take());
        if let Some(h) = worker {
            let _ = h.join();
        }
        let _ = fs::remove_file(self.data_dir.join(IPC_FILE_NAME));
    }
}

impl Drop for InstanceIpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Attempts to forward an `--open-profile <id>` or bare activation to an already-running
/// LumaBrowse instance sharing `data_dir`. Returns `true` iff the running instance acknowledged.
pub fn try_forward_to_running_instance(data_dir: &Path, open_profile: Option<u32>) -> bool {
    let path = data_dir.join(IPC_FILE_NAME);
    let Ok(file) = fs::File::open(&path) else {
        return false;
    };
    let mut raw = Zeroizing::new(Vec::new());
    if file.take(2049).read_to_end(&mut raw).is_err() || raw.len() > 2048 {
        return false;
    }
    let Ok(mut ep) = serde_json::from_slice::<InstanceIpcEndpoint>(&raw) else {
        return false;
    };
    if ep.port == 0 || ep.token.len() != 64 || !ep.token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, ep.port));
    let Ok(mut sock) = TcpStream::connect_timeout(&addr, Duration::from_millis(450)) else {
        return false;
    };
    let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(2)));
    let payload = InstanceIpcMessage {
        token: std::mem::take(&mut ep.token),
        open_profile: open_profile.filter(|&id| id > 0),
    };
    let Ok(mut line) = serde_json::to_string(&payload).map(Zeroizing::new) else {
        return false;
    };
    line.push('\n');
    if sock.write_all(line.as_bytes()).is_err() {
        return false;
    }
    read_frame(&sock, 64, Duration::from_secs(2)).is_some_and(|b| b.as_slice() == b"OK\n")
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopShortcutResult {
    pub profile_id: u32,
    pub shortcut_path: String,
    pub target_exe: String,
    pub arguments: String,
}

pub fn parse_open_profile_arg(args: impl IntoIterator<Item = String>) -> Option<u32> {
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--open-profile" {
            return iter
                .next()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .filter(|&n| n > 0);
        }
        if let Some(val) = arg.strip_prefix("--open-profile=") {
            return val.trim().parse::<u32>().ok().filter(|&n| n > 0);
        }
    }
    None
}

fn sanitize_shortcut_filename(profile_id: u32, profile_name: &str) -> String {
    let cleaned: String = profile_name
        .chars()
        .filter(|c| {
            !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    let base = if trimmed.is_empty() {
        format!("lulu浏览器 窗口 #{profile_id}")
    } else {
        let short: String = trimmed.chars().take(48).collect();
        format!("lulu浏览器 - {short}")
    };
    format!("{base}.lnk")
}

fn resolve_desktop_dir() -> Result<PathBuf> {
    let profile = std::env::var_os("USERPROFILE").ok_or("无法定位 Windows 桌面目录")?;
    let desktop = PathBuf::from(profile).join("Desktop");
    if desktop.is_dir() {
        return Ok(desktop);
    }
    Err("未找到当前用户的 Windows 桌面目录".into())
}

pub fn create_profile_desktop_shortcut(
    exe_path: &Path,
    profile_id: u32,
    profile_name: &str,
    dest_dir_override: Option<&Path>,
) -> Result<DesktopShortcutResult> {
    if profile_id == 0 {
        return Err("窗口编号无效".into());
    }
    let dir = match dest_dir_override {
        Some(d) => d.to_path_buf(),
        None => resolve_desktop_dir()?,
    };
    std::fs::create_dir_all(&dir)?;
    let file_name = sanitize_shortcut_filename(profile_id, profile_name);
    let lnk_path = dir.join(file_name);
    let target_exe = exe_path.to_string_lossy().into_owned();
    let work_dir = exe_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let args = format!("--open-profile {profile_id}");
    let desc = format!("直接启动 lulu浏览器 隔离窗口 #{profile_id}");

    // Keep all user-provided strings out of the PowerShell parser.
    const SCRIPT: &str = r#"
        $ErrorActionPreference = 'Stop'
        $ws = New-Object -ComObject WScript.Shell
        $sc = $ws.CreateShortcut($env:LUMA_LINK)
        $sc.TargetPath = $env:LUMA_EXE
        $sc.Arguments = $env:LUMA_ARGS
        $sc.WorkingDirectory = $env:LUMA_WORK
        $sc.Description = $env:LUMA_DESCRIPTION
        $sc.IconLocation = $env:LUMA_EXE + ',0'
        $sc.Save()
    "#;
    crate::core::paths::plain_or_absent(&lnk_path)?;
    let ps = PathBuf::from(std::env::var_os("SystemRoot").ok_or("缺少系统目录")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let out = Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("LUMA_LINK", &lnk_path)
        .env("LUMA_EXE", &target_exe)
        .env("LUMA_ARGS", &args)
        .env("LUMA_WORK", &work_dir)
        .env("LUMA_DESCRIPTION", &desc)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !out.status.success() {
        return Err("创建桌面快捷方式失败".into());
    }
    if !lnk_path.is_file() {
        return Err("快捷方式文件未成功生成".into());
    }

    Ok(DesktopShortcutResult {
        profile_id,
        shortcut_path: lnk_path.to_string_lossy().into_owned(),
        target_exe,
        arguments: args,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    #[test]
    fn ipc_requires_terminator_within_limit() -> Result<()> {
        for frame in [b"abcd".as_slice(), b"1234\n"] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let mut client = TcpStream::connect(listener.local_addr()?)?;
            client.write_all(frame)?;
            client.shutdown(std::net::Shutdown::Write)?;
            assert!(read_frame(&listener.accept()?.0, 4, Duration::from_secs(1)).is_none());
        }
        Ok(())
    }
    #[test]
    fn shortcut_quotes_are_literal_data() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let res = create_profile_desktop_shortcut(
            &std::env::current_exe()?,
            5,
            "A’B'C$字面值",
            Some(&root),
        )?;
        assert!(res.shortcut_path.contains("A’B'C$字面值"));
        assert_eq!(res.arguments, "--open-profile 5");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn parses_open_profile_flag_and_creates_real_lnk_in_temp_dir() -> Result<()> {
        assert_eq!(
            parse_open_profile_arg(vec!["app.exe".into(), "--open-profile".into(), "42".into()]),
            Some(42)
        );
        assert_eq!(
            parse_open_profile_arg(vec!["app.exe".into(), "--open-profile=7".into()]),
            Some(7)
        );
        assert_eq!(parse_open_profile_arg(vec!["app.exe".into()]), None);

        let dir = std::env::temp_dir().join(format!("luma-v4-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let exe = std::env::current_exe()?;
        let res = create_profile_desktop_shortcut(&exe, 9, "美区旗舰店:09/Test", Some(&dir))?;
        assert!(Path::new(&res.shortcut_path).is_file());
        assert_eq!(res.arguments, "--open-profile 9");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn instance_ipc_forwards_open_profile_and_rejects_bad_token() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v4-ipc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;

        let received = Arc::new(Mutex::new(Vec::<Option<u32>>::new()));
        let rec_clone = received.clone();
        let srv = InstanceIpcServer::start(&dir, move |pid| {
            if let Ok(mut g) = rec_clone.lock() {
                g.push(pid);
            }
        })?;
        assert!(srv.port() > 0);
        assert!(dir.join(IPC_FILE_NAME).is_file());

        // Bad token is rejected
        {
            let mut sock = TcpStream::connect((Ipv4Addr::LOCALHOST, srv.port()))?;
            sock.write_all(b"{\"token\":\"wrong-token-1234567890\",\"openProfile\":99}\n")?;
            let mut reply = String::new();
            BufReader::new(sock).read_line(&mut reply)?;
            assert_eq!(reply.trim(), "ERR");
        }

        // Valid forwards succeed for both None (focus main) and Some(42) (open profile)
        assert!(try_forward_to_running_instance(&dir, None));
        assert!(try_forward_to_running_instance(&dir, Some(42)));
        assert_eq!(*received.lock().unwrap(), vec![None, Some(42)]);

        srv.shutdown();
        assert!(!dir.join(IPC_FILE_NAME).exists());
        assert!(!try_forward_to_running_instance(&dir, Some(1)));
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
