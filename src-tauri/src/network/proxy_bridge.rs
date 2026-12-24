//! Local per-profile loopback proxy bridge supporting Direct, HTTP Auth, and RFC 1928/1929 SOCKS5 Auth
//! with zero-restart upstream hot-swapping and live traffic counters.
use crate::core::vault::Result;
use crate::network::address;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use url::{Host, Url};

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_HEAD: usize = 64 * 1024;
const ESTABLISHED: &[u8] = b"HTTP/1.1 200 Connection Established\r\n\r\n";
const BAD_GATEWAY: &[u8] =
    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upstream {
    Direct,
    Http {
        host_port: String,
        credentials: Option<(String, String)>,
    },
    Socks5 {
        host_port: String,
        credentials: Option<(String, String)>,
    },
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeSnapshot {
    pub port: u16,
    pub mode: String,
    pub target: String,
    pub connections: u64,
    pub active: u64,
    pub bytes_up: u64,
    pub bytes_down: u64,
    pub last_error: String,
}

struct Route {
    upstream: Upstream,
    target: String,
}

impl Route {
    fn parse(proxy: &str) -> Result<Arc<Self>> {
        let upstream = match address::proxy_parts(proxy)? {
            None => Upstream::Direct,
            Some(p) if p.scheme == "http" => Upstream::Http {
                host_port: p.host_port,
                credentials: p.credentials,
            },
            Some(p) => Upstream::Socks5 {
                host_port: p.host_port,
                credentials: p.credentials,
            },
        };
        Ok(Arc::new(Self {
            upstream,
            target: address::proxy_display(proxy),
        }))
    }
}

#[derive(Default)]
struct Traffic {
    connections: AtomicU64,
    active: AtomicU64,
    up: AtomicU64,
    down: AtomicU64,
}

struct State {
    port: u16,
    route: Mutex<Arc<Route>>,
    stopped: AtomicBool,
    traffic: Traffic,
    last_error: Mutex<&'static str>,
    sockets: Mutex<Vec<Weak<TcpStream>>>,
}

impl State {
    fn track(&self, socket: TcpStream) -> io::Result<Arc<TcpStream>> {
        let mut sockets = self.sockets.lock().unwrap();
        if self.stopped.load(Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        let socket = Arc::new(socket);
        sockets.retain(|s| s.strong_count() > 0);
        sockets.push(Arc::downgrade(&socket));
        Ok(socket)
    }

    fn accept(self: Arc<Self>, listener: TcpListener) {
        while !self.stopped.load(Relaxed) {
            let client = match listener.accept() {
                Ok((socket, _)) => socket,
                Err(_) => {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
            };
            let Ok(client) = self.track(client) else {
                break;
            };
            let state = self.clone();
            self.traffic.connections.fetch_add(1, Relaxed);
            self.traffic.active.fetch_add(1, Relaxed);
            let worker = thread::Builder::new()
                .name("proxy-session".into())
                .spawn(move || {
                    let mut replied = false;
                    if let Err(e) = serve(&client, &state, &mut replied)
                        && !state.stopped.load(Relaxed)
                        && !replied
                    {
                        *state.last_error.lock().unwrap() = match e.kind() {
                            ErrorKind::PermissionDenied => "代理认证失败",
                            ErrorKind::TimedOut | ErrorKind::WouldBlock => "代理连接超时",
                            ErrorKind::InvalidData => "无效的代理请求或响应",
                            _ => "代理连接或握手失败",
                        };
                        let _ = (&*client).write_all(BAD_GATEWAY);
                    }
                    state.traffic.active.fetch_sub(1, Relaxed);
                });
            if worker.is_err() {
                self.traffic.active.fetch_sub(1, Relaxed);
                *self.last_error.lock().unwrap() = "无法创建代理连接线程";
            }
        }
    }
}

pub struct ProxyBridge {
    state: Arc<State>,
    listener: Mutex<Option<JoinHandle<()>>>,
}

impl ProxyBridge {
    pub fn start(proxy_str: &str) -> Result<Self> {
        let route = Route::parse(proxy_str)?;
        let listener = TcpListener::bind((LOCAL, 0))?;
        let state = Arc::new(State {
            port: listener.local_addr()?.port(),
            route: Mutex::new(route),
            stopped: AtomicBool::new(false),
            traffic: Traffic::default(),
            last_error: Mutex::new(""),
            sockets: Mutex::new(Vec::new()),
        });
        let acceptor = state.clone();
        let handle = thread::Builder::new()
            .name("proxy-listener".into())
            .spawn(move || acceptor.accept(listener))?;
        Ok(Self {
            state,
            listener: Mutex::new(Some(handle)),
        })
    }

    pub fn port(&self) -> u16 {
        self.state.port
    }

    pub fn local_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port())
    }

    pub fn set_upstream(&self, proxy_str: &str) -> Result<()> {
        let route = Route::parse(proxy_str)?;
        let mut current = self.state.route.lock().unwrap();
        *current = route;
        *self.state.last_error.lock().unwrap() = "";
        Ok(())
    }

    pub fn snapshot(&self) -> BridgeSnapshot {
        let route = self.state.route.lock().unwrap();
        let t = &self.state.traffic;
        BridgeSnapshot {
            port: self.port(),
            mode: match route.upstream {
                Upstream::Direct => "direct",
                Upstream::Http { .. } => "http",
                Upstream::Socks5 { .. } => "socks5",
            }
            .into(),
            target: route.target.clone(),
            connections: t.connections.load(Relaxed),
            active: t.active.load(Relaxed),
            bytes_up: t.up.load(Relaxed),
            bytes_down: t.down.load(Relaxed),
            last_error: self.state.last_error.lock().unwrap().to_string(),
        }
    }

    pub fn shutdown(&self) {
        let mut listener = self.listener.lock().unwrap();
        if let Some(handle) = listener.take() {
            self.state.stopped.store(true, Relaxed);
            for socket in self
                .state
                .sockets
                .lock()
                .unwrap()
                .drain(..)
                .filter_map(|s| s.upgrade())
            {
                let _ = socket.shutdown(Shutdown::Both);
            }
            let _ = TcpStream::connect_timeout(
                &(LOCAL, self.port()).into(),
                Duration::from_millis(500),
            );
            let _ = handle.join();
        }
    }
}

impl Drop for ProxyBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn connect(endpoint: &str, state: &State) -> io::Result<Arc<TcpStream>> {
    let mut failure = ErrorKind::AddrNotAvailable.into();
    for addr in endpoint.to_socket_addrs()? {
        if addr.port() == state.port && addr.ip().to_canonical() == LOCAL {
            continue;
        }
        if state.stopped.load(Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        match TcpStream::connect_timeout(&addr, TIMEOUT) {
            Ok(socket) => {
                socket.set_read_timeout(Some(TIMEOUT))?;
                socket.set_write_timeout(Some(TIMEOUT))?;
                return state.track(socket);
            }
            Err(e) => failure = e,
        }
    }
    Err(failure)
}

fn check(valid: bool) -> io::Result<()> {
    if valid {
        Ok(())
    } else {
        Err(ErrorKind::InvalidData.into())
    }
}

fn socks_connect(
    mut socket: &TcpStream,
    credentials: Option<&(String, String)>,
    host: &str,
    port: u16,
) -> io::Result<()> {
    socket.write_all(if credentials.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    })?;
    let mut reply = [0; 2];
    socket.read_exact(&mut reply)?;
    match (reply, credentials) {
        ([5, 0], _) => {}
        ([5, 2], Some((user, pass))) => {
            let mut auth = vec![1, user.len() as u8];
            auth.extend_from_slice(user.as_bytes());
            auth.push(pass.len() as u8);
            auth.extend_from_slice(pass.as_bytes());
            socket.write_all(&auth)?;
            socket.read_exact(&mut reply)?;
            if reply != [1, 0] {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
        _ => return Err(ErrorKind::PermissionDenied.into()),
    }

    let mut request = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend(ip.octets());
        }
        Err(_) => {
            check((1..=255).contains(&host.len()))?;
            request.extend([3, host.len() as u8]);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend(port.to_be_bytes());
    socket.write_all(&request)?;
    let mut head = [0; 4];
    socket.read_exact(&mut head)?;
    check(head[..3] == [5, 0, 0])?;
    let len = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut size = [0];
            socket.read_exact(&mut size)?;
            check(size[0] != 0)?;
            size[0] as usize
        }
        _ => return Err(ErrorKind::InvalidData.into()),
    };
    socket.read_exact(&mut [0; 257][..len + 2])
}

fn read_line(reader: &mut impl BufRead, limit: usize) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader.take(limit as u64).read_until(b'\n', &mut line)?;
    check(line.ends_with(b"\r\n"))?;
    line.truncate(line.len() - 2);
    Ok(line)
}

