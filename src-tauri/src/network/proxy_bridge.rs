//! Local per-profile loopback proxy bridge supporting Direct, HTTP Auth, and RFC 1928/1929 SOCKS5 Auth
//! with zero-restart upstream hot-swapping, live traffic counters, and token-gated local startup dashboard.
use crate::core::RecoverLock;
use zeroize::{Zeroize, Zeroizing};
const IDLE: Duration = Duration::from_secs(120);
use crate::browser::dashboard::{self, DashboardServerContext};
use crate::core::vault::Result;
use crate::network::address;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use url::{Host, Url};

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_HEAD: usize = 64 * 1024;
const SYS_PROXY_CACHE_TTL: Duration = Duration::from_secs(2);
const ESTABLISHED: &[u8] = b"HTTP/1.1 200 Connection Established\r\n\r\n";
const BAD_GATEWAY: &[u8] =
    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

#[derive(Clone, Debug, PartialEq, Eq)]
struct SystemProxyConfig {
    http: Option<Upstream>,
    https: Option<Upstream>,
    socks: Option<Upstream>,
    default_proxy: Option<Upstream>,
    overrides: Vec<String>,
}

fn parse_sys_endpoint(val: &str, default_socks: bool) -> Option<Upstream> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if trimmed.contains("://") {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("https://") {
            format!("http://{}", &trimmed[trimmed.len() - rest.len()..])
        } else if let Some(rest) = lower.strip_prefix("socks://") {
            format!("socks5://{}", &trimmed[trimmed.len() - rest.len()..])
        } else if let Some(rest) = lower.strip_prefix("socks4://") {
            format!("socks5://{}", &trimmed[trimmed.len() - rest.len()..])
        } else {
            trimmed.to_owned()
        }
    } else if default_socks {
        format!("socks5://{trimmed}")
    } else {
        format!("http://{trimmed}")
    };
    let normalized = Zeroizing::new(normalized);
    match address::proxy_parts(&normalized).ok()? {
        Some(mut p) if p.scheme == "http" => Some(Upstream::Http {
            host_port: std::mem::take(&mut p.host_port),
            credentials: p.credentials.take(),
        }),
        Some(mut p) => Some(Upstream::Socks5 {
            host_port: std::mem::take(&mut p.host_port),
            credentials: p.credentials.take(),
        }),
        None => None,
    }
}

fn parse_system_proxy_server(server_raw: &str, override_raw: &str) -> Option<SystemProxyConfig> {
    let raw = server_raw.trim();
    if raw.is_empty() {
        return None;
    }
    let overrides: Vec<String> = override_raw
        .split([';', ' ', '\t', '\r', '\n'])
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut cfg = SystemProxyConfig {
        http: None,
        https: None,
        socks: None,
        default_proxy: None,
        overrides,
    };

    if raw.contains('=') {
        for part in raw.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some((proto, addr)) = part.split_once('=') {
                match proto.trim().to_ascii_lowercase().as_str() {
                    "http" => cfg.http = parse_sys_endpoint(addr, false),
                    "https" => cfg.https = parse_sys_endpoint(addr, false),
                    "socks" | "socks5" | "socks4" => cfg.socks = parse_sys_endpoint(addr, true),
                    _ => {}
                }
            }
        }
    } else {
        cfg.default_proxy = parse_sys_endpoint(raw, false);
    }

    if cfg.http.is_none()
        && cfg.https.is_none()
        && cfg.socks.is_none()
        && cfg.default_proxy.is_none()
    {
        return None;
    }
    Some(cfg)
}

fn is_loopback_host(host: &str) -> bool {
    let clean = host.trim().trim_matches(['[', ']']);
    if clean.eq_ignore_ascii_case("localhost") || clean == "::1" || clean == "0.0.0.0" {
        return true;
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return ip.is_loopback() || ip.is_unspecified();
    }
    false
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<u8> = pattern.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let t: Vec<u8> = text.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn host_matches_override(host: &str, port: u16, overrides: &[String]) -> bool {
    let clean = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if is_loopback_host(&clean) {
        return true;
    }
    let host_port = format!("{clean}:{port}");
    for raw_pat in overrides {
        if raw_pat == "<local>" {
            if !clean.contains('.') && !clean.contains(':') {
                return true;
            }
            continue;
        }
        let pat = raw_pat
            .strip_prefix("http://")
            .or_else(|| raw_pat.strip_prefix("https://"))
            .unwrap_or(raw_pat);
        if pat.is_empty() {
            continue;
        }
        if pat.contains(':') && !pat.starts_with('[') {
            if wildcard_match(pat, &host_port) {
                return true;
            }
        } else if let Some(suffix) = pat.strip_prefix('.') {
            if clean == suffix || clean.ends_with(pat) {
                return true;
            }
        } else if wildcard_match(pat, &clean) {
            return true;
        }
    }
    false
}

fn upstream_endpoint(upstream: &Upstream) -> Option<&str> {
    match upstream {
        Upstream::Direct => None,
        Upstream::Http { host_port, .. } | Upstream::Socks5 { host_port, .. } => Some(host_port),
    }
}

fn is_self_proxy(upstream: &Upstream, self_port: u16) -> bool {
    let Some(ep) = upstream_endpoint(upstream) else {
        return false;
    };
    let Some((h, p_str)) = ep.rsplit_once(':') else {
        return false;
    };
    p_str.parse::<u16>().ok() == Some(self_port) && is_loopback_host(h)
}

fn resolve_system_proxy_from_config(
    cfg: &SystemProxyConfig,
    host: &str,
    port: u16,
    is_connect: bool,
    self_port: u16,
) -> Option<Upstream> {
    if host_matches_override(host, port, &cfg.overrides) {
        return None;
    }
    let chosen = if is_connect {
        cfg.https
            .as_ref()
            .or(cfg.default_proxy.as_ref())
            .or(cfg.http.as_ref())
            .or(cfg.socks.as_ref())
    } else {
        cfg.http
            .as_ref()
            .or(cfg.default_proxy.as_ref())
            .or(cfg.https.as_ref())
            .or(cfg.socks.as_ref())
    }?;
    if is_self_proxy(chosen, self_port) {
        return None;
    }
    Some(chosen.clone())
}

#[cfg(windows)]
fn read_windows_system_proxy_raw() -> Option<SystemProxyConfig> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::w;

    let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let mut enabled: u32 = 0;
    let mut enabled_len: u32 = size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyEnable"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut enabled as *mut u32).cast()),
            Some(&mut enabled_len),
        )
    };
    if rc.is_err() || enabled == 0 {
        return None;
    }

    let mut srv_buf = [0u16; 1024];
    let mut srv_bytes: u32 = (srv_buf.len() * 2) as u32;
    let rc_srv = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyServer"),
            RRF_RT_REG_SZ,
            None,
            Some(srv_buf.as_mut_ptr().cast()),
            Some(&mut srv_bytes),
        )
    };
    if rc_srv.is_err() || srv_bytes < 2 {
        return None;
    }
    let srv_slice = &srv_buf[..(srv_bytes as usize / 2).saturating_sub(1)];
    let server_raw = String::from_utf16_lossy(srv_slice);

    let mut ovr_buf = [0u16; 2048];
    let mut ovr_bytes: u32 = (ovr_buf.len() * 2) as u32;
    let override_raw = unsafe {
        let rc_ovr = RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyOverride"),
            RRF_RT_REG_SZ,
            None,
            Some(ovr_buf.as_mut_ptr().cast()),
            Some(&mut ovr_bytes),
        );
        if rc_ovr.is_ok() && ovr_bytes >= 2 {
            let ovr_slice = &ovr_buf[..(ovr_bytes as usize / 2).saturating_sub(1)];
            String::from_utf16_lossy(ovr_slice)
        } else {
            String::new()
        }
    };

    parse_system_proxy_server(&server_raw, &override_raw)
}

