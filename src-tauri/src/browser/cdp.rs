//! Pure-Rust loopback RFC 6455 Chrome DevTools Protocol client:
//! - Persistent browser session with document-start profile policy + Emulation overrides
//! - Live page tab discovery, remote tab create / activate / close
//! - Live cookie inspection, import, and clearing
pub(crate) mod idle;
mod startup;
use crate::automation::control_api::random_bytes;
use crate::browser::{cookies::CookieItem, fingerprint_script};
use crate::core::model::Profile;
use crate::core::vault::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::{Duration, Instant},
};

const MAX_MESSAGE: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);
const LIFECYCLE_METHOD: &str = "Page.setWebLifecycleState";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpTarget {
    pub id: String,
    pub title: String,
    pub url: String,
    pub ws_url: String,
}

fn connect_with_timeout(port: u16, timeout: Duration) -> Result<BufReader<TcpStream>> {
    let s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), timeout)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    s.set_nodelay(true)?;
    Ok(BufReader::new(s))
}

fn headers(reader: &mut impl BufRead, status: &str) -> Result<Vec<(String, String)>> {
    let mut limited = reader.take(16 * 1024);
    let mut line = String::new();
    limited.read_line(&mut line)?;
    if line.split_whitespace().nth(1) != Some(status) {
        return Err("CDP HTTP 响应状态异常".into());
    }
    let mut fields = Vec::new();
    loop {
        line.clear();
        limited.read_line(&mut line)?;
        if line == "\r\n" {
            break;
        }
        let (name, value) = line
            .strip_suffix("\r\n")
            .and_then(|s| s.split_once(':'))
            .ok_or("CDP 响应头无效")?;
        fields.push((name.to_ascii_lowercase(), value.trim().to_owned()));
    }
    Ok(fields)
}

fn discover_with_timeout(port: u16, path: &str, timeout: Duration) -> Result<Value> {
    let mut s = connect_with_timeout(port, timeout)?;
    write!(
        s.get_mut(),
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let fields = headers(&mut s, "200")?;
    let mut data = Vec::new();
    if let Some((_, length)) = fields.iter().find(|(name, _)| name == "content-length") {
        let n = length.parse::<usize>()?;
        if n > MAX_MESSAGE {
            return Err("CDP 响应过大".into());
        }
        data.resize(n, 0);
        s.read_exact(&mut data)?;
    } else {
        s.take(MAX_MESSAGE as u64 + 1).read_to_end(&mut data)?;
        if data.len() > MAX_MESSAGE {
            return Err("CDP 响应过大".into());
        }
    }
    Ok(serde_json::from_slice(&data)?)
}

fn endpoint(url: &str) -> Result<(u16, &str)> {
    let err = "CDP 仅允许本机 WebSocket 地址";
    let (authority, path) = url
        .strip_prefix("ws://")
        .and_then(|s| s.split_once('/'))
        .ok_or(err)?;
    let (host, port) = authority.split_once(':').ok_or(err)?;
    if !matches!(host, "127.0.0.1" | "localhost")
        || !port.bytes().all(|b| b.is_ascii_digit())
        || !path.bytes().all(|b| b.is_ascii_graphic())
        || path.contains(['#', '\\'])
    {
        return Err(err.into());
    }
    let port = port.parse::<u16>()?;
    if port == 0 {
        return Err(err.into());
    }
    Ok((port, path))
}

pub fn is_user_visible_tab_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    !u.starts_with("devtools://") && !u.starts_with("chrome-extension://")
}

// Hold a global permit in the blocking closure, including after an RPC
// timeout. No timed-out caller can oversubscribe the blocking pool.
pub(crate) async fn bounded_tabs(
    port: u16,
    per_target: Duration,
    deadline: tokio::time::Instant,
) -> Option<Vec<CdpTarget>> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    if tokio::time::Instant::now() >= deadline {
        return None;
    }
    tokio::time::timeout_at(deadline, async {
        let permit = SLOTS.acquire().await.ok()?;
        let remaining = deadline.checked_duration_since(tokio::time::Instant::now())?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            list_page_targets_with_timeout(port, per_target.min(remaining)).ok()
        })
        .await
        .ok()
        .flatten()
    })
    .await
    .ok()
    .flatten()
}

