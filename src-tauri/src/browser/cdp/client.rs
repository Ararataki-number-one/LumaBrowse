//! WebSocket handshake, frames and numbered command/reply dispatch.
use super::transport::{MAX_MESSAGE, TIMEOUT, connect_with_timeout, endpoint, headers};
use crate::automation::control_api::random_bytes;
use crate::browser::loopback::ReplyReader;
use crate::core::vault::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

pub(super) fn accept_key(key: &str) -> String {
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
    pub(super) socket: ReplyReader,
    pub(super) id: u32,
}

impl Client {
    pub(crate) fn open(url: &str) -> Result<Self> {
        Self::open_with_timeout(url, TIMEOUT)
    }

    pub(crate) fn open_with_timeout(url: &str, timeout: Duration) -> Result<Self> {
        Self::open_observed(url, timeout, |_| Ok(()))
    }

    pub(crate) fn open_observed(
        url: &str,
        timeout: Duration,
        observe: impl FnOnce(&TcpStream) -> Result<()>,
    ) -> Result<Self> {
        let (port, path) = endpoint(url)?;
        let mut socket = connect_with_timeout(port, timeout.min(TIMEOUT))?;
        observe(socket.get_ref())?;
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
            .send_packet(&frame(op, data, Some(random_bytes()?)))?;
        Ok(())
    }

    pub(crate) fn message(&mut self, deadline: Instant) -> Result<Value> {
        let mut data = Vec::new();
        let mut fragmented = false;
        loop {
            if Instant::now() >= deadline {
                return Err("CDP 超时".into());
            }
            self.socket.read_until_deadline(deadline);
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
            if !fragmented {
                data = part;
            } else {
                data.extend(part);
            }
            if fin {
                return Ok(serde_json::from_slice(&data)?);
            }
            fragmented = true;
        }
    }

    pub(crate) fn poll_message(&mut self, wait: Duration) -> Result<Option<Value>> {
        self.socket.read_until_deadline(Instant::now() + wait);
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

    pub(super) fn receive_reply(&mut self, timeout: Duration) -> Result<Value> {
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
        self.id = self
            .id
            .checked_add(1)
            .ok_or("CDP 指令序号已用尽，请重新连接")?;
        let payload = if let Some(sid) = session_id {
            json!({"id":self.id,"sessionId":sid,"method":method,"params":params})
        } else {
            json!({"id":self.id,"method":method,"params":params})
        };
        self.send(1, &serde_json::to_vec(&payload)?)
    }
}

// Keep emulation scoped to its owning CDP connection, including partial setup.
pub(crate) struct Viewport {
    pub(crate) client: Client,
}
impl Client {
    pub(crate) fn is_minimized(&mut self, timeout: Duration) -> bool {
        self.call_with_timeout(
            "Browser.getWindowForTarget",
            json!({}),
            timeout.min(Duration::from_secs(2)),
        )
        .ok()
        .is_some_and(|reply| {
            reply
                .pointer("/bounds/windowState")
                .and_then(Value::as_str)
                .is_some_and(|state| state.eq_ignore_ascii_case("minimized"))
        })
    }

    pub(crate) fn collapsed(&mut self, timeout: Duration) -> Result<bool> {
        let metrics = self.call_with_timeout(
            "Page.getLayoutMetrics",
            json!({}),
            timeout.min(Duration::from_secs(2)),
        )?;
        Ok([
            "cssVisualViewport",
            "cssLayoutViewport",
            "visualViewport",
            "layoutViewport",
        ]
        .iter()
        .any(|key| {
            ["clientWidth", "clientHeight"]
                .iter()
                .any(|dim| metrics[*key][*dim].as_f64().is_some_and(|n| n < 16.0))
        }))
    }

    pub(crate) fn emulate(self) -> Result<Viewport> {
        let mut guard = Viewport { client: self };
        guard.client.call_with_timeout(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":1280,"height":800,"deviceScaleFactor":1,"mobile":false}),
            Duration::from_secs(2),
        )?;
        guard.client.call_with_timeout(
            "Emulation.setFocusEmulationEnabled",
            json!({"enabled":true}),
            Duration::from_secs(2),
        )?;
        std::thread::sleep(Duration::from_millis(60));
        Ok(guard)
    }
    pub(crate) fn with_viewport<T>(
        mut self,
        timeout: Duration,
        op: impl FnOnce(&mut Client) -> Result<T>,
    ) -> Result<T> {
        if self.collapsed(timeout)? {
            op(&mut self.emulate()?.client)
        } else {
            op(&mut self)
        }
    }
}
impl Drop for Viewport {
    fn drop(&mut self) {
        let wait = Duration::from_millis(600);
        let _ =
            self.client
                .call_with_timeout("Emulation.clearDeviceMetricsOverride", json!({}), wait);
        let _ = self.client.call_with_timeout(
            "Emulation.setFocusEmulationEnabled",
            json!({"enabled":false}),
            wait,
        );
    }
}

#[cfg(test)]
#[test]
fn page_automation_viewport_cleanup() -> Result<()> {
    use std::net::TcpListener;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let wait = Duration::from_secs(2);
    for (width, fail) in [(16, 0), (0, 0), (15, 3), (0, 4)] {
        let socket = ReplyReader::connect(listener.local_addr()?.port(), wait)?;
        let (mut peer, _) = listener.accept()?;
        peer.set_read_timeout(Some(wait))?;
        let mut methods = vec!["Page.getLayoutMetrics"];
        if width < 16 {
            methods.extend([
                "Emulation.setDeviceMetricsOverride",
                "Emulation.setFocusEmulationEnabled",
            ]);
        }
        if fail != 3 {
            methods.push("Runtime.evaluate");
        }
        if width < 16 {
            methods.extend([
                "Emulation.clearDeviceMetricsOverride",
                "Emulation.setFocusEmulationEnabled",
            ]);
        }
        for id in 1..=methods.len() {
            let reply = if id == fail {
                json!({"id":id,"error":{}})
            } else {
                json!({"id":id,"result":{"cssVisualViewport":{"clientWidth":width,"clientHeight":800}}})
            };
            peer.write_all(&frame(1, &serde_json::to_vec(&reply)?, None))?;
        }
        let res =
            Client { socket, id: 0 }.with_viewport(wait, |c| c.call("Runtime.evaluate", json!({})));
        assert_eq!(res.is_err(), fail != 0);
        for (idx, method) in methods.iter().enumerate() {
            let msg: Value = serde_json::from_slice(&read_frame(&mut peer, true)?.2)?;
            assert_eq!(msg["method"], *method);
            if method.ends_with("Enabled") {
                assert_eq!(msg["params"]["enabled"], idx == 2);
            }
        }
    }
    for (reply, want) in [
        (
            json!({"id":1,"result":{"bounds":{"windowState":"minimized"}}}),
            true,
        ),
        (
            json!({"id":1,"result":{"bounds":{"windowState":"normal"}}}),
            false,
        ),
        (
            json!({"id":1,"error":{"code":-32601,"message":"unsupported"}}),
            false,
        ),
    ] {
        let socket = ReplyReader::connect(listener.local_addr()?.port(), wait)?;
        let (mut peer, _) = listener.accept()?;
        peer.write_all(&frame(1, &serde_json::to_vec(&reply)?, None))?;
        assert_eq!(Client { socket, id: 0 }.is_minimized(wait), want);
    }
    Ok(())
}