struct Head {
    line: String,
    headers: Vec<Vec<u8>>,
}

impl Head {
    fn read(reader: &mut impl BufRead) -> io::Result<Self> {
        let line =
            String::from_utf8(read_line(reader, MAX_HEAD)?).map_err(|_| ErrorKind::InvalidData)?;
        check(!line.contains(char::is_control))?;
        let mut remaining = MAX_HEAD - line.len() - 2;
        let mut headers = Vec::new();
        loop {
            let field = read_line(reader, remaining)?;
            if field.is_empty() {
                break;
            }
            remaining -= field.len() + 2;
            field_parts(&field)?;
            headers.push(field);
        }
        Ok(Self { line, headers })
    }

    fn body(&self, request: bool) -> io::Result<Body> {
        let mut length = None;
        let mut chunked = false;
        for field in &self.headers {
            let (name, value) = field_parts(field)?;
            if name.eq_ignore_ascii_case("content-length") {
                check(
                    length.is_none() && !value.is_empty() && value.iter().all(u8::is_ascii_digit),
                )?;
                length = Some(
                    std::str::from_utf8(value)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .ok_or(ErrorKind::InvalidData)?,
                );
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                check(!chunked && value.eq_ignore_ascii_case(b"chunked"))?;
                chunked = true;
            }
        }
        if chunked {
            check(length.is_none())?;
            Ok(Body::Chunked)
        } else if let Some(n) = length {
            Ok(Body::Length(n))
        } else if request {
            Ok(Body::Length(0))
        } else {
            Ok(Body::UntilEof)
        }
    }

