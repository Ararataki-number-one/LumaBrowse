//! Opt-in 127.0.0.1 Bearer-authenticated local automation HTTP API with constant-time token check
//! and strict Host / Origin DNS-rebinding guards.
use crate::core::vault::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum ApiAction {
    Health,
    ListProfiles,
    CreateProfile {
        name: String,
        runtime: String,
        group: String,
        proxy: String,
    },
    OpenProfile {
        id: u32,
    },
    CloseProfile {
        id: u32,
    },
    HotSwapProxy {
        id: u32,
        proxy: String,
    },
    CloneProfile {
        id: u32,
    },
    GetCdp {
        id: u32,
    },
    ListRunningTabs,
    SystemIntegrity,
}

pub type Reply = std::result::Result<Value, (u16, String)>;

pub struct ApiRequest {
    pub action: ApiAction,
    pub reply: SyncSender<Reply>,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    #[link_name = "SystemFunction036"]
    fn rtl_gen_random(buffer: *mut u8, len: u32) -> u8;
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    // SAFETY: array is writable for exactly N bytes.
    let ok = unsafe { rtl_gen_random(bytes.as_mut_ptr(), N.try_into().unwrap()) };
    assert_ne!(ok, 0, "Windows 随机数生成失败");
    bytes
}

pub fn generate_token() -> String {
    use std::fmt::Write;
    let mut token = String::with_capacity(64);
    for byte in random_bytes::<32>() {
        let _ = write!(token, "{byte:02x}");
    }
    token
}