#[cfg(not(windows))]
fn read_windows_system_proxy_raw() -> Option<SystemProxyConfig> {
    None
}

type SystemProxyCache = Mutex<Option<(Instant, Option<SystemProxyConfig>)>>;

#[cfg(test)]
type TestSysProxyOverride = Mutex<Option<Option<SystemProxyConfig>>>;

#[cfg(test)]
static TEST_SYS_PROXY_OVERRIDE: OnceLock<TestSysProxyOverride> = OnceLock::new();

fn read_system_proxy_cached() -> Option<SystemProxyConfig> {
    #[cfg(test)]
    if let Some(guard) = TEST_SYS_PROXY_OVERRIDE.get()
        && let Some(overridden) = guard.lock().or_recover().clone()
    {
        return overridden;
    }

    static CACHE: OnceLock<SystemProxyCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().or_recover();
        if let Some((ts, ref cfg)) = *guard
            && ts.elapsed() < SYS_PROXY_CACHE_TTL
        {
            return cfg.clone();
        }
    }
    let fresh = read_windows_system_proxy_raw();
    *cache.lock().or_recover() = Some((Instant::now(), fresh.clone()));
    fresh
}

fn resolve_system_proxy(
    host: &str,
    port: u16,
    is_connect: bool,
    self_port: u16,
) -> Option<Upstream> {
    let cfg = read_system_proxy_cached()?;
    resolve_system_proxy_from_config(&cfg, host, port, is_connect, self_port)
}