pub fn list_page_targets_with_timeout(port: u16, timeout: Duration) -> Result<Vec<CdpTarget>> {
    let data = discover_with_timeout(port, "/json/list", timeout)?;
    Ok(data
        .as_array()
        .ok_or("无效的 CDP 页面列表")?
        .iter()
        .filter(|v| v["type"] == "page")
        .filter_map(|v| {
            let ws_url = v["webSocketDebuggerUrl"].as_str()?;
            endpoint(ws_url).ok()?;
            Some(CdpTarget {
                id: v["id"].as_str()?.into(),
                title: v["title"].as_str().unwrap_or_default().into(),
                url: v["url"].as_str().unwrap_or_default().into(),
                ws_url: ws_url.into(),
            })
        })
        .collect())
}

pub fn list_page_targets(port: u16) -> Result<Vec<CdpTarget>> {
    list_page_targets_with_timeout(port, TIMEOUT)
}

pub fn browser_ws_url_with_timeout(port: u16, timeout: Duration) -> Result<String> {
    let data = discover_with_timeout(port, "/json/version", timeout)?;
    let url = data["webSocketDebuggerUrl"]
        .as_str()
        .ok_or("缺少 CDP 调试地址")?;
    endpoint(url)?;
    Ok(url.into())
}

pub fn browser_ws_url(port: u16) -> Result<String> {
    browser_ws_url_with_timeout(port, TIMEOUT)
}

fn accept_key(key: &str) -> String {
    let mut bytes = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").into_bytes();
    let bits = (bytes.len() as u64) * 8;
    bytes.push(0x80);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend(bits.to_be_bytes());
    let mut h = [
        0x67452301u32,
        0xefcdab89,
        0x98badcfe,
        0x10325476,
        0xc3d2e1f0,
    ];
    for chunk in bytes.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (dst, word) in w.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *dst = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.into_iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a827999),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            [a, b, c, d, e] = [next, a, b.rotate_left(30), c, d];
        }
        for (state, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *state = state.wrapping_add(v);
        }
    }
    STANDARD.encode(h.map(u32::to_be_bytes).as_flattened())
}

fn frame(op: u8, data: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut buf = Vec::with_capacity(data.len() + 14);
    buf.push(0x80 | op);
    let flag = if mask.is_some() { 128 } else { 0 };
    match data.len() {
        n @ 0..=125 => buf.push(flag | n as u8),
        n @ 126..=65535 => {
            buf.push(flag | 126);
            buf.extend((n as u16).to_be_bytes());
        }
        n => {
            buf.push(flag | 127);
            buf.extend((n as u64).to_be_bytes());
        }
    }
    if let Some(key) = mask {
        buf.extend(key);
        buf.extend(data.iter().enumerate().map(|(i, b)| b ^ key[i % 4]));
    } else {
        buf.extend(data);
    }
    buf
}

fn read_frame(reader: &mut impl Read, masked: bool) -> Result<(bool, u8, Vec<u8>)> {
    let mut head = [0; 2];
    reader.read_exact(&mut head)?;
    let fin = head[0] & 128 != 0;
    let op = head[0] & 15;
    let err = "无效 WebSocket 帧";
    if head[0] & 0x70 != 0 || (head[1] & 128 != 0) != masked {
        return Err(err.into());
    }
    let len = match head[1] & 127 {
        126 => {
            reader.read_exact(&mut head)?;
            let n = u16::from_be_bytes(head);
            if n < 126 {
                return Err(err.into());
            }
            u64::from(n)
        }
        127 => {
            let mut size = [0; 8];
            reader.read_exact(&mut size)?;
            let n = u64::from_be_bytes(size);
            if n <= 65535 {
                return Err(err.into());
            }
            n
        }
        n => u64::from(n),
    };
    if len > MAX_MESSAGE as u64 || (op >= 8 && (!fin || len > 125)) || (op == 8 && len == 1) {
        return Err(err.into());
    }
    let mut key = [0; 4];
    if masked {
        reader.read_exact(&mut key)?;
    }
    let mut data = vec![0; len as usize];
    reader.read_exact(&mut data)?;
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= key[i % 4];
        }
    }
    Ok((fin, op, data))
}

