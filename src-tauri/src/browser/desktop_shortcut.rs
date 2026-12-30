//! Single-profile Windows Desktop Shortcut generator (`.lnk` launching `LumaBrowse.exe --open-profile <id>`)
//! plus authenticated loopback single-instance IPC relay so double-clicking a shortcut while
//! LumaBrowse is already running seamlessly opens that profile instead of hitting `DatabaseBusy`.
use crate::core::{RecoverLock, vault::Result};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::oneshot,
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
    endpoint: InstanceIpcEndpoint,
    worker: Mutex<Option<IpcWorker>>,
    #[cfg(test)]
    waits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

struct IpcWorker {
    stop: oneshot::Sender<()>,
    handle: JoinHandle<()>,
}

impl IpcWorker {
    fn shutdown(self) {
        let _ = self.stop.send(());
        if self.handle.thread().id() != thread::current().id() {
            let _ = self.handle.join();
        }
    }
}

async fn serve_activation(
    mut socket: tokio::net::TcpStream,
    token: &str,
    on_request: &impl Fn(Option<u32>),
) -> std::io::Result<()> {
    let mut data = Zeroizing::new([0u8; 2048]);
    let mut used = 0;
    while used < data.len() {
        let n = socket.read(&mut data[used..]).await?;
        if n == 0 {
            break;
        }
        used += n;
        if data[used - n..used].contains(&b'\n') {
            break;
        }
    }
    if data[..used].ends_with(b"\n")
        && let Ok(msg) = serde_json::from_slice::<InstanceIpcMessage>(&data[..used])
        && constant_time_eq(token, &msg.token)
    {
        on_request(msg.open_profile.filter(|&id| id > 0));
        socket.write_all(b"OK\n").await
    } else {
        socket.write_all(b"ERR\n").await
    }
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
        let path = crate::core::paths::managed(data_dir, Path::new(IPC_FILE_NAME))?;
        let bytes = Zeroizing::new(serde_json::to_vec(&ep)?);
        // Publish only after registration. The stop signal interrupts both an
        // idle accept and a partial frame without a periodic timer or a fake client.
        let (stop, mut stopped) = oneshot::channel::<()>();
        let (ready, started) = mpsc::sync_channel(1);
        #[cfg(test)]
        let waits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        #[cfg(test)]
        let counter = waits.clone();
        let handle = thread::Builder::new()
            .name("instance-ipc".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let listener = match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => listener,
                        Err(e) => {
                            let _ = ready.send(Err(e));
                            return;
                        }
                    };
                    let mut ready = Some(ready);
                    loop {
                        // Test builds count actual entries into accept and frame
                        // waits. A retry timer would increase this while idle.
                        #[cfg(test)]
                        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if let Some(sender) = ready.take() && sender.send(Ok(())).is_err() {
                            return;
                        }
                        let socket = tokio::select! {
                            biased;
                            _ = &mut stopped => break,
                            accepted = listener.accept() => match accepted {
                                Ok((socket, _)) => socket,
                                Err(e) if e.kind() == std::io::ErrorKind::ConnectionAborted => continue,
                                Err(_) => break,
                            }
                        };
                        #[cfg(test)]
                        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        // One absolute deadline for the whole frame, including trickled bytes.
                        let request = serve_activation(socket, &token, &on_request);
                        tokio::select! {
                            biased;
                            _ = &mut stopped => break,
                            _ = tokio::time::timeout(Duration::from_secs(2), request) => {}
                        }
                    }
                });
            })?;
        let worker = IpcWorker { stop, handle };
        started.recv()??;
        if let Err(error) = crate::core::storage::atomic_write(&path, &bytes) {
            worker.shutdown();
            return Err(error);
        }

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            endpoint: ep,
            worker: Mutex::new(Some(worker)),
            #[cfg(test)]
            waits,
        })
    }

    pub fn port(&self) -> u16 {
        self.endpoint.port
    }

    pub fn shutdown(&self) {
        let worker = self.worker.lock().or_recover().take();
        if let Some(worker) = worker {
            worker.shutdown();
            if let Some(current) = read_endpoint(&self.data_dir)
                && current.port == self.endpoint.port
                && constant_time_eq(&current.token, &self.endpoint.token)
            {
                let _ = fs::remove_file(self.data_dir.join(IPC_FILE_NAME));
            }
        }
    }
}

impl Drop for InstanceIpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn read_endpoint(data_dir: &Path) -> Option<InstanceIpcEndpoint> {
    let path = crate::core::paths::managed(data_dir, Path::new(IPC_FILE_NAME)).ok()?;
    let file = fs::File::open(path).ok()?;
    let mut raw = Zeroizing::new(Vec::with_capacity(2049));
    if file.take(2049).read_to_end(&mut raw).ok()? > 2048 {
        return None;
    }
    let ep = serde_json::from_slice::<InstanceIpcEndpoint>(&raw).ok()?;
    if ep.port == 0 || ep.token.len() != 64 || !ep.token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(ep)
}

/// Attempts to forward an `--open-profile <id>` or bare activation to an already-running
/// LumaBrowse instance sharing `data_dir`. Returns `true` iff the running instance acknowledged.
pub fn try_forward_to_running_instance(data_dir: &Path, open_profile: Option<u32>) -> bool {
    let Some(mut ep) = read_endpoint(data_dir) else {
        return false;
    };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, ep.port));
    let Ok(mut sock) = TcpStream::connect_timeout(&addr, Duration::from_millis(450)) else {
        return false;
    };
    if sock
        .set_write_timeout(Some(Duration::from_secs(2)))
        .is_err()
    {
        return false;
    }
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
    use std::sync::{Arc, atomic::Ordering};

    #[test]
    fn retiring_ipc_server_does_not_unpublish_its_successor() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let first = InstanceIpcServer::start(&dir, |_| {})?;
        let next = InstanceIpcServer::start(&dir, |_| {})?;
        first.shutdown();
        assert_eq!(
            read_endpoint(&dir).map(|endpoint| endpoint.port),
            Some(next.port())
        );
        next.shutdown();
        assert!(!dir.join(IPC_FILE_NAME).exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn ipc_idle_and_partial_frame_shutdown_are_interruptible() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let (tx, rx) = mpsc::channel();
        let watch = tx.clone();
        let first = InstanceIpcServer::start(&dir, move |id| {
            let _ = watch.send(id);
        })?;
        thread::sleep(Duration::from_millis(130));
        assert_eq!(first.waits.load(Ordering::Relaxed), 1);
        first.shutdown();
        let next = InstanceIpcServer::start(&dir, move |id| {
            let _ = tx.send(id);
        })?;
        drop(first);
        assert!(dir.join(IPC_FILE_NAME).is_file());
        let mut incomplete = TcpStream::connect((Ipv4Addr::LOCALHOST, next.port()))?;
        incomplete.write_all(b"{")?;
        let deadline = Instant::now() + Duration::from_secs(2);
        while next.waits.load(Ordering::Relaxed) == 1 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(next.waits.load(Ordering::Relaxed), 2);
        let started = Instant::now();
        next.shutdown();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(rx.try_recv().is_err());
        assert!(!dir.join(IPC_FILE_NAME).exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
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
