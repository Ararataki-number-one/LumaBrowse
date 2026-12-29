//! Opt-in 127.0.0.1 Bearer-authenticated local automation HTTP API with constant-time token check
//! and strict Host / Origin DNS-rebinding guards.
use crate::browser::{
    engines::LaunchMode,
    page_types::{
        ClickArgs, EvalArgs, OpenUrlArgs, ReadDomArgs, RecoverArgs, SnapshotArgs, TypeArgs,
        WaitArgs, WaitIdleArgs,
    },
};
use crate::core::RecoverLock;
use crate::core::vault::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
use zeroize::Zeroizing;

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
        mode: Option<LaunchMode>,
        urls: Option<Vec<String>>,
    },
    SwitchMode {
        id: u32,
        mode: LaunchMode,
    },
    CaptureScreenshot {
        id: u32,
    },
    PageOpenUrl {
        id: u32,
        args: OpenUrlArgs,
    },
    PageReadDom {
        id: u32,
        args: ReadDomArgs,
    },
    AiActivity {
        id: Option<u32>,
    },
    AiQuotaHealth,
    PageSnapshot {
        id: u32,
        args: SnapshotArgs,
    },
    PageWaitIdle {
        id: u32,
        args: WaitIdleArgs,
    },
    PageDiagnostics {
        id: u32,
    },
    PageRecover {
        id: u32,
        args: RecoverArgs,
    },
    PageClick {
        id: u32,
        args: ClickArgs,
    },
    PageType {
        id: u32,
        args: TypeArgs,
    },
    PageWait {
        id: u32,
        args: WaitArgs,
    },
    PageEval {
        id: u32,
        args: EvalArgs,
    },
    AuditProfile {
        id: u32,
    },
    FixProfileAudit {
        id: u32,
    },
    AlignProfileGeo {
        id: u32,
        probe_if_missing: bool,
    },
    ProfileNetworkLogs {
        id: u32,
    },
    MemoryTelemetry,
    MemoryBreakdown,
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
    KernelsHealth,
    KernelsRepair,
    ListHibernated,
    HibernateProfile {
        id: u32,
        reason: String,
    },
    WakeProfile {
        id: u32,
        mode: Option<LaunchMode>,
    },
    ListSnapshots {
        id: u32,
    },
    CreateSnapshot {
        id: u32,
        label: String,
    },
    ListRpaMacros,
    RunRpaMacro {
        macro_id: String,
        profile_ids: Vec<u32>,
        stagger_ms: u64,
    },
    SyncBroadcast {
        profile_ids: Vec<u32>,
        action: Value,
        humanize: bool,
    },
    AuditFleet,
    FixAuditFleet,
    HibernateAll {
        reason: String,
    },
    ScanCaches,
    CleanCaches {
        profile_id: Option<u32>,
    },
    FreezeInactiveTabs {
        id: u32,
        keep_target_id: Option<String>,
    },
    OptimizeMemory {
        profile_id: Option<u32>,
        include_manager: bool,
    },
}

pub type Reply = std::result::Result<Value, (u16, String)>;

pub struct ApiRequest {
    pub action: ApiAction,
    pub reply: SyncSender<Reply>,
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| "Windows 随机数生成失败")?;
    Ok(bytes)
}