    fn status(&self) -> io::Result<u16> {
        let mut parts = self.line.split_ascii_whitespace();
        check(matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1")))?;
        let code = parts.next().ok_or(ErrorKind::InvalidData)?;
        check(code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()))?;
        let code = code.parse().map_err(|_| ErrorKind::InvalidData)?;
        check((100..=599).contains(&code))?;
        Ok(code)
    }
}

fn field_parts(field: &[u8]) -> io::Result<(&str, &[u8])> {
    let pos = field
        .iter()
        .position(|&b| b == b':')
        .ok_or(ErrorKind::InvalidData)?;
    let name = std::str::from_utf8(&field[..pos]).map_err(|_| ErrorKind::InvalidData)?;
    check(
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&b)),
    )?;
    let value = &field[pos + 1..];
    check(!value.iter().any(|&b| b.is_ascii_control() && b != b'\t'))?;
    Ok((name, value.trim_ascii()))
}

struct Request {
    method: String,
    authority: String,
    port: u16,
    origin: String,
    head: Head,
}

impl Request {
    fn parse(head: Head) -> io::Result<Self> {
        let mut words = head.line.split_ascii_whitespace();
        let method = words.next().ok_or(ErrorKind::InvalidData)?.to_owned();
        let target = words.next().ok_or(ErrorKind::InvalidData)?;
        check(matches!(words.next(), Some("HTTP/1.0" | "HTTP/1.1")) && words.next().is_none())?;
        if method == "CONNECT" {
            let (host, port) = target.rsplit_once(':').ok_or(ErrorKind::InvalidData)?;
            check(
                !host.contains(['@', '%', '/', '\\', '#', '?'])
                    && port.bytes().all(|b| b.is_ascii_digit()),
            )?;
            let host = Host::parse(host).map_err(|_| ErrorKind::InvalidData)?;
            let port: u16 = port.parse().map_err(|_| ErrorKind::InvalidData)?;
            check(port != 0)?;
            return Ok(Self {
                method,
                authority: format!("{host}:{port}"),
                port,
                origin: String::new(),
                head,
            });
        }
        check(matches!(
            method.as_str(),
            "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "PATCH" | "OPTIONS"
        ))?;
        let (scheme, rest) = target.split_once("://").ok_or(ErrorKind::InvalidData)?;
        let host = rest.split(['/', '?']).next().unwrap_or_default();
        check(
            scheme.eq_ignore_ascii_case("http")
                && !host.is_empty()
                && !host.contains('@')
                && !rest.contains(['#', '\\']),
        )?;
        let url = Url::parse(target).map_err(|_| ErrorKind::InvalidData)?;
        let host = url.host_str().ok_or(ErrorKind::InvalidData)?;
        let port = url.port().unwrap_or(80);
        check(port != 0)?;
        let authority = format!("{host}:{port}");
        let origin = url[url::Position::BeforePath..].to_owned();
        Ok(Self {
            method,
            authority,
            port,
            origin,
            head,
        })
    }