pub(crate) struct Client {
    socket: BufReader<TcpStream>,
    id: u32,
}

impl Client {
    pub(crate) fn open(url: &str) -> Result<Self> {
        Self::open_with_timeout(url, TIMEOUT)
    }

    pub(crate) fn open_with_timeout(url: &str, timeout: Duration) -> Result<Self> {
        let (port, path) = endpoint(url)?;
        let mut socket = connect_with_timeout(port, timeout.min(TIMEOUT))?;
        let key = STANDARD.encode(random_bytes::<16>()?);
        write!(
            socket.get_mut(),
            "GET /{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )?;
        let fields = headers(&mut socket, "101")?;
        let has = |name: &str, want: &str| {
            fields.iter().any(|(k, v)| {
                k == name && v.split(',').any(|s| s.trim().eq_ignore_ascii_case(want))
            })
        };
        let mut accepts = fields.iter().filter(|(k, _)| k == "sec-websocket-accept");
        if !has("upgrade", "websocket")
            || !has("connection", "upgrade")
            || !accepts.next().is_some_and(|(_, v)| *v == accept_key(&key))
            || accepts.next().is_some()
        {
            return Err("WebSocket 握手失败".into());
        }
        Ok(Self { socket, id: 0 })
    }

    fn send(&mut self, op: u8, data: &[u8]) -> Result<()> {
        if data.len() > MAX_MESSAGE {
            return Err("CDP 请求过大".into());
        }
        self.socket
            .get_mut()
            .write_all(&frame(op, data, Some(random_bytes()?)))?;
        Ok(())
    }

    pub(crate) fn message(&mut self, deadline: Instant) -> Result<Value> {
        let mut data = Vec::new();
        let mut fragmented = false;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or("CDP 超时")?;
            self.socket.get_ref().set_read_timeout(Some(remaining))?;
            let (fin, op, part) = read_frame(&mut self.socket, false)?;
            match op {
                1 if !fragmented => {}
                0 if fragmented => {}
                8 => {
                    self.send(8, &part)?;
                    return Err("CDP 已关闭".into());
                }
                9 => {
                    self.send(10, &part)?;
                    continue;
                }
                10 => continue,
                _ => return Err("WebSocket 消息类型无效".into()),
            }
            if data.len() + part.len() > MAX_MESSAGE {
                return Err("CDP 消息过大".into());
            }
            data.extend(part);
            if fin {
                return Ok(serde_json::from_slice(&data)?);
            }
            fragmented = true;
        }
    }

    pub(crate) fn poll_message(&mut self, wait: Duration) -> Result<Option<Value>> {
        self.socket.get_ref().set_read_timeout(Some(wait))?;
        match self.socket.fill_buf() {
            Ok([]) => Err("CDP 已关闭".into()),
            Ok(_) => self.message(Instant::now() + TIMEOUT).map(Some),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.call_with_timeout(method, params, TIMEOUT)
    }

    pub(crate) fn call_with_timeout(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        self.send_command(None, method, params)?;
        let mut reply = self.receive_reply(timeout)?;
        if reply.get("error").is_some() || !reply["result"].is_object() {
            return Err(format!("CDP {method} 执行失败").into());
        }
        Ok(reply["result"].take())
    }

    fn receive_reply(&mut self, timeout: Duration) -> Result<Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let reply = self.message(deadline)?;
            if reply["id"] == self.id {
                return Ok(reply);
            }
        }
    }

    pub(crate) fn send_command(
        &mut self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<()> {
        self.id += 1;
        let payload = if let Some(sid) = session_id {
            json!({"id":self.id,"sessionId":sid,"method":method,"params":params})
        } else {
            json!({"id":self.id,"method":method,"params":params})
        };
        self.send(1, &serde_json::to_vec(&payload)?)
    }
}

