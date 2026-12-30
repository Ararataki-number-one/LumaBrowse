//! Bounded HTTP discovery and endpoint checks shared by CDP callers.
use crate::{browser::loopback::ReplyReader, core::vault::Result};
use serde_json::Value;
use std::{
    io::{BufRead, Read, Write},
    time::Duration,
};

pub(super) const MAX_MESSAGE: usize = 16 * 1024 * 1024;
pub(super) const TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn connect_with_timeout(port: u16, timeout: Duration) -> Result<ReplyReader> {
    Ok(ReplyReader::connect(port, timeout)?)
}

pub(super) fn headers(reader: &mut impl BufRead, status: &str) -> Result<Vec<(String, String)>> {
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

pub(super) fn discover_with_timeout(port: u16, path: &str, timeout: Duration) -> Result<Value> {
    let mut s = connect_with_timeout(port, timeout)?;
    write!(
        s.get_mut(),
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let fields = headers(&mut s, "200")?;
    let mut data = Vec::new();
    let mut lengths = fields.iter().filter(|(name, _)| name == "content-length");
    let size = lengths.next();
    if lengths.next().is_some() || fields.iter().any(|(name, _)| name == "transfer-encoding") {
        return Err("CDP 响应长度不明确".into());
    }
    if let Some((_, length)) = size {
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

pub(super) fn endpoint(url: &str) -> Result<(u16, &str)> {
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