    fn host(&self) -> &str {
        self.authority
            .rsplit_once(':')
            .unwrap()
            .0
            .trim_matches(['[', ']'])
    }

    fn forward_head(&self, upstream: &Upstream) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        if matches!(upstream, Upstream::Http { .. }) {
            write!(out, "{}\r\n", self.head.line)?;
        } else {
            let version = self
                .head
                .line
                .split_ascii_whitespace()
                .next_back()
                .ok_or(ErrorKind::InvalidData)?;
            write!(out, "{} {} {version}\r\n", self.method, self.origin)?;
        }
        let mut has_host = false;
        for field in &self.head.headers {
            let (name, value) = field_parts(field)?;
            let name = name.to_ascii_lowercase();
            if name.starts_with("proxy-") || matches!(name.as_str(), "connection" | "keep-alive") {
                continue;
            }
            if name == "host" {
                check(!has_host && !value.is_empty())?;
                has_host = true;
            }
            out.extend_from_slice(field);
            out.extend_from_slice(b"\r\n");
        }
        if !has_host {
            let host = self
                .authority
                .strip_suffix(":80")
                .unwrap_or(&self.authority);
            write!(out, "Host: {host}\r\n")?;
        }
        add_auth(&mut out, upstream)?;
        out.extend_from_slice(b"Connection: close\r\n\r\n");
        Ok(out)
    }
}

fn add_auth(out: &mut Vec<u8>, upstream: &Upstream) -> io::Result<()> {
    if let Upstream::Http {
        credentials: Some((user, pass)),
        ..
    } = upstream
    {
        let token = STANDARD.encode(format!("{user}:{pass}"));
        write!(out, "Proxy-Authorization: Basic {token}\r\n")?;
    }
    Ok(())
}

fn http_connect(
    reader: &mut BufReader<&TcpStream>,
    authority: &str,
    upstream: &Upstream,
) -> io::Result<()> {
    let mut head = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n").into_bytes();
    add_auth(&mut head, upstream)?;
    head.extend_from_slice(b"\r\n");
    reader.get_mut().write_all(&head)?;
    let status = Head::read(reader)?.status()?;
    if status == 407 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    check((200..300).contains(&status))
}

fn send(mut to: &TcpStream, data: &[u8], counter: &AtomicU64) -> io::Result<()> {
    to.write_all(data)?;
    counter.fetch_add(data.len() as u64, Relaxed);
    Ok(())
}

fn copy(
    reader: &mut impl Read,
    to: &TcpStream,
    counter: &AtomicU64,
    mut remaining: Option<u64>,
) -> io::Result<()> {
    let mut buffer = [0; 16384];
    while remaining != Some(0) {
        let max = remaining.unwrap_or(u64::MAX).min(buffer.len() as u64) as usize;
        let n = reader.read(&mut buffer[..max])?;
        if n == 0 {
            return if remaining.is_some() {
                Err(ErrorKind::UnexpectedEof.into())
            } else {
                Ok(())
            };
        }
        send(to, &buffer[..n], counter)?;
        if let Some(left) = &mut remaining {
            *left -= n as u64;
        }
    }
    Ok(())
}

enum Body {
    Length(u64),
    Chunked,
    UntilEof,
}