fn apply_session_overrides(
    client: &mut Client,
    session_id: &str,
    profile: &Profile,
    script: &str,
    is_fingerprint_patched: bool,
    existing_blank: bool,
) -> Result<Option<u32>> {
    let sid = Some(session_id);
    client.send_command(sid, "Page.enable", json!({}))?;
    let fp = &profile.config.fingerprint;
    if !fp.enabled {
        return Ok(None);
    }
    // Track A: True C++ Fingerprint-Chromium handles Canvas/WebGL/Audio/Fonts/ClientRects/Navigator/Timezone/Lang
    // natively in Blink/Skia. NEVER inject privacy.js prototype overwrites or conflicting Emulation overrides!
    if is_fingerprint_patched {
        if fp.emulates_location() && !profile.config.restricted {
            client.send_command(
                sid,
                "Emulation.setGeolocationOverride",
                fingerprint_script::coordinates(fp),
            )?;
        }
        return Ok(None);
    }
    client.send_command(
        sid,
        "Emulation.setUserAgentOverride",
        fingerprint_script::user_agent_override(fp),
    )?;
    if fp.timezone_mode != "system" && !fp.timezone.is_empty() {
        client.send_command(
            sid,
            "Emulation.setTimezoneOverride",
            json!({"timezoneId":fp.timezone}),
        )?;
    }
    if fp.language_mode != "system"
        && let Some(lang) = fp.languages.first()
    {
        client.send_command(sid, "Emulation.setLocaleOverride", json!({"locale":lang}))?;
    }
    if fp.emulates_location() && !profile.config.restricted {
        client.send_command(
            sid,
            "Emulation.setGeolocationOverride",
            fingerprint_script::coordinates(fp),
        )?;
    }
    if fp.screen_mode == "custom" {
        client.send_command(
            sid,
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width":if fp.mobile() { fp.screen_width } else { 0 },
                "height":if fp.mobile() { fp.screen_height } else { 0 },
                "screenWidth":fp.screen_width,"screenHeight":fp.screen_height,
                "deviceScaleFactor":fp.device_pixel_ratio,
                "mobile":fp.mobile()
            }),
        )?;
    }
    if fp.mobile() {
        client.send_command(
            sid,
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":true,"maxTouchPoints":5}),
        )?;
    }
    if script.is_empty() {
        return Ok(None);
    }
    // Dedicated workers and out-of-process frames are children of the page.
    attach_children(client, session_id)?;
    // Only an already loaded blank tab has missed its document-start event.
    client.send_command(
        sid,
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":script, "runImmediately":existing_blank}),
    )?;
    Ok(Some(client.id))
}

struct PendingDocument<'a> {
    session: String,
    destination: Option<&'a String>,
    waiting: bool,
}

