//! HTTP framing, origin and bearer checks, request dispatch and response encoding.

use super::{
    actions::{ApiAction, ApiRequest, Parsed},
    auth::Token,
    router::route,
};
use crate::core::vault::Result;
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
use zeroize::Zeroizing;

const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 256 * 1024;
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

pub(super) async fn serve(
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