impl Body {
    fn relay(
        self,
        reader: &mut impl BufRead,
        to: &TcpStream,
        counter: &AtomicU64,
    ) -> io::Result<()> {
        match self {
            Self::Length(n) => copy(reader, to, counter, Some(n)),
            Self::UntilEof => copy(reader, to, counter, None),
            Self::Chunked => {
                loop {
                    let mut line = read_line(reader, MAX_HEAD)?;
                    let digits = line.split(|&b| b == b';').next().unwrap_or_default();
                    check(
                        !digits.is_empty()
                            && digits.iter().all(u8::is_ascii_hexdigit)
                            && !line.contains(&b'\r'),
                    )?;
                    let n = std::str::from_utf8(digits)
                        .ok()
                        .and_then(|s| u64::from_str_radix(s, 16).ok())
                        .ok_or(ErrorKind::InvalidData)?;
                    line.extend_from_slice(b"\r\n");
                    send(to, &line, counter)?;
                    if n == 0 {
                        break;
                    }
                    copy(reader, to, counter, Some(n))?;
                    check(read_line(reader, 2)?.is_empty())?;
                    send(to, b"\r\n", counter)?;
                }
                let mut remaining = MAX_HEAD;
                loop {
                    let mut line = read_line(reader, remaining)?;
                    if line.is_empty() {
                        return send(to, b"\r\n", counter);
                    }
                    remaining -= line.len() + 2;
                    let (name, _) = field_parts(&line)?;
                    if !name.to_ascii_lowercase().starts_with("proxy-") {
                        line.extend_from_slice(b"\r\n");
                        send(to, &line, counter)?;
                    }
                }
            }
        }
    }
}

fn response(
    server: &mut BufReader<&TcpStream>,
    client: &TcpStream,
    counter: &AtomicU64,
    is_head: bool,
    replied: &mut bool,
    uploading: impl Fn() -> bool,
) -> io::Result<()> {
    loop {
        if let Err(e) = server.fill_buf() {
            if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) && uploading() {
                continue;
            }
            return Err(e);
        }
        let head = Head::read(server)?;
        let status = head.status()?;
        if status == 407 {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let interim = status < 200;
        check(status != 101)?;
        let body = if is_head || interim || matches!(status, 204 | 304) {
            Body::Length(0)
        } else {
            head.body(false)?
        };
        let mut out = head.line.into_bytes();
        out.extend_from_slice(b"\r\n");
        for field in head.headers {
            out.extend_from_slice(&field);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"\r\n");
        *replied = !interim;
        send(client, &out, counter)?;
        if !interim {
            server.get_ref().set_read_timeout(None)?;
            client.set_write_timeout(None)?;
            return body.relay(server, client, counter);
        }
    }
}

fn pipe(
    mut reader: BufReader<&TcpStream>,
    dest: &TcpStream,
    counter: &AtomicU64,
) -> io::Result<()> {
    let result = copy(&mut reader, dest, counter, None);
    if result.is_ok() {
        let _ = dest.shutdown(Shutdown::Write);
    } else {
        let _ = dest.shutdown(Shutdown::Both);
        let _ = reader.get_ref().shutdown(Shutdown::Both);
    }
    result
}