fn attach_children(client: &mut Client, session_id: &str) -> Result<()> {
    client.send_command(
        Some(session_id),
        "Target.setAutoAttach",
        json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,
            "filter":[{"type":"worker"},{"type":"iframe"}]}),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_fingerprint_session(
    port: u16,
    profile: &Profile,
    script: &str,
    is_fingerprint_patched: bool,
    deferred_urls: &[String],
    verify_http: bool,
    on_startup: impl FnOnce(bool),
    mut alive: impl FnMut() -> bool,
    mut on_tabs: impl FnMut(Vec<CdpTarget>),
) -> Result<()> {
    let mut delivery = startup::Delivery::new(deferred_urls, on_startup);
    let ws = browser_ws_url(port)?;
    let mut client = Client::open(&ws)?;
    let inject = !script.is_empty() && !is_fingerprint_patched;
    let worker = inject.then(|| fingerprint_script::worker_script(&profile.config.fingerprint));
    // A network URL passed directly to Target.createTarget can dispatch HTTP
    // before auto-attach. Allocate blank tabs before subscribing to events
    // (Client::call consumes messages), and match destinations by target ID.
    let mut startup = deferred_urls.first();
    let mut background = HashMap::new();
    for url in deferred_urls.iter().skip(1) {
        let id = create_blank_target(&mut client, true)?;
        background.insert(id, url);
    }
    let mut filter = vec![json!({"type":"page"})];
    if inject {
        filter.push(json!({"type":"shared_worker"}));
    }
    client.send_command(
        None,
        "Target.setAutoAttach",
        json!({"autoAttach":true,"waitForDebuggerOnStart":inject,"flatten":true,"filter":filter}),
    )?;
    client.send_command(None, "Target.setDiscoverTargets", json!({"discover": true}))?;
    let mut pages = HashSet::<String>::new();
    let mut monitored = HashSet::<String>::new();
    let mut pending = HashMap::<u32, PendingDocument>::new();
    let mut last_sig = Vec::new();
    let mut last_poll = Instant::now();
    let mut emit_if_changed = |force: bool| {
        if let Ok(targets) = list_page_targets(port) {
            let mut sig: Vec<_> = targets
                .iter()
                .map(|t| (t.id.clone(), t.url.clone(), t.title.clone()))
                .collect();
            sig.sort();
            if force || sig != last_sig {
                last_sig = sig;
                on_tabs(targets);
            }
        }
    };
    while alive() {
        delivery.expire();
        if !delivery.active() {
            for sid in monitored.drain() {
                client.send_command(Some(&sid), "Network.disable", json!({}))?;
            }
        }
        if last_poll.elapsed() >= Duration::from_millis(1000) {
            last_poll = Instant::now();
            emit_if_changed(false);
        }
        client
            .socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(250)))?;
        match client.socket.fill_buf() {
            Ok([]) => break,
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        let msg = client.message(Instant::now() + TIMEOUT)?;
        // CDP dispatches navigation and script registration asynchronously. Wait
        // for the matching registration acknowledgement without consuming another
        // tab's attach events. Never dispatch a startup URL on registration failure.
        let reply_id = msg["id"].as_u64().and_then(|n| u32::try_from(n).ok());
        if reply_id.is_some_and(|id| delivery.reply(id, &msg)) {
            continue;
        }
        if let Some(document) = reply_id.and_then(|id| pending.remove(&id)) {
            let sid = Some(document.session.as_str());
            if document.waiting {
                client.send_command(sid, "Runtime.runIfWaitingForDebugger", json!({}))?;
            }
            if let Some(url) = document.destination {
                if !msg["result"]["identifier"].is_string() {
                    delivery.failed();
                } else if url == "about:blank" {
                    delivery.confirmed();
                } else {
                    let check = verify_http && delivery.active();
                    if check {
                        client.send_command(
                            sid,
                            "Network.enable",
                            json!({"maxTotalBufferSize":0, "maxResourceBufferSize":0}),
                        )?;
                        monitored.insert(document.session.clone());
                    }
                    client.send_command(sid, "Page.navigate", json!({"url":url}))?;
                    delivery.sent(client.id, sid.filter(|_| check));
                }
            }
            continue;
        }
        match msg["method"].as_str() {
            Some("Network.responseReceived") => delivery.response(&msg),
            Some("Target.attachedToTarget") => {
                let Some(sid) = msg["params"]["sessionId"].as_str() else {
                    continue;
                };
                let target = &msg["params"]["targetInfo"];
                let kind = target["type"].as_str().unwrap_or_default();
                let blank = kind == "page" && target["url"] == "about:blank";
                let destination = if blank {
                    let id = target["targetId"].as_str().unwrap_or_default();
                    background.remove(id).or_else(|| startup.take())
                } else {
                    None
                };
                let waiting = msg["params"]["waitingForDebugger"] == true;
                let mut registration = None;
                match kind {
                    "page" | "iframe" => {
                        registration = apply_session_overrides(
                            &mut client,
                            sid,
                            profile,
                            script,
                            is_fingerprint_patched,
                            blank && destination.is_none_or(|url| url == "about:blank"),
                        )?;
                    }
                    "worker" | "shared_worker" => {
                        if let Some(source) = &worker {
                            attach_children(&mut client, sid)?;
                            client.send_command(
                                Some(sid),
                                "Runtime.evaluate",
                                json!({"expression":source}),
                            )?;
                        }
                    }
                    _ => {}
                }
                if let Some(id) = registration {
                    pending.insert(
                        id,
                        PendingDocument {
                            session: sid.to_owned(),
                            destination,
                            waiting,
                        },
                    );
                } else if waiting {
                    client.send_command(Some(sid), "Runtime.runIfWaitingForDebugger", json!({}))?;
                }
                if kind == "page" && pages.insert(sid.to_owned()) {
                    emit_if_changed(false);
                }
            }
            Some("Target.detachedFromTarget") => {
                if let Some(sid) = msg["params"]["sessionId"].as_str() {
                    pending.retain(|_, document| document.session != sid);
                    if pages.remove(sid) {
                        emit_if_changed(false);
                    }
                }
            }
            Some("Target.targetInfoChanged") if msg["params"]["targetInfo"]["type"] == "page" => {
                emit_if_changed(false);
            }
            _ => {}
        }
    }
    Ok(())
}