pub fn generate_token() -> Result<String> {
    use std::fmt::Write;
    let mut token = String::with_capacity(64);
    for byte in random_bytes::<32>()? {
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

pub fn valid_token(token: &str) -> bool {
    (1..=1024).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

pub fn write_runtime_file(root: &Path, port: u16, token: &str) -> Result<()> {
    if port == 0 || !valid_token(token) {
        return Err("无效的本机控制接口配置".into());
    }
    fs::create_dir_all(root)?;
    let temp = root.join(format!(".control_api.{}.tmp", generate_token()?));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| -> Result<()> {
        #[derive(serde::Serialize)]
        struct RuntimeFile<'a> {
            port: u16,
            token: &'a str,
        }
        serde_json::to_writer(&mut file, &RuntimeFile { port, token })?;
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

struct Token(Mutex<Zeroizing<String>>);
impl Token {
    fn new(value: String) -> Self {
        Self(Mutex::new(Zeroizing::new(value)))
    }
    fn matches(&self, input: &str) -> bool {
        let token = self.0.lock().or_recover();
        let expected = token.as_bytes();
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
    shutdown: Arc<tokio::sync::Notify>,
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
        // Wait for socket readiness rather than polling every 15 ms. Keep the
        // eight-client limit. Only application dispatch needs blocking workers.
        let shutdown = Arc::new(tokio::sync::Notify::new());
        let wake = shutdown.clone();
        let (ready, started) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("control-api".into())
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
                    if ready.send(Ok(())).is_err() {
                        return;
                    }
                    let dispatch = Arc::new(dispatch);
                    let mut tasks = tokio::task::JoinSet::<()>::new();
                    while !stopping.load(Ordering::Acquire) {
                        tokio::select! {
                            _ = wake.notified() => break,
                            _ = tasks.join_next(), if !tasks.is_empty() => {}
                            accepted = listener.accept(), if tasks.len() < 8 => {
                                let Ok((stream, _)) = accepted else {
                                    tokio::time::sleep(Duration::from_millis(50)).await;
                                    continue;
                                };
                                let (key, stop, dispatch) =
                                    (key.clone(), stopping.clone(), dispatch.clone());
                                tasks.spawn(async move {
                                    let _ = serve(stream, port, key, stop, dispatch).await;
                                });
                            }
                        }
                    }
                    drop(listener);
                    tasks.shutdown().await;
                });
            })?;
        started.recv()??;
        Ok(Self {
            port,
            token,
            stop,
            worker: Mutex::new(Some(worker)),
            shutdown,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn set_token(&self, token: String) -> Result<()> {
        let token = Zeroizing::new(token);
        if !valid_token(&token) {
            return Err("无效的本机控制令牌".into());
        }
        *self.token.0.lock().or_recover() = token;
        Ok(())
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        let worker = self.worker.lock().or_recover().take();
        if let Some(worker) = worker {
            self.shutdown.notify_one();
            let _ = worker.join();
        }
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn serve(
    mut socket: tokio::net::TcpStream,
    port: u16,
    key: Arc<Token>,
    stop: Arc<AtomicBool>,
    dispatch: Arc<dyn Fn(ApiRequest) + Send + Sync>,
) -> Result<()> {
    let action = timeout(TIMEOUT, read_action(&mut socket, port, &key))
        .await
        .unwrap_or(Err(408));
    let result = match action {
        Err(code) => Err(code),
        Ok(action) => {
            tokio::task::spawn_blocking(move || {
                if stop.load(Ordering::Acquire) {
                    return Err(503u16);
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
            })
            .await?
        }
    };
    let (status, value) = match result {
        Ok(Ok(value)) => (200, value),
        Ok(Err((code, message))) => (
            code,
            json!({"error": crate::core::validation::activity_text(&message)}),
        ),
        Err(code) => (code, json!({"error": reason(code)})),
    };
    let auth = if status == 401 {
        "WWW-Authenticate: Bearer\r\n"
    } else {
        ""
    };
    let body = value.to_string();
    let headers = format!(
        "HTTP/1.1 {status} {}\r\n{auth}Content-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    timeout(TIMEOUT, async {
        socket.write_all(headers.as_bytes()).await?;
        socket.write_all(body.as_bytes()).await?;
        socket.shutdown().await
    })
    .await??;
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
        423 => "Locked",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    }
}

type Parsed<T> = std::result::Result<T, u16>;

async fn read_action(
    socket: &mut tokio::net::TcpStream,
    port: u16,
    key: &Token,
) -> Parsed<ApiAction> {
    async fn read(socket: &mut tokio::net::TcpStream, buf: &mut [u8]) -> Parsed<usize> {
        match socket.read(buf).await {
            Ok(0) => Err(400),
            Ok(n) => Ok(n),
            Err(_) => Err(408),
        }
    }
    let mut buf = Zeroizing::new([0; HEADER_LIMIT]);
    let mut used = 0;
    let end = loop {
        if used == HEADER_LIMIT {
            return Err(431);
        }
        let from = used.saturating_sub(3);
        used += read(socket, &mut buf[used..]).await?;
        if let Some(i) = buf[from..used].windows(4).position(|w| w == b"\r\n\r\n") {
            break from + i;
        }
    };
    let header = std::str::from_utf8(&buf[..end]).map_err(|_| 400u16)?;
    let mut lines = header.split("\r\n");
    let mut request = lines.next().ok_or(400u16)?.split(' ');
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
    let mut body = Zeroizing::new(Vec::with_capacity(length));
    body.extend_from_slice(&buf[end + 4..used]);
    if body.len() > length {
        return Err(400);
    }
    let mut offset = body.len();
    body.resize(length, 0);
    while offset < length {
        offset += read(socket, &mut body[offset..]).await?;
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

#[derive(Deserialize, Default)]
struct OpenBody {
    #[serde(default)]
    mode: Option<LaunchMode>,
    #[serde(default)]
    urls: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ModeBody {
    mode: LaunchMode,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct OptimizeMemBody {
    #[serde(default)]
    profile_id: Option<u32>,
    #[serde(default)]
    include_manager: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FreezeBody {
    keep_target_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct AlignGeoBody {
    probe_if_missing: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CleanBody {
    profile_id: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct HibernateBody {
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WakeBody {
    #[serde(default)]
    mode: Option<LaunchMode>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SnapshotBody {
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunRpaBody {
    macro_id: String,
    profile_ids: Vec<u32>,
    #[serde(default)]
    stagger_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncBroadcastBody {
    profile_ids: Vec<u32>,
    action: Value,
    #[serde(default)]
    humanize: Option<bool>,
}

fn page_options<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> Parsed<T> {
    if body.is_empty() {
        Ok(T::default())
    } else {
        serde_json::from_slice(body).map_err(|_| 400)
    }
}

fn route(method: &str, path: &str, body: &[u8]) -> Parsed<ApiAction> {
    use ApiAction::*;
    match (method, path) {
        ("GET", "/api/v1/health") => Ok(Health),
        ("GET", "/api/v1/profiles") => Ok(ListProfiles),
        ("GET", "/api/v1/ai-activity") => Ok(AiActivity { id: None }),
        ("GET", "/api/v1/ai-quota/health") => Ok(AiQuotaHealth),
        ("GET", "/api/v1/tabs") | ("GET", "/api/tabs") => Ok(ListRunningTabs),
        ("GET", "/api/v1/telemetry/memory") | ("GET", "/api/telemetry/memory") => {
            Ok(MemoryTelemetry)
        }
        ("GET", "/api/v1/memory/breakdown") => Ok(MemoryBreakdown),
        ("GET", "/api/v1/maintenance/cache-scan") => Ok(ScanCaches),
        ("POST", "/api/v1/maintenance/cache-clean") => {
            let args: CleanBody = page_options(body)?;
            if args.profile_id == Some(0) {
                return Err(400);
            }
            Ok(CleanCaches {
                profile_id: args.profile_id,
            })
        }
        ("POST", "/api/v1/memory/optimize" | "/api/v1/telemetry/memory/optimize") => {
            let parsed: OptimizeMemBody = page_options(body)?;
            Ok(OptimizeMemory {
                profile_id: parsed.profile_id.filter(|&id| id > 0),
                include_manager: parsed.include_manager.unwrap_or(true),
            })
        }
        ("GET", "/api/v1/system/integrity") | ("GET", "/api/system/integrity") => {
            Ok(SystemIntegrity)
        }
        ("GET", "/api/v1/kernels/health") => Ok(KernelsHealth),
        ("POST", "/api/v1/kernels/repair") => Ok(KernelsRepair),
        ("GET", "/api/v1/hibernated") => Ok(ListHibernated),
        ("POST", "/api/v1/hibernated/all") => {
            let parsed: HibernateBody = if body.is_empty() {
                HibernateBody::default()
            } else {
                serde_json::from_slice(body).map_err(|_| 400u16)?
            };
            Ok(HibernateAll {
                reason: parsed.reason.unwrap_or_else(|| "api-all".into()),
            })
        }
        ("GET", "/api/v1/audit/fleet") => Ok(AuditFleet),
        ("POST", "/api/v1/audit/fix-all") => Ok(FixAuditFleet),
        ("GET", "/api/v1/rpa/macros") => Ok(ListRpaMacros),
        ("POST", "/api/v1/rpa/run") => {
            let parsed: RunRpaBody = serde_json::from_slice(body).map_err(|_| 400u16)?;
            Ok(RunRpaMacro {
                macro_id: parsed.macro_id,
                profile_ids: parsed.profile_ids,
                stagger_ms: parsed.stagger_ms.unwrap_or(200),
            })
        }
        ("POST", "/api/v1/sync-broadcast") => {
            let parsed: SyncBroadcastBody = serde_json::from_slice(body).map_err(|_| 400u16)?;
            Ok(SyncBroadcast {
                profile_ids: parsed.profile_ids,
                action: parsed.action,
                humanize: parsed.humanize.unwrap_or(true),
            })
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
                ("POST", "tabs/freeze-inactive") => {
                    let args: FreezeBody = page_options(body)?;
                    Ok(FreezeInactiveTabs {
                        id,
                        keep_target_id: args.keep_target_id,
                    })
                }
                ("POST", "open") => {
                    let parsed = if body.is_empty() {
                        OpenBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(OpenProfile {
                        id,
                        mode: parsed.mode,
                        urls: parsed.urls,
                    })
                }
                ("POST", "mode") => {
                    let ModeBody { mode } = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(SwitchMode { id, mode })
                }
                ("GET", "screenshot") => Ok(CaptureScreenshot { id }),
                ("POST", "page/open-url") => {
                    let args: OpenUrlArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageOpenUrl { id, args })
                }
                ("POST", "page/read-dom") => {
                    let args: ReadDomArgs = if body.is_empty() {
                        ReadDomArgs::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(PageReadDom { id, args })
                }
                ("GET", "ai-activity") => Ok(AiActivity { id: Some(id) }),
                ("GET", "page/diagnostics") => Ok(PageDiagnostics { id }),
                ("POST", "page/snapshot") => Ok(PageSnapshot {
                    id,
                    args: page_options(body)?,
                }),
                ("POST", "page/wait-idle") => Ok(PageWaitIdle {
                    id,
                    args: page_options(body)?,
                }),
                ("POST", "page/recover") => Ok(PageRecover {
                    id,
                    args: page_options(body)?,
                }),
                ("POST", "page/click") => {
                    let args: ClickArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageClick { id, args })
                }
                ("POST", "page/type") => {
                    let args: TypeArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageType { id, args })
                }
                ("POST", "page/wait") => {
                    let args: WaitArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageWait { id, args })
                }
                ("POST", "page/eval") => {
                    let args: EvalArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageEval { id, args })
                }
                ("GET", "audit") => Ok(AuditProfile { id }),
                ("POST", "align-geo") => {
                    let args: AlignGeoBody = page_options(body)?;
                    Ok(AlignProfileGeo {
                        id,
                        probe_if_missing: args.probe_if_missing,
                    })
                }
                ("POST", "audit/fix") => Ok(FixProfileAudit { id }),
                ("GET", "network-logs") => Ok(ProfileNetworkLogs { id }),
                ("POST", "close") => Ok(CloseProfile { id }),
                ("POST", "clone") => Ok(CloneProfile { id }),
                ("GET", "cdp") => Ok(GetCdp { id }),
                ("POST", "hot-swap-proxy") => {
                    let Swap { proxy } = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(HotSwapProxy { id, proxy })
                }
                ("POST", "hibernate") => {
                    let parsed: HibernateBody = if body.is_empty() {
                        HibernateBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(HibernateProfile {
                        id,
                        reason: parsed.reason.unwrap_or_else(|| "api".into()),
                    })
                }
                ("POST", "wake") => {
                    let parsed: WakeBody = if body.is_empty() {
                        WakeBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(WakeProfile {
                        id,
                        mode: parsed.mode,
                    })
                }
                ("GET", "snapshots") => Ok(ListSnapshots { id }),
                ("POST", "snapshots") => {
                    let parsed: SnapshotBody = if body.is_empty() {
                        SnapshotBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(CreateSnapshot {
                        id,
                        label: parsed.label.unwrap_or_default(),
                    })
                }
                (
                    _,
                    "open" | "mode" | "screenshot" | "page/open-url" | "page/read-dom"
                    | "page/click" | "page/type" | "page/wait" | "page/eval" | "audit"
                    | "audit/fix" | "align-geo" | "network-logs" | "close" | "clone" | "cdp"
                    | "hot-swap-proxy" | "hibernate" | "wake" | "snapshots",
                ) => Err(405),
                _ => Err(404),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };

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
    fn control_errors_redact_sensitive_fields_and_reject_duplicate_headers() {
        let server = ControlServer::start(0, "token".into(), |req| {
            let _ = req.reply.send(Err((409, "api_key=private".into())));
        })
        .unwrap();
        let head = "Host: localhost\r\nAuthorization: Bearer token\r\n";
        let (status, error) = req(server.port(), "GET /api/v1/health", head, "");
        assert_eq!(status, 409);
        assert!(!error.to_string().contains("private"));
        for (extra, status) in [
            ("Host: localhost", 403),
            ("Authorization: Bearer token", 401),
            ("Content-Length: 0", 400),
            ("Transfer-Encoding: chunked", 400),
        ] {
            assert_eq!(
                req(
                    server.port(),
                    "GET /api/v1/health",
                    &format!("{head}{extra}\r\n"),
                    ""
                )
                .0,
                status
            );
        }
    }

    #[test]
    fn align_geo_requires_explicit_boolean_to_probe() {
        use ApiAction::AlignProfileGeo;
        let path = "/api/v1/profiles/42/align-geo";
        for body in [b"".as_slice(), b"{}", br#"{"probeIfMissing":false}"#] {
            assert!(matches!(
                route("POST", path, body),
                Ok(AlignProfileGeo {
                    id: 42,
                    probe_if_missing: false
                })
            ));
        }
        assert!(matches!(
            route("POST", path, br#"{"probeIfMissing":true}"#),
            Ok(AlignProfileGeo {
                id: 42,
                probe_if_missing: true
            })
        ));
        for bad in [
            br#"{"probeIfMissing":"true"}"#.as_slice(),
            br#"{"profileId":42}"#,
            b"null",
            br#"{"probeIfMissing":null}"#,
        ] {
            assert!(matches!(route("POST", path, bad), Err(400)));
        }
        assert!(matches!(route("GET", path, b""), Err(405)));
    }

    #[test]
    fn maintenance_routes_keep_the_requested_scope() {
        use ApiAction::*;
        assert!(matches!(
            route("GET", "/api/v1/memory/breakdown", b""),
            Ok(MemoryBreakdown)
        ));
        assert!(route("POST", "/api/v1/memory/breakdown", b"{}").is_err());
        let cache = "/api/v1/maintenance/cache-clean";
        let freeze = "/api/v1/profiles/42/tabs/freeze-inactive";
        assert!(matches!(
            route("POST", cache, br#"{"profileId":7}"#),
            Ok(CleanCaches {
                profile_id: Some(7)
            })
        ));
        for bad in [
            br#"{"id":7}"#.as_slice(),
            br#"{"profileId":0}"#,
            br#"{"profileId":"7"}"#,
        ] {
            assert!(matches!(route("POST", cache, bad), Err(400)));
        }
        assert!(matches!(route("GET", cache, b""), Err(404)));
        assert!(
            matches!(route("POST",freeze,br#"{"keepTargetId":"primary"}"#), Ok(FreezeInactiveTabs {id:42,keep_target_id:Some(id)}) if id=="primary")
        );
        assert!(matches!(
            route("POST", freeze, b""),
            Ok(FreezeInactiveTabs {
                id: 42,
                keep_target_id: None
            })
        ));
        for path in [
            "/api/v1/memory/optimize",
            "/api/v1/telemetry/memory/optimize",
        ] {
            assert!(matches!(
                route("POST", path, br#"{"profileId":42,"includeManager":false}"#),
                Ok(OptimizeMemory {
                    profile_id: Some(42),
                    include_manager: false
                })
            ));
        }
    }

    #[test]
    fn shutdown_wakes_idle_and_saturated_listener() {
        for count in [0, 8] {
            let server = ControlServer::start(0, "tok1".into(), |_| {}).unwrap();
            let clients: Vec<_> = (0..count)
                .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap())
                .collect();
            let started = Instant::now();
            server.shutdown();
            assert!(started.elapsed() < Duration::from_secs(3));
            drop(clients);
        }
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
        srv.set_token("tok2".into()).unwrap();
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