/// Returns the current Windows system proxy as a reqwest-compatible URL (e.g. `http://127.0.0.1:7897`
/// or `socks5://127.0.0.1:10808`) for external hosts, reusing the same cached registry reader.
pub fn system_proxy_url_for_host(host: &str, port: u16, is_https: bool) -> Option<String> {
    match &resolve_system_proxy(host, port, is_https, 0)? {
        Upstream::Direct => None,
        Upstream::Http { host_port, .. } => Some(format!("http://{host_port}")),
        Upstream::Socks5 { host_port, .. } => Some(format!("socks5://{host_port}")),
    }
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn build_friendly_http_502(host: &str, reason: &str, is_direct: bool) -> Vec<u8> {
    let safe_host = html_escape(host);
    let safe_reason = html_escape(reason);
    let single_word_hint = !host.is_empty() && !host.contains('.') && !is_loopback_host(host);
    let (title, body_html) = if single_word_hint {
        (
            format!("「{safe_host}」不是完整网址"),
            format!(
                "<p>当前内核（Ungoogled-Chromium）默认关闭地址栏搜索引擎，直接输入关键词 <code>{safe_host}</code> 会被当作无后缀域名 <code>http://{safe_host}/</code> 访问，因此无法解析。</p>\
                 <ul>\
                   <li>请直接输入完整网址访问，例如 <code>https://{safe_host}.com</code></li>\
                   <li>如需在地址栏直接搜索关键词，可在地址栏打开 <code>chrome://settings/search</code>，将默认搜索引擎设为 <b>Google</b> 或 <b>Bing</b></li>\
                 </ul>"
            ),
        )
    } else if is_direct {
        (
            format!("无法连接到 {safe_host}"),
            format!(
                "<p>当前窗口处于「本机网络（自动跟随 Windows 系统代理）」模式，但连接目标站点失败（{safe_reason}）。</p>\
                 <ul>\
                   <li>如访问海外站点，请确认本机代理软件（如 Clash / v2rayN）已开启系统代理且正常运行</li>\
                   <li>也可在 LumaBrowse 窗口列表点击 <b>+</b> 按钮为本窗口绑定一条独立代理线路</li>\
                 </ul>"
            ),
        )
    } else {
        (
            format!("独立代理连接失败：{safe_host}"),
            format!(
                "<p>当前窗口绑定的独立代理无法完成连接（{safe_reason}）。为防止多号防关联 IP 泄漏，系统已严格拦截，不会回退至本机网络。</p>\
                 <ul>\
                   <li>请在 LumaBrowse「代理 IP」页面测速检查该线路是否可用</li>\
                   <li>或点击窗口列表的 <b>+</b> 按钮零重启热切至其他健康线路</li>\
                 </ul>"
            ),
        )
    };
    let html = format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{title} - LumaBrowse</title>\
         <style>body{{font-family:'Segoe UI','Microsoft YaHei UI',sans-serif;background:#f5f7fa;color:#1e293b;margin:0;padding:48px 20px;}}\
         .card{{max-width:580px;margin:0 auto;background:#fff;border:1px solid #e2e8f0;border-radius:14px;padding:28px 30px;box-shadow:0 8px 28px rgba(15,23,42,.06);}}\
         h1{{margin:0 0 12px;font-size:19px;color:#0f172a;}}p,li{{font-size:13.5px;line-height:1.7;color:#475569;}}\
         ul{{padding-left:20px;margin:12px 0 0;}}code{{background:#f1f5f9;border:1px solid #e2e8f0;border-radius:5px;padding:1px 6px;font-size:12.5px;color:#1d4ed8;}}\
         .foot{{margin-top:18px;padding-top:12px;border-top:1px solid #f1f5f9;font-size:12px;color:#94a3b8;}}</style></head>\
         <body><div class=\"card\"><h1>{title}</h1>{body_html}<div class=\"foot\">LumaBrowse Local Proxy Bridge · HTTP 502</div></div></body></html>"
    );
    format!(
        "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    )
    .into_bytes()
}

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

impl Drop for Upstream {
    fn drop(&mut self) {
        match self {
            Self::Direct => {}
            Self::Http { credentials, .. } | Self::Socks5 { credentials, .. } => {
                credentials.zeroize()
            }
        }
    }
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
            Some(mut p) if p.scheme == "http" => Upstream::Http {
                host_port: std::mem::take(&mut p.host_port),
                credentials: p.credentials.take(),
            },
            Some(mut p) => Upstream::Socks5 {
                host_port: std::mem::take(&mut p.host_port),
                credentials: p.credentials.take(),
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
    slots: Arc<tokio::sync::Semaphore>,
    port: u16,
    route: Mutex<Arc<Route>>,
    dashboard: Mutex<Option<DashboardServerContext>>,
    stopped: AtomicBool,
    traffic: Traffic,
    last_error: Mutex<&'static str>,
    sockets: Mutex<Vec<Weak<TcpStream>>>,
}

impl State {
    fn track(&self, socket: TcpStream) -> io::Result<Arc<TcpStream>> {
        let mut sockets = self.sockets.lock().or_recover();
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
            static TOTAL: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(512);
            let Ok(global) = TOTAL.try_acquire() else {
                continue;
            };
            let Ok(permit) = self.slots.clone().try_acquire_owned() else {
                continue;
            };
            let Ok(client) = self.track(client) else {
                break;
            };
            let state = self.clone();
            self.traffic.connections.fetch_add(1, Relaxed);
            self.traffic.active.fetch_add(1, Relaxed);
            let session = Session {
                state: state.clone(),
                client: client.clone(),
                _global: global,
                _local: permit,
            };
            let worker = thread::Builder::new()
                .stack_size(512 * 1024)
                .name("proxy-session".into())
                .spawn(move || {
                    let mut replied = false;
                    let mut fail_ctx = FailContext::default();
                    if let Err(e) = serve(&client, &state, &mut replied, &mut fail_ctx, session)
                        && !state.stopped.load(Relaxed)
                        && !replied
                    {
                        let reason = match e.kind() {
                            ErrorKind::PermissionDenied => "代理认证失败",
                            ErrorKind::TimedOut | ErrorKind::WouldBlock => "代理连接超时",
                            ErrorKind::InvalidData => "无效的代理请求或响应",
                            _ => "代理连接或握手失败",
                        };
                        *state.last_error.lock().or_recover() = reason;
                        if fail_ctx.is_plain_get && !fail_ctx.host.is_empty() {
                            let body =
                                build_friendly_http_502(&fail_ctx.host, reason, fail_ctx.is_direct);
                            let _ = (&*client).write_all(&body);
                        } else {
                            let _ = (&*client).write_all(BAD_GATEWAY);
                        }
                    }
                });
            if worker.is_err() {
                *self.last_error.lock().or_recover() = "无法创建代理连接线程";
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
            slots: Arc::new(tokio::sync::Semaphore::new(128)),
            port: listener.local_addr()?.port(),
            route: Mutex::new(route),
            dashboard: Mutex::new(None),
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
        let mut current = self.state.route.lock().or_recover();
        *current = route;
        *self.state.last_error.lock().or_recover() = "";
        if let Some(ref ctx) = *self.state.dashboard.lock().or_recover() {
            let (mode, masked) = dashboard::masked_proxy_summary(proxy_str);
            ctx.update_proxy_summary(mode, masked);
        }
        Ok(())
    }

    /// Attaches a per-launch token-gated startup dashboard (`工作台`) served strictly on this
    /// bridge's own loopback port, returning its full launch URL.
    pub fn attach_dashboard(&self, ctx: DashboardServerContext) -> String {
        let token = ctx.token.clone();
        *self.state.dashboard.lock().or_recover() = Some(ctx);
        format!("http://127.0.0.1:{}/dashboard.html?t={token}", self.port())
    }

    pub fn snapshot(&self) -> BridgeSnapshot {
        let route = self.state.route.lock().or_recover();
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
            last_error: self.state.last_error.lock().or_recover().to_string(),
        }
    }

    pub fn shutdown(&self) {
        let mut listener = self.listener.lock().or_recover();
        if let Some(handle) = listener.take() {
            self.state.stopped.store(true, Relaxed);
            for socket in self
                .state
                .sockets
                .lock()
                .or_recover()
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
            let mut auth = Zeroizing::new(Vec::with_capacity(user.len() + pass.len() + 3));
            auth.extend_from_slice(&[1, user.len() as u8]);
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
            .map_or(self.authority.as_str(), |(host, _)| host)
            .trim_matches(['[', ']'])
    }

    fn forward_head(&self, upstream: &Upstream) -> io::Result<Zeroizing<Vec<u8>>> {
        let mut out = Zeroizing::new(Vec::new());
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
        let plain = Zeroizing::new(format!("{user}:{pass}"));
        let encoded = Zeroizing::new(STANDARD.encode(plain.as_bytes()));
        let token = encoded.as_str();
        out.reserve(token.len() + 80);
        write!(out, "Proxy-Authorization: Basic {token}\r\n")?;
    }
    Ok(())
}

fn http_connect(
    reader: &mut BufReader<&TcpStream>,
    authority: &str,
    upstream: &Upstream,
) -> io::Result<()> {
    let head = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n").into_bytes();
    let mut head = Zeroizing::new(head);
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
            if let Ok((name, _)) = field_parts(&field)
                && matches!(
                    name.to_ascii_lowercase().as_str(),
                    "connection" | "keep-alive" | "proxy-connection"
                )
            {
                continue;
            }
            out.extend_from_slice(&field);
            out.extend_from_slice(b"\r\n");
        }
        if !interim {
            out.extend_from_slice(b"Connection: close\r\n");
        }
        out.extend_from_slice(b"\r\n");
        *replied = !interim;
        send(client, &out, counter)?;
        if !interim {
            server.get_ref().set_read_timeout(Some(IDLE))?;
            client.set_write_timeout(Some(IDLE))?;
            return body.relay(server, client, counter);
        }
    }
}

struct Session {
    state: Arc<State>,
    client: Arc<TcpStream>,
    _global: tokio::sync::SemaphorePermit<'static>,
    _local: tokio::sync::OwnedSemaphorePermit,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.state.traffic.active.fetch_sub(1, Relaxed);
    }
}

// Handshake, proxy selection and HTTP parsing remain synchronous. Established
// tunnels share a bounded reactor, with one independent FIN per direction.
fn transfer_tunnel(session: Session, remote: Arc<TcpStream>) -> io::Result<()> {
    static IO: OnceLock<io::Result<tokio::runtime::Runtime>> = OnceLock::new();
    let rt = IO
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("bridge-io")
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|e| io::Error::from(e.kind()))?;
    session.client.set_nonblocking(true)?;
    remote.set_nonblocking(true)?;
    let client = session.client.try_clone()?;
    let server = remote.try_clone()?;
    client.set_nonblocking(true)?;
    server.set_nonblocking(true)?;
    rt.spawn(async move {
        // Register from the long-lived reactor, not from a handshake
        // thread about to exit (Windows cancels pending thread I/O).
        let Ok(a) = tokio::net::TcpStream::from_std(client) else {
            return;
        };
        let Ok(b) = tokio::net::TcpStream::from_std(server) else {
            return;
        };
        let activity = crate::network::idle::Activity::new();
        let traffic = &session.state.traffic;
        let local = EndpointIo {
            stream: &a,
            raw: &session.client,
        };
        let upstream = EndpointIo {
            stream: &b,
            raw: &remote,
        };
        let both = async {
            tokio::try_join!(
                pump(&local, &upstream, &traffic.up, &activity),
                pump(&upstream, &local, &traffic.down, &activity)
            )
        };
        tokio::select! {_=both=>{},_=activity.idle(IDLE)=>{}}
    });
    Ok(())
}

struct EndpointIo<'a> {
    stream: &'a tokio::net::TcpStream,
    raw: &'a TcpStream,
}

// A duplicated Winsock handle can miss an edge when data and FIN arrive
// together. Only one pump owns each direction. Recheck the nonblocking
// socket after a quiet second without resetting the duplex idle deadline.
async fn transfer_io<F: std::future::Future<Output = io::Result<()>>>(
    ready: impl Fn() -> F,
    mut attempt: impl FnMut(bool) -> io::Result<usize>,
) -> io::Result<usize> {
    loop {
        match attempt(false) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            result => return result,
        }
        match tokio::time::timeout(Duration::from_secs(1), ready()).await {
            Ok(result) => result?,
            Err(_) => match attempt(true) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                result => return result,
            },
        }
    }
}

async fn pump(
    from: &EndpointIo<'_>,
    to: &EndpointIo<'_>,
    count: &AtomicU64,
    activity: &crate::network::idle::Activity,
) -> io::Result<()> {
    let mut buf = vec![0u8; 8192];
    let mut input = from.raw;
    let mut output = to.raw;
    loop {
        let n = transfer_io(
            || from.stream.readable(),
            |probe| {
                if probe {
                    input.read(&mut buf)
                } else {
                    from.stream.try_read(&mut buf)
                }
            },
        )
        .await?;
        if n == 0 {
            return to.raw.shutdown(Shutdown::Write);
        }
        let mut tail = &buf[..n];
        while !tail.is_empty() {
            let written = transfer_io(
                || to.stream.writable(),
                |probe| {
                    if probe {
                        output.write(tail)
                    } else {
                        to.stream.try_write(tail)
                    }
                },
            )
            .await?;
            if written == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            tail = &tail[written..];
            count.fetch_add(written as u64, Relaxed);
            activity.touch();
        }
    }
}

#[derive(Default)]
struct FailContext {
    host: String,
    is_plain_get: bool,
    is_direct: bool,
}

fn header_host(head: &Head) -> Option<String> {
    for field in &head.headers {
        if let Ok((name, value)) = field_parts(field)
            && name.eq_ignore_ascii_case("host")
        {
            return std::str::from_utf8(value).ok().map(str::to_owned);
        }
    }
    None
}

fn host_header_is_own_bridge(host_val: &str, own_port: u16) -> bool {
    let trimmed = host_val.trim();
    if let Some((h, p)) = trimmed.rsplit_once(':') {
        p.parse::<u16>().ok() == Some(own_port) && is_loopback_host(h)
    } else {
        false
    }
}

/// If the incoming HTTP request targets this bridge's own loopback dashboard endpoints
/// (`/dashboard.html`, `/dashboard/api/info`, `/dashboard/api/probe`) — either in origin-form
/// or absolute-form `http://127.0.0.1:<own_port>/dashboard...` — returns `(method, path_and_query)`.
fn match_local_dashboard_request(head: &Head, own_port: u16) -> Option<(String, String)> {
    let mut words = head.line.split_ascii_whitespace();
    let method = words.next()?;
    let target = words.next()?;
    let version = words.next()?;
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || words.next().is_some() {
        return None;
    }
    if !matches!(method, "GET" | "HEAD" | "POST") {
        return None;
    }
    let path_and_query = if target.starts_with('/') {
        // Origin-form request directly against 127.0.0.1:<own_port>
        if let Some(h) = header_host(head)
            && !host_header_is_own_bridge(&h, own_port)
        {
            return None;
        }
        target.to_owned()
    } else if target.to_ascii_lowercase().starts_with("http://") {
        // Absolute-form proxy request targeting 127.0.0.1:<own_port>/dashboard...
        let url = Url::parse(target).ok()?;
        let host = url.host_str()?;
        let port = url.port().unwrap_or(80);
        if port != own_port || !is_loopback_host(host) {
            return None;
        }
        url[url::Position::BeforePath..].to_owned()
    } else {
        return None;
    };

    let path_only = path_and_query
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(&path_and_query);
    if matches!(
        path_only,
        "/dashboard.html" | "/dashboard/api/info" | "/dashboard/api/probe"
    ) {
        Some((method.to_owned(), path_and_query))
    } else {
        None
    }
}

fn extract_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

fn write_local_http_response(
    mut client: &TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    is_head: bool,
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    client.write_all(header.as_bytes())?;
    if !is_head && !body.is_empty() {
        client.write_all(body)?;
    }
    Ok(())
}

fn serve_local_dashboard(
    client: &TcpStream,
    state: &State,
    method: &str,
    path_and_query: &str,
    replied: &mut bool,
) -> io::Result<()> {
    let is_head = method == "HEAD";
    let ctx_opt = state.dashboard.lock().or_recover().clone();
    let Some(ctx) = ctx_opt else {
        *replied = true;
        return write_local_http_response(
            client,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Dashboard not attached",
            is_head,
        );
    };

    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    let token = extract_query_param(query, "t").unwrap_or("");
    if !ctx.verify_token(token) {
        *replied = true;
        return write_local_http_response(
            client,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Forbidden",
            is_head,
        );
    }

    match (method, path) {
        ("GET" | "HEAD", "/dashboard.html") => {
            let html = dashboard::render_dashboard_html(&ctx.token);
            *replied = true;
            write_local_http_response(
                client,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
                is_head,
            )
        }
        ("GET" | "HEAD", "/dashboard/api/info") => {
            let json = ctx.snapshot_json();
            *replied = true;
            write_local_http_response(
                client,
                "200 OK",
                "application/json; charset=utf-8",
                json.as_bytes(),
                is_head,
            )
        }
        ("GET" | "POST" | "HEAD", "/dashboard/api/probe") => {
            let json = if is_head {
                String::new()
            } else {
                ctx.run_live_probe_json()
            };
            *replied = true;
            write_local_http_response(
                client,
                "200 OK",
                "application/json; charset=utf-8",
                json.as_bytes(),
                is_head,
            )
        }
        _ => {
            *replied = true;
            write_local_http_response(
                client,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                b"Method Not Allowed",
                is_head,
            )
        }
    }
}

fn serve(
    mut client: &TcpStream,
    state: &State,
    replied: &mut bool,
    fail_ctx: &mut FailContext,
    session: Session,
) -> io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(15)))?;
    client.set_write_timeout(Some(TIMEOUT))?;
    let mut input = BufReader::new(client);
    if input.fill_buf()?.is_empty() {
        return Ok(());
    }
    let head = Head::read(&mut input)?;
    if let Some((method, path_and_query)) = match_local_dashboard_request(&head, state.port) {
        return serve_local_dashboard(client, state, &method, &path_and_query, replied);
    }
    let request = Request::parse(head)?;
    let route = state.route.lock().or_recover().clone();
    let is_connect = request.method == "CONNECT";
    fail_ctx.host = request.host().to_owned();
    fail_ctx.is_plain_get = request.method == "GET";
    fail_ctx.is_direct = route.upstream == Upstream::Direct;

    let body = request.head.body(true)?;

    // In Direct mode, automatically follow Windows System Proxy (with 2s cache, bypass & self-loop guards).
    // When a profile binds an explicit proxy (Http/Socks5), NEVER consult or fall back to system proxy!
    let (effective_upstream, remote) = match &route.upstream {
        Upstream::Direct => {
            if let Some(sys_upstream) =
                resolve_system_proxy(request.host(), request.port, is_connect, state.port)
                && let Some(sys_ep) = upstream_endpoint(&sys_upstream)
            {
                match connect(sys_ep, state) {
                    Ok(stream) => (sys_upstream, stream),
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::ConnectionRefused | ErrorKind::AddrNotAvailable
                        ) =>
                    {
                        // System proxy daemon is not running; fall back gracefully to direct connection.
                        (Upstream::Direct, connect(&request.authority, state)?)
                    }
                    Err(e) => return Err(e),
                }
            } else {
                (Upstream::Direct, connect(&request.authority, state)?)
            }
        }
        explicit @ (Upstream::Http { host_port, .. } | Upstream::Socks5 { host_port, .. }) => {
            (explicit.clone(), connect(host_port, state)?)
        }
    };

    let upstream = &effective_upstream;
    if let Upstream::Socks5 { credentials, .. } = upstream {
        socks_connect(&remote, credentials.as_ref(), request.host(), request.port)?;
    }
    let server = remote.as_ref();
    let mut output = BufReader::new(server);
    let t = &state.traffic;
    if is_connect {
        if matches!(upstream, Upstream::Http { .. }) {
            http_connect(&mut output, &request.authority, upstream)?;
        }
        *replied = true;
        client.write_all(ESTABLISHED)?;
        for socket in [client, server] {
            socket.set_read_timeout(Some(IDLE))?;
            socket.set_write_timeout(Some(IDLE))?;
        }
        // Forward any payload that was coalesced with CONNECT headers.
        send(server, input.buffer(), &t.up)?;
        send(client, output.buffer(), &t.down)?;
        return transfer_tunnel(session, remote);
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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tunnel_budget_and_half_close() -> Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let full = std::env::var_os("LUMA_PERF_RUST").is_some();
        let listener = tokio::net::TcpListener::bind((LOCAL, 0)).await?;
        let port = listener.local_addr()?.port();
        let server = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    socket.read_to_end(&mut bytes).await.unwrap();
                    socket.write_all(&bytes).await.unwrap();
                    socket.shutdown().await.unwrap();
                });
            }
        });
        let bridges = (0..4)
            .map(|_| ProxyBridge::start(""))
            .collect::<Result<Vec<_>>>()?;
        let body = vec![0x5au8; 65536];
        for &count in if full { &[32, 128, 512][..] } else { &[8][..] } {
            let start = Instant::now();
            let mut streams = Vec::new();
            for i in 0..count {
                let mut s = tokio::net::TcpStream::connect((LOCAL, bridges[i % 4].port())).await?;
                s.write_all(
                    format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
                        .as_bytes(),
                )
                .await?;
                let mut header = vec![0; ESTABLISHED.len()];
                s.read_exact(&mut header).await?;
                assert_eq!(header, ESTABLISHED);
                streams.push(s);
            }
            let peak: u64 = bridges.iter().map(|b| b.snapshot().active).sum();
            assert_eq!(peak, count as u64);
            let transfer = Instant::now();
            let jobs = streams.into_iter().map(|mut socket| {
                let body = &body;
                async move {
                    socket.write_all(body).await.unwrap();
                    socket.shutdown().await.unwrap();
                    let mut echo = Vec::new();
                    socket.read_to_end(&mut echo).await.unwrap();
                    assert_eq!(&echo, body);
                }
            });
            tokio::time::timeout(
                Duration::from_secs(30),
                futures_util::future::join_all(jobs),
            )
            .await?;
            println!(
                "PERF bridge peak={peak} elapsed_ms={} duplex_MiB_s={:.1}",
                start.elapsed().as_millis(),
                count as f64 / 8. / transfer.elapsed().as_secs_f64()
            );
            for _ in 0..100 {
                if bridges.iter().all(|b| b.snapshot().active == 0) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(bridges.iter().all(|b| b.snapshot().active == 0));
        }
        if full {
            let prior = bridges[0].snapshot().connections;
            for i in 0..10000 {
                // Avoid consuming the host's dynamic ports in TIME_WAIT.
                // This phase exercises abrupt disconnects, after the FIN suite.
                let s = tokio::net::TcpSocket::new_v4()?;
                s.set_zero_linger()?;
                let connection = s.connect((LOCAL, bridges[0].port()).into()).await?;
                drop(connection);
                if i % 32 == 31 {
                    tokio::time::sleep(Duration::from_millis(8)).await;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(bridges[0].snapshot().active, 0);
            assert_eq!(bridges[0].snapshot().connections - prior, 10000);
            println!("PERF short=10000 active=0");
        }
        server.abort();
        Ok(())
    }
    #[test]
    fn saturated_bridge_rejects_before_spawning_and_recovers() {
        let bridge = ProxyBridge::start("").unwrap();
        let permits = bridge
            .state
            .slots
            .clone()
            .try_acquire_many_owned(128)
            .unwrap();
        let connect = || TcpStream::connect((LOCAL, bridge.port())).unwrap();
        let mut rejected = connect();
        rejected
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        match rejected.read(&mut [0]) {
            Ok(n) => assert_eq!(n, 0),
            Err(e) => assert!(matches!(
                e.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            )),
        }
        assert_eq!(bridge.snapshot().connections, 0);
        drop(permits);
        let mut accepted = connect();
        accepted
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        accepted.write_all(b"invalid\r\n\r\n").unwrap();
        let mut reply = [0; 12];
        accepted.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"HTTP/1.1 502");
        bridge.shutdown();
    }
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

    #[test]
    fn parses_windows_proxy_server_overrides_and_blocks_self_loop() {
        // 1. Simple Clash/Mihomo host:port format + standard Windows ProxyOverride
        let cfg = parse_system_proxy_server(
            "127.0.0.1:7897",
            "localhost;127.*;10.*;192.168.*;*.local;<local>",
        )
        .unwrap();
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "chatgpt.com", 443, true, 19999),
            Some(Upstream::Http {
                host_port: "127.0.0.1:7897".into(),
                credentials: None,
            })
        );
        // Loopback, wildcard, and <local> must bypass system proxy
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "127.0.0.1", 8080, false, 19999),
            None
        );
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "localhost", 3000, false, 19999),
            None
        );
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "192.168.1.10", 80, false, 19999),
            None
        );
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "printer.local", 80, false, 19999),
            None
        );
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "intranet", 80, false, 19999),
            None
        );
        // Self-loop prevention: if system proxy points at our own bridge port, MUST return None!
        assert_eq!(
            resolve_system_proxy_from_config(&cfg, "chatgpt.com", 443, true, 7897),
            None
        );

        // 2. Per-protocol Windows format: http=...;https=...;socks=...
        let multi = parse_system_proxy_server(
            "http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:7892",
            "*.cn",
        )
        .unwrap();
        assert_eq!(
            resolve_system_proxy_from_config(&multi, "example.com", 80, false, 19999),
            Some(Upstream::Http {
                host_port: "127.0.0.1:7890".into(),
                credentials: None,
            })
        );
        assert_eq!(
            resolve_system_proxy_from_config(&multi, "example.com", 443, true, 19999),
            Some(Upstream::Http {
                host_port: "127.0.0.1:7891".into(),
                credentials: None,
            })
        );
        assert_eq!(
            resolve_system_proxy_from_config(&multi, "baidu.cn", 443, true, 19999),
            None
        );

        // 3. Explicit socks5:// system proxy
        let s5 = parse_system_proxy_server("socks5://127.0.0.1:10808", "").unwrap();
        assert_eq!(
            resolve_system_proxy_from_config(&s5, "openai.com", 443, true, 19999),
            Some(Upstream::Socks5 {
                host_port: "127.0.0.1:10808".into(),
                credentials: None,
            })
        );
    }

    #[test]
    fn direct_mode_follows_system_proxy_and_explicit_proxy_stays_isolated() {
        let _lock = TEST_SYS_PROXY_OVERRIDE.get_or_init(|| Mutex::new(None));
        struct ResetGuard;
        impl Drop for ResetGuard {
            fn drop(&mut self) {
                if let Some(m) = TEST_SYS_PROXY_OVERRIDE.get() {
                    *m.lock().unwrap() = None;
                }
            }
        }
        let _reset = ResetGuard;

        // 1. Mock system proxy (simulating Clash 127.0.0.1:7897)
        let (sys_ep, sys_worker) = mock(|mut s| {
            let mut r = BufReader::new(&s);
            let h = Head::read(&mut r).unwrap();
            assert_eq!(h.line, "GET http://chatgpt.com/test HTTP/1.1");
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nSYS_PROXY")
                .unwrap();
        });
        *TEST_SYS_PROXY_OVERRIDE.get().unwrap().lock().unwrap() = Some(parse_system_proxy_server(
            &sys_ep,
            "localhost;127.*;<local>",
        ));

        // 2. Direct-mode ProxyBridge MUST automatically forward external host via system proxy
        let direct_bridge = ProxyBridge::start("").unwrap();
        let mut c1 = TcpStream::connect((LOCAL, direct_bridge.port())).unwrap();
        c1.write_all(b"GET http://chatgpt.com/test HTTP/1.1\r\nHost: chatgpt.com\r\n\r\n")
            .unwrap();
        let mut resp1 = String::new();
        c1.read_to_string(&mut resp1).unwrap();
        assert!(resp1.ends_with("SYS_PROXY"), "got: {resp1}");
        sys_worker.join().unwrap();

        // 3. Direct-mode ProxyBridge MUST bypass system proxy for loopback targets
        let (local_ep, local_worker) = mock(|mut s| {
            let mut r = BufReader::new(&s);
            let h = Head::read(&mut r).unwrap();
            assert_eq!(h.line, "GET /local-hit HTTP/1.1");
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nLOCAL")
                .unwrap();
        });
        let mut c2 = TcpStream::connect((LOCAL, direct_bridge.port())).unwrap();
        c2.write_all(
            format!("GET http://{local_ep}/local-hit HTTP/1.1\r\nHost: {local_ep}\r\n\r\n")
                .as_bytes(),
        )
        .unwrap();
        let mut resp2 = String::new();
        c2.read_to_string(&mut resp2).unwrap();
        assert!(resp2.ends_with("LOCAL"), "got: {resp2}");
        local_worker.join().unwrap();

        // 4. Profile with EXPLICIT independent proxy MUST strictly hit ONLY its own proxy (zero leak to system proxy!)
        let (own_ep, own_worker) = mock(|mut s| {
            let mut r = BufReader::new(&s);
            let h = Head::read(&mut r).unwrap();
            assert_eq!(h.line, "GET http://chatgpt.com/isolated HTTP/1.1");
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nOWN_PROXY")
                .unwrap();
        });
        let isolated_bridge = ProxyBridge::start(&format!("http://{own_ep}")).unwrap();
        let mut c3 = TcpStream::connect((LOCAL, isolated_bridge.port())).unwrap();
        c3.write_all(b"GET http://chatgpt.com/isolated HTTP/1.1\r\nHost: chatgpt.com\r\n\r\n")
            .unwrap();
        let mut resp3 = String::new();
        c3.read_to_string(&mut resp3).unwrap();
        assert!(resp3.ends_with("OWN_PROXY"), "got: {resp3}");
        own_worker.join().unwrap();

        // 5. Bare single-label keyword HTTP GET returns friendly Chinese guidance HTML with status 502
        let mut c4 = TcpStream::connect((LOCAL, direct_bridge.port())).unwrap();
        c4.write_all(
            b"GET http://nonexistentkeywordxyz/ HTTP/1.1\r\nHost: nonexistentkeywordxyz\r\n\r\n",
        )
        .unwrap();
        let mut resp4 = String::new();
        c4.read_to_string(&mut resp4).unwrap();
        assert!(resp4.starts_with("HTTP/1.1 502 Bad Gateway"));
        assert!(resp4.contains("chrome://settings/search"));

        direct_bridge.shutdown();
        isolated_bridge.shutdown();
    }

    #[test]
    fn dashboard_routes_enforce_token_hide_secrets_and_preserve_proxying() {
        use crate::browser::dashboard::{DashboardServerContext, build_dashboard_snapshot};
        use crate::core::model::{Profile, ProfileConfig};
        use crate::network::probe::ProbeResult;

        let (http_ep, http_worker) = mock(|mut s| {
            let mut r = BufReader::new(&s);
            let h = Head::read(&mut r).unwrap();
            assert_eq!(h.line, "GET http://example.test/still-proxied HTTP/1.1");
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nPROXIED")
                .unwrap();
        });

        let secret_pass = "UltraSecretBridgePass!42";
        let bridge = ProxyBridge::start(&format!("http://alice:{secret_pass}@{http_ep}")).unwrap();

        let profile = Profile {
            id: 3,
            config: ProfileConfig {
                name: "东京旗舰店铺".into(),
                group: "跨境主力".into(),
                note: "高优运营窗口".into(),
                tags: vec!["JP".into(), "核心".into()],
                proxy: format!("http://alice:{secret_pass}@{http_ep}"),
                ..Default::default()
            },
            ..Default::default()
        };
        let snap = build_dashboard_snapshot(
            &profile,
            "Fingerprint-Chromium 148",
            "148.0.6778.0",
            true,
            None,
        );
        let ctx = DashboardServerContext::new(
            snap,
            Arc::new(|| {
                (
                    ProbeResult {
                        ok: true,
                        ip: "203.0.113.88".into(),
                        country: "Japan".into(),
                        country_code: "JP".into(),
                        region: "Tokyo".into(),
                        city: "Tokyo".into(),
                        timezone: "Asia/Tokyo".into(),
                        isp: "KDDI Corporation".into(),
                        asn: "AS2516".into(),
                        risk_score: 4,
                        ip_type_label: "原生 IP · 家庭宽带".into(),
                        source: "mock-test".into(),
                        ms: 82,
                        ..Default::default()
                    },
                    None,
                )
            }),
        );
        let dash_url = bridge.attach_dashboard(ctx);
        let parsed = Url::parse(&dash_url).unwrap();
        let token = parsed
            .query_pairs()
            .find(|(k, _)| k == "t")
            .map(|(_, v)| v.into_owned())
            .unwrap();
        let port = bridge.port();

        // 1. Missing token -> 403 Forbidden
        let mut c_no_tok = TcpStream::connect((LOCAL, port)).unwrap();
        c_no_tok
            .write_all(
                format!("GET /dashboard.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut r_no_tok = String::new();
        c_no_tok.read_to_string(&mut r_no_tok).unwrap();
        assert!(
            r_no_tok.starts_with("HTTP/1.1 403 Forbidden"),
            "got: {r_no_tok}"
        );

        // 2. Wrong token -> 403 Forbidden
        let mut c_bad_tok = TcpStream::connect((LOCAL, port)).unwrap();
        c_bad_tok
            .write_all(
                format!(
                    "GET /dashboard/api/info?t=wrongtoken HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut r_bad_tok = String::new();
        c_bad_tok.read_to_string(&mut r_bad_tok).unwrap();
        assert!(r_bad_tok.starts_with("HTTP/1.1 403 Forbidden"));

        // 3. Valid token (origin-form) -> 200 text/html with Chinese dashboard sections & zero secret leakage
        let mut c_html = TcpStream::connect((LOCAL, port)).unwrap();
        c_html
            .write_all(
                format!("GET /dashboard.html?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut r_html = String::new();
        c_html.read_to_string(&mut r_html).unwrap();
        assert!(r_html.starts_with("HTTP/1.1 200 OK"));
        assert!(r_html.contains("Content-Type: text/html; charset=utf-8"));
        assert!(r_html.contains("窗口信息"));
        assert!(r_html.contains("IP 信息"));
        assert!(r_html.contains("指纹信息"));
        assert!(!r_html.contains(secret_pass));

        // 4. Valid token (absolute-form proxy request) on /dashboard/api/info -> 200 JSON, zero password leak
        let mut c_info = TcpStream::connect((LOCAL, port)).unwrap();
        c_info
            .write_all(
                format!(
                    "GET http://127.0.0.1:{port}/dashboard/api/info?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut r_info = String::new();
        c_info.read_to_string(&mut r_info).unwrap();
        assert!(r_info.starts_with("HTTP/1.1 200 OK"));
        assert!(r_info.contains("application/json"));
        assert!(r_info.contains("LB-003"));
        assert!(r_info.contains("东京旗舰店铺"));
        assert!(!r_info.contains(secret_pass));
        assert!(!r_info.contains("alice:"));

        // 5. POST /dashboard/api/probe -> 200 JSON with probe IP
        let mut c_probe = TcpStream::connect((LOCAL, port)).unwrap();
        c_probe
            .write_all(
                format!(
                    "POST /dashboard/api/probe?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut r_probe = String::new();
        c_probe.read_to_string(&mut r_probe).unwrap();
        assert!(r_probe.starts_with("HTTP/1.1 200 OK"));
        assert!(r_probe.contains("203.0.113.88"));
        assert!(!r_probe.contains(secret_pass));

        // 6. Normal external HTTP proxy request still works cleanly!
        let mut c_ext = TcpStream::connect((LOCAL, port)).unwrap();
        c_ext
            .write_all(
                b"GET http://example.test/still-proxied HTTP/1.1\r\nHost: example.test\r\n\r\n",
            )
            .unwrap();
        let mut r_ext = String::new();
        c_ext.read_to_string(&mut r_ext).unwrap();
        assert!(r_ext.ends_with("PROXIED"), "got: {r_ext}");
        http_worker.join().unwrap();

        bridge.shutdown();
    }
}