fn page_client(port: u16) -> Result<Client> {
    let pages = list_page_targets(port)?;
    Client::open(&pages.first().ok_or("没有可用的 CDP 页面")?.ws_url)
}

fn browser_client(port: u16) -> Result<Client> {
    browser_ws_url(port)
        .and_then(|url| Client::open(&url))
        .or_else(|_| page_client(port))
}

fn create_blank_target(client: &mut Client, background: bool) -> Result<String> {
    let reply = client.call(
        "Target.createTarget",
        json!({"url":"about:blank", "background":background}),
    )?;
    Ok(reply["targetId"]
        .as_str()
        .ok_or("创建标签页失败")?
        .to_owned())
}

pub fn create_tab(port: u16, url: &str) -> Result<CdpTarget> {
    // A separate navigation observes the auto-attach barrier on the new page.
    let id = create_blank_target(&mut browser_client(port)?, false)?;
    let mut tab = list_page_targets(port)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or("新标签页已关闭")?;
    if url != "about:blank" {
        let mut page = Client::open(&tab.ws_url)?;
        let result = page.call("Page.navigate", json!({"url":url}))?;
        if !startup::accepted(&json!({"result":result})) {
            return Err("新标签页导航失败".into());
        }
        tab.url = url.to_owned();
    }
    Ok(tab)
}

pub fn activate_tab(port: u16, target_id: &str) -> Result<()> {
    browser_client(port)?.call("Target.activateTarget", json!({"targetId": target_id}))?;
    Ok(())
}

pub fn close_tab(port: u16, target_id: &str) -> Result<()> {
    browser_client(port)?.call("Target.closeTarget", json!({"targetId": target_id}))?;
    Ok(())
}

pub fn close_browser(port: u16) -> Result<()> {
    browser_client(port)?.call("Browser.close", json!({}))?;
    Ok(())
}