fn serve(mut client: &TcpStream, state: &State, replied: &mut bool) -> io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(15)))?;
    client.set_write_timeout(Some(TIMEOUT))?;
    let mut input = BufReader::new(client);
    if input.fill_buf()?.is_empty() {
        return Ok(());
    }
    let request = Request::parse(Head::read(&mut input)?)?;
    let route = state.route.lock().unwrap().clone();
    let upstream = &route.upstream;
    let endpoint = match upstream {
        Upstream::Direct => &request.authority,
        Upstream::Http { host_port, .. } | Upstream::Socks5 { host_port, .. } => host_port,
    };
    let body = request.head.body(true)?;
    let remote = connect(endpoint, state)?;
    if let Upstream::Socks5 { credentials, .. } = upstream {
        socks_connect(&remote, credentials.as_ref(), request.host(), request.port)?;
    }
    let server = remote.as_ref();
    let mut output = BufReader::new(server);
    let t = &state.traffic;
    if request.method == "CONNECT" {
        if matches!(upstream, Upstream::Http { .. }) {
            http_connect(&mut output, &request.authority, upstream)?;
        }
        *replied = true;
        client.write_all(ESTABLISHED)?;
        for socket in [client, server] {
            socket.set_read_timeout(None)?;
            socket.set_write_timeout(None)?;
        }
        return thread::scope(|scope| {
            let upload =
                thread::Builder::new().spawn_scoped(scope, || pipe(input, server, &t.up))?;
            let down = pipe(output, client, &t.down);
            upload.join().map_err(|_| ErrorKind::Other)??;
            down
        });
    }

    send(server, &request.forward_head(upstream)?, &t.up)?;
    let is_head = request.method == "HEAD";
    if matches!(body, Body::Length(0)) {
        return response(&mut output, client, &t.down, is_head, replied, || false);
    }
    thread::scope(|scope| {
        let upload = thread::Builder::new().spawn_scoped(scope, || {
            if body.relay(&mut input, server, &t.up).is_err() {
                let _ = server.shutdown(Shutdown::Write);
            }
        })?;
        let result = response(&mut output, client, &t.down, is_head, replied, || {
            !upload.is_finished()
        });
        let _ = client.shutdown(Shutdown::Read);
        let _ = server.shutdown(Shutdown::Both);
        upload.join().map_err(|_| ErrorKind::Other)?;
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock(run: impl FnOnce(TcpStream) + Send + 'static) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind((LOCAL, 0)).unwrap();
        let endpoint = listener.local_addr().unwrap().to_string();
        let worker = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
            run(s);
        });
        (endpoint, worker)
    }

    #[test]
    fn authenticated_http_and_socks5_and_hot_swap() {
        let (http_ep, http_worker) = mock(|mut s| {
            let mut r = BufReader::new(&s);
            let h = Head::read(&mut r).unwrap();
            assert_eq!(h.line, "GET http://example.test/ok HTTP/1.1");
            assert!(
                h.headers
                    .iter()
                    .any(|f| f == b"Proxy-Authorization: Basic YWxpY2U6c2VjcmV0")
            );
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nHTTP")
                .unwrap();
        });
        let bridge = ProxyBridge::start(&format!("http://alice:secret@{http_ep}")).unwrap();
        let mut c = TcpStream::connect((LOCAL, bridge.port())).unwrap();
        c.write_all(b"GET http://example.test/ok HTTP/1.1\r\nHost: example.test\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        c.read_to_string(&mut resp).unwrap();
        assert!(resp.ends_with("HTTP"));
        http_worker.join().unwrap();

        let (socks_ep, socks_worker) = mock(|mut s| {
            let mut buf = [0; 4];
            s.read_exact(&mut buf).unwrap();
            assert_eq!(buf, [5, 2, 0, 2]);
            s.write_all(&[5, 2]).unwrap();
            let mut auth = [0; 10];
            s.read_exact(&mut auth).unwrap();
            assert_eq!(&auth, b"\x01\x03bob\x04pass");
            s.write_all(&[1, 0]).unwrap();
            let mut req_head = [0; 5];
            s.read_exact(&mut req_head).unwrap();
            let mut domain = vec![0; req_head[4] as usize + 2];
            s.read_exact(&mut domain).unwrap();
            s.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80]).unwrap();
            let mut r = BufReader::new(&s);
            let h = Head::read(&mut r).unwrap();
            assert_eq!(h.line, "GET /s5 HTTP/1.1");
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nS5")
                .unwrap();
        });
        bridge
            .set_upstream(&format!("socks5://bob:pass@{socks_ep}"))
            .unwrap();
        let mut c2 = TcpStream::connect((LOCAL, bridge.port())).unwrap();
        c2.write_all(b"GET http://example.test/s5 HTTP/1.1\r\nHost: example.test\r\n\r\n")
            .unwrap();
        let mut resp2 = String::new();
        c2.read_to_string(&mut resp2).unwrap();
        assert!(resp2.ends_with("S5"));
        socks_worker.join().unwrap();

        let snap = bridge.snapshot();
        assert_eq!(snap.mode, "socks5");
        assert!(snap.connections >= 2 && snap.bytes_up > 0 && snap.bytes_down > 0);
        assert!(!snap.target.contains("pass"));
        bridge.shutdown();
    }
}