pub fn valid_token(token: &str) -> bool {
    (1..=1024).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

pub fn write_runtime_file(root: &Path, port: u16, token: &str) -> Result<()> {
    if port == 0 || !valid_token(token) {
        return Err("无效的本机控制接口配置".into());
    }
    fs::create_dir_all(root)?;
    let temp = root.join(format!(".control_api.{}.tmp", generate_token()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut file, &json!({"port": port, "token": token}))?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, root.join("control_api.json"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn remove_runtime_file(root: &Path) {
    let _ = fs::remove_file(root.join("control_api.json"));
}

struct Token {
    value: String,
    next: OnceLock<Box<Token>>,
}

impl Token {
    fn new(value: String) -> Self {
        Self {
            value,
            next: OnceLock::new(),
        }
    }

    fn current(&self) -> &Self {
        let mut node = self;
        while let Some(next) = node.next.get() {
            node = next;
        }
        node
    }

    fn matches(&self, input: &str) -> bool {
        let expected = self.current().value.as_bytes();
        let mut difference = input.len() ^ expected.len();
        for (i, &byte) in expected.iter().enumerate() {
            let actual = input.as_bytes().get(i).copied().unwrap_or(0);
            difference |= usize::from(std::hint::black_box(byte ^ actual));
        }
        difference == 0
    }
}

pub struct ControlServer {
    port: u16,
    token: Arc<Token>,
    stop: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl ControlServer {
    pub fn start<F: Fn(ApiRequest) + Send + Sync + 'static>(
        port: u16,
        token: String,
        dispatch: F,
    ) -> Result<Self> {
        if !valid_token(&token) {
            return Err("本机控制接口需要有效令牌".into());
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = Arc::new(Token::new(token));
        let stop = Arc::new(AtomicBool::new(false));
        let (key, stopping) = (token.clone(), stop.clone());
        let worker = thread::Builder::new()
            .name("control-api".into())
            .spawn(move || {
                let dispatch = Arc::new(dispatch);
                let mut clients: Vec<(TcpStream, JoinHandle<()>)> = Vec::new();
                while !stopping.load(Ordering::Acquire) {
                    clients.retain(|(_, task)| !task.is_finished());
                    if clients.len() < 8
                        && let Ok((stream, _)) = listener.accept()
                    {
                        let Ok(socket) = stream.try_clone() else {
                            continue;
                        };
                        let (key, stop, dispatch) =
                            (key.clone(), stopping.clone(), dispatch.clone());
                        if let Ok(task) = thread::Builder::new().spawn(move || {
                            let _ = serve(stream, port, &key, &stop, &*dispatch);
                        }) {
                            clients.push((socket, task));
                        }
                    } else {
                        thread::park_timeout(Duration::from_millis(15));
                    }
                }
                drop(listener);
                for (socket, task) in clients {
                    let _ = socket.shutdown(Shutdown::Both);
                    let _ = task.join();
                }
            })?;
        Ok(Self {
            port,
            token,
            stop,
            worker: Mutex::new(Some(worker)),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn set_token(&self, token: String) {
        assert!(valid_token(&token), "无效的本机控制令牌");
        let mut next = Box::new(Token::new(token));
        while let Err(pending) = self.token.current().next.set(next) {
            next = pending;
        }
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.lock().unwrap().take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn serve(
    mut socket: TcpStream,
    port: u16,
    key: &Token,
    stop: &AtomicBool,
    dispatch: &dyn Fn(ApiRequest),
) -> Result<()> {
    socket.set_write_timeout(Some(TIMEOUT))?;
    let result = read_action(&mut socket, port, key).and_then(|action| {
        if stop.load(Ordering::Acquire) {
            return Err(503);
        }
        let (reply, rx) = mpsc::sync_channel(1);
        dispatch(ApiRequest { action, reply });
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(response) => return Ok(response),
                Err(RecvTimeoutError::Disconnected) => return Err(503),
                Err(_) if stop.load(Ordering::Acquire) => return Err(503),
                Err(_) if Instant::now() >= deadline => return Err(504),
                Err(_) => {}
            }
        }
    });
    let (status, value) = match result {
        Ok(Ok(value)) => (200, value),
        Ok(Err((code, message))) => (code, json!({"error": message})),
        Err(code) => (code, json!({"error": reason(code)})),
    };
    let auth = if status == 401 {
        "WWW-Authenticate: Bearer\r\n"
    } else {
        ""
    };
    let body = value.to_string();
    write!(
        socket,
        "HTTP/1.1 {status} {}\r\n{auth}Content-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        reason(status),
        body.len()
    )?;
    socket.shutdown(Shutdown::Write)?;
    Ok(())
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    }
}

type Parsed<T> = std::result::Result<T, u16>;

fn read_action(socket: &mut TcpStream, port: u16, key: &Token) -> Parsed<ApiAction> {
    let deadline = Instant::now() + TIMEOUT;
    let mut read = |buf: &mut [u8]| -> Parsed<usize> {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(408u16)?;
        socket
            .set_read_timeout(Some(remaining))
            .map_err(|_| 408u16)?;
        match socket.read(buf) {
            Ok(0) => Err(400),
            Ok(n) => Ok(n),
            Err(_) => Err(408),
        }
    };
    let mut buf = [0; HEADER_LIMIT];
    let mut used = 0;
    let end = loop {
        if used == HEADER_LIMIT {
            return Err(431);
        }
        let from = used.saturating_sub(3);
        used += read(&mut buf[used..])?;
        if let Some(i) = buf[from..used].windows(4).position(|w| w == b"\r\n\r\n") {
            break from + i;
        }
    };
    let header = std::str::from_utf8(&buf[..end]).map_err(|_| 400u16)?;
    let mut lines = header.split("\r\n");
    let mut request = lines.next().unwrap().split(' ');
    let (Some(method), Some(path), Some("HTTP/1.1" | "HTTP/1.0"), None) = (
        request.next(),
        request.next(),
        request.next(),
        request.next(),
    ) else {
        return Err(400);
    };
    let (mut host, mut auth, mut length) = (None, None, None);
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            || value.contains(['\r', '\n', '\0'])
        {
            return Err(400);
        }
        let value = value.trim_matches([' ', '\t']);
        match name.to_ascii_lowercase().as_str() {
            "origin" => return Err(403),
            "host" => {
                if host.is_some() {
                    return Err(403);
                }
                host = Some(value);
            }
            "authorization" => {
                if auth.is_some() {
                    return Err(401);
                }
                auth = Some(value);
            }
            "transfer-encoding" => return Err(400),
            "content-length" => {
                if length.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(400);
                }
                length = Some(value.parse::<usize>().map_err(|_| 400u16)?);
            }
            _ => {}
        }
    }
    let host = host.ok_or(403u16)?;
    if !["localhost", "127.0.0.1"]
        .iter()
        .any(|&name| host == name || host == format!("{name}:{port}"))
    {
        return Err(403);
    }
    let bearer = auth.and_then(|v| v.strip_prefix("Bearer ")).ok_or(401u16)?;
    if !key.matches(bearer) {
        return Err(401);
    }
    let length = length.unwrap_or(0);
    if length > BODY_LIMIT {
        return Err(413);
    }
    let mut body = buf[end + 4..used].to_vec();
    if body.len() > length {
        return Err(400);
    }
    let mut offset = body.len();
    body.resize(length, 0);
    while offset < length {
        offset += read(&mut body[offset..])?;
    }
    if !key.matches(bearer) {
        return Err(401);
    }
    route(method, path, &body)
}

#[derive(Deserialize)]
struct Create {
    name: String,
    #[serde(default)]
    runtime: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    proxy: String,
}

#[derive(Deserialize)]
struct Swap {
    proxy: String,
}

fn route(method: &str, path: &str, body: &[u8]) -> Parsed<ApiAction> {
    use ApiAction::*;
    match (method, path) {
        ("GET", "/api/v1/health") => Ok(Health),
        ("GET", "/api/v1/profiles") => Ok(ListProfiles),
        ("GET", "/api/v1/tabs") | ("GET", "/api/tabs") => Ok(ListRunningTabs),
        ("GET", "/api/v1/system/integrity") | ("GET", "/api/system/integrity") => {
            Ok(SystemIntegrity)
        }
        ("POST", "/api/v1/profiles") => {
            let Create {
                name,
                runtime,
                group,
                proxy,
            } = serde_json::from_slice(body).map_err(|_| 400u16)?;
            Ok(CreateProfile {
                name,
                runtime,
                group,
                proxy,
            })
        }
        _ => {
            let (number, op) = path
                .strip_prefix("/api/v1/profiles/")
                .and_then(|p| p.split_once('/'))
                .ok_or(404u16)?;
            let id = number
                .parse::<u32>()
                .ok()
                .filter(|&id| id > 0 && !number.starts_with('+'))
                .ok_or(400u16)?;
            match (method, op) {
                ("POST", "open") => Ok(OpenProfile { id }),
                ("POST", "close") => Ok(CloseProfile { id }),
                ("POST", "clone") => Ok(CloneProfile { id }),
                ("GET", "cdp") => Ok(GetCdp { id }),
                ("POST", "hot-swap-proxy") => {
                    let Swap { proxy } = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(HotSwapProxy { id, proxy })
                }
                (_, "open" | "close" | "clone" | "cdp" | "hot-swap-proxy") => Err(405),
                _ => Err(404),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(port: u16, line: &str, headers: &str, body: &str) -> (u16, Value) {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        s.set_read_timeout(Some(TIMEOUT)).unwrap();
        write!(
            s,
            "{line} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let (head, data) = out.split_once("\r\n\r\n").unwrap();
        (
            head.split_whitespace().nth(1).unwrap().parse().unwrap(),
            serde_json::from_str(data).unwrap(),
        )
    }

    #[test]
    fn enforces_host_origin_bearer_and_rotation() {
        let srv = ControlServer::start(0, "tok1".into(), |r| {
            let _ = r.reply.send(Ok(json!({"ok": true})));
        })
        .unwrap();
        let p = srv.port();
        assert_eq!(
            req(p, "GET /api/v1/health", "Host: localhost\r\n", "").0,
            401
        );
        assert_eq!(
            req(
                p,
                "GET /api/v1/health",
                "Host: evil.test\r\nAuthorization: Bearer tok1\r\n",
                ""
            )
            .0,
            403
        );
        assert_eq!(
            req(
                p,
                "GET /api/v1/health",
                "Host: localhost\r\nOrigin: https://evil.test\r\nAuthorization: Bearer tok1\r\n",
                ""
            )
            .0,
            403
        );
        assert_eq!(
            req(
                p,
                "GET /api/v1/health",
                "Host: localhost\r\nAuthorization: Bearer tok1\r\n",
                ""
            )
            .0,
            200
        );
        srv.set_token("tok2".into());
        assert_eq!(
            req(
                p,
                "GET /api/v1/health",
                "Host: localhost\r\nAuthorization: Bearer tok1\r\n",
                ""
            )
            .0,
            401
        );
        assert_eq!(
            req(
                p,
                "GET /api/v1/health",
                "Host: localhost\r\nAuthorization: Bearer tok2\r\n",
                ""
            )
            .0,
            200
        );
        srv.shutdown();
    }
}