pub fn get_cookies(port: u16) -> Result<Vec<CookieItem>> {
    let mut client = browser_client(port)?;
    let mut reply = client
        .call("Storage.getCookies", json!({}))
        .or_else(|_| client.call("Network.getAllCookies", json!({})))
        .or_else(|_| page_client(port)?.call("Network.getAllCookies", json!({})))?;
    let mut items: Vec<CookieItem> = serde_json::from_value(reply["cookies"].take())?;
    for item in &mut items {
        item.expires = item.expires.filter(|v| *v > 0.);
        item.same_site = match item.same_site.as_str() {
            "Strict" => "strict",
            "None" => "none",
            _ => "lax",
        }
        .into();
    }
    Ok(items)
}

pub fn set_cookies(port: u16, items: &[CookieItem]) -> Result<usize> {
    let mut cookies = Vec::with_capacity(items.len());
    for mut item in items.iter().cloned() {
        item.normalize()?;
        let same_site = match item.same_site.as_str() {
            "none" => "None",
            "strict" => "Strict",
            _ => "Lax",
        };
        let mut param = json!({
            "name": item.name,
            "value": item.value,
            "path": item.path,
            "httpOnly": item.http_only,
            "secure": item.secure,
            "sameSite": same_site
        });
        if item.domain.starts_with('.') {
            param["domain"] = json!(item.domain);
        } else {
            let scheme = if item.secure { "https" } else { "http" };
            param["url"] = json!(format!("{scheme}://{}/", item.domain));
        }
        if let Some(expires) = item.expires {
            param["expires"] = json!(expires);
        }
        cookies.push(param);
    }
    let reply = browser_client(port)?.call("Storage.setCookies", json!({"cookies": cookies}))?;
    if !reply.is_object() || reply["success"] == false {
        return Err("CDP 未确认 Cookie 写入".into());
    }
    Ok(items.len())
}

pub fn clear_cookies(port: u16) -> Result<()> {
    browser_client(port)?.call("Storage.clearCookies", json!({}))?;
    Ok(())
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreezeTabsReport {
    // Only AppState knows which profile owns the loopback port.
    pub profile_id: u32,
    pub total_tabs: usize,
    pub kept_target_id: Option<String>,
    pub frozen_count: usize,
    pub skipped_count: usize,
}

fn can_freeze(target: &CdpTarget) -> bool {
    is_user_visible_tab_url(&target.url)
        && !target
            .url
            .trim()
            .to_ascii_lowercase()
            .starts_with("chrome://")
        && !super::dashboard_url::is_dashboard_url(&target.url)
}

fn freeze_targets(
    targets: &[CdpTarget],
    requested: Option<&str>,
    mut freeze: impl FnMut(&CdpTarget) -> Result<()>,
) -> FreezeTabsReport {
    let pages = targets.iter().filter(|t| can_freeze(t));
    let kept = pages
        .clone()
        .find(|t| Some(t.id.as_str()) == requested)
        .or_else(|| pages.clone().next());
    let mut report = FreezeTabsReport {
        total_tabs: targets.len(),
        kept_target_id: kept.map(|t| t.id.clone()),
        ..Default::default()
    };
    for page in pages {
        if Some(&page.id) == report.kept_target_id.as_ref() {
            continue;
        }
        // Targets may close or reject the experimental method independently.
        if freeze(page).is_ok() {
            report.frozen_count += 1;
        }
    }
    report.skipped_count = targets.len() - report.frozen_count;
    report
}

pub fn freeze_inactive_tabs(port: u16, keep_target_id: Option<&str>) -> Result<FreezeTabsReport> {
    let timeout = Duration::from_millis(1200);
    let targets = list_page_targets_with_timeout(port, timeout)?;
    Ok(freeze_targets(&targets, keep_target_id, |target| {
        if endpoint(&target.ws_url)?.0 != port {
            return Err("CDP 页面端口不匹配".into());
        }
        let mut client = Client::open_with_timeout(&target.ws_url, timeout)?;
        client.call_with_timeout("Page.enable", json!({}), timeout)?;
        client.call_with_timeout(LIFECYCLE_METHOD, json!({"state":"frozen"}), timeout)?;
        Ok(())
    }))
}

/// Forces immediate V8 GC + Blink Oilpan + PartitionAlloc + image cache eviction across all
/// live page targets on a running Chromium browser without closing tabs or dropping logins.
pub fn purge_browser_memory(port: u16, keep_target_id: Option<&str>) -> Result<usize> {
    let targets = list_page_targets_with_timeout(port, Duration::from_millis(1200))?;
    let mut purged = 0usize;
    for target in targets.into_iter().take(24) {
        if target.ws_url.is_empty() || keep_target_id == Some(&target.id) {
            continue;
        }
        if let Ok(mut client) = Client::open(&target.ws_url) {
            let ok_mem = client
                .call("Memory.forciblyPurgeJavaScriptMemory", json!({}))
                .is_ok();
            let ok_gc = client
                .call("HeapProfiler.collectGarbage", json!({}))
                .is_ok();
            if ok_mem || ok_gc {
                purged += 1;
            }
        }
    }
    Ok(purged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freeze_respects_primary_internal_and_closed_pages() {
        let pages = [
            "chrome://settings",
            "http://127.0.0.1:12/dashboard.html",
            "devtools://x",
            "chrome-extension://id/bg",
            "https://a.test",
            "https://b.test",
            "https://closed.test",
        ]
        .map(|url| CdpTarget {
            id: url.into(),
            url: url.into(),
            title: String::new(),
            ws_url: String::new(),
        });
        for (requested, kept, frozen) in [
            (Some("https://b.test"), "https://b.test", "https://a.test"),
            (Some("stale"), "https://a.test", "https://b.test"),
            (None, "https://a.test", "https://b.test"),
        ] {
            let mut calls = vec![];
            let report = freeze_targets(&pages, requested, |t| {
                calls.push(t.id.clone());
                if t.id.contains("closed") {
                    return Err("closed".into());
                }
                Ok(())
            });
            assert_eq!(calls, [frozen, "https://closed.test"]);
            assert_eq!(report.kept_target_id.as_deref(), Some(kept));
            assert_eq!(
                (report.total_tabs, report.frozen_count, report.skipped_count),
                (7, 1, 6)
            );
        }
        assert!(
            freeze_targets(&pages[..4], None, |_| panic!())
                .kept_target_id
                .is_none()
        );
        assert_eq!(
            freeze_targets(&pages[..5], None, |_| panic!()).frozen_count,
            0
        );
    }

    #[tokio::test]
    async fn stalled_fanout_has_one_deadline() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        for n in [10, 100] {
            let start = Instant::now();
            let deadline = tokio::time::Instant::now() + Duration::from_millis(1800);
            let out = futures_util::future::join_all(
                (0..n).map(|_| bounded_tabs(port, Duration::from_millis(600), deadline)),
            )
            .await;
            assert!(out.iter().all(Option::is_none));
            println!(
                "PERF stalled_cdp targets={n} elapsed_ms={}",
                start.elapsed().as_millis()
            );
            assert!(start.elapsed() < Duration::from_millis(2200));
        }
    }
    #[test]
    fn rfc6455_handshake_and_endpoint_guard() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        assert!(endpoint("ws://127.0.0.1:9222/devtools/browser/abc").is_ok());
        assert!(endpoint("ws://192.168.1.5:9222/x").is_err());
        assert!(endpoint("wss://127.0.0.1:9222/x").is_err());
        assert!(is_user_visible_tab_url("https://example.com/shop"));
        assert!(is_user_visible_tab_url("http://127.0.0.1:8080/test"));
        assert!(!is_user_visible_tab_url(
            "devtools://devtools/bundled/inspector.html"
        ));
        assert!(!is_user_visible_tab_url(
            "chrome-extension://abcdef/background.html"
        ));
    }
}
