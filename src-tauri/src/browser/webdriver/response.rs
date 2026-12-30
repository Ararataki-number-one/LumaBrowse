//! Bounded HTTP response framing for the single-use local WebDriver socket.
use crate::core::Result;
use serde_json::{Value, json};
use std::io::{BufRead, Read};

const MAX_BODY: usize = 16 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_CHUNK_METADATA: usize = 512 * 1024;

fn line<'a>(reader: &mut impl BufRead, buf: &'a mut String, budget: &mut usize) -> Result<&'a str> {
    buf.clear();
    let count = reader.take((*budget).min(8192) as u64).read_line(buf)?;
    *budget -= count;
    let value = buf
        .strip_suffix("\r\n")
        .ok_or("WebDriver 响应行不完整或超长")?;
    if value.contains(['\r', '\n', '\0']) {
        return Err("WebDriver 响应行包含非法字符".into());
    }
    Ok(value)
}

fn read_chunked(reader: &mut impl BufRead) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut budget = MAX_CHUNK_METADATA;
    loop {
        let header = line(reader, &mut text, &mut budget)?;
        let hex = header.split(';').next().unwrap_or_default();
        if hex.is_empty() || !hex.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err("WebDriver 分块编码无效".into());
        }
        let len = usize::from_str_radix(hex, 16).map_err(|_| "WebDriver 分块编码无效")?;
        if len == 0 {
            while !line(reader, &mut text, &mut budget)?.is_empty() {}
            return Ok(out);
        }
        let start = out.len();
        let end = start
            .checked_add(len)
            .filter(|&n| n <= MAX_BODY)
            .ok_or("WebDriver 响应体过大")?;
        out.resize(end, 0);
        reader.read_exact(&mut out[start..])?;
        let mut tail = [0; 2];
        reader.read_exact(&mut tail)?;
        if tail != *b"\r\n" {
            return Err("WebDriver 分块结尾无效".into());
        }
    }
}

pub(super) fn read_response(reader: &mut impl BufRead) -> Result<(u16, Value)> {
    let mut text = String::new();
    let mut budget = MAX_HEADER_BYTES;
    let mut status_line = line(reader, &mut text, &mut budget)?.split_ascii_whitespace();
    if !matches!(status_line.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
        return Err("WebDriver 协议无效".into());
    }
    let status = status_line
        .next()
        .and_then(|n| n.parse::<u16>().ok())
        .filter(|n| (100..600).contains(n))
        .ok_or("WebDriver HTTP 状态无效")?;
    let mut length = None;
    let mut chunked = false;
    loop {
        let field = line(reader, &mut text, &mut budget)?;
        if field.is_empty() {
            break;
        }
        let (name, value) = field.split_once(':').ok_or("WebDriver 响应头无效")?;
        if name.is_empty() || name.bytes().any(|b| !b.is_ascii_graphic()) {
            return Err("WebDriver 响应头名称无效".into());
        }
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            if chunked || length.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err("WebDriver 响应长度不明确".into());
            }
            length = Some(
                value
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n <= MAX_BODY)
                    .ok_or("WebDriver 响应长度无效")?,
            );
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if chunked || length.is_some() || !value.eq_ignore_ascii_case("chunked") {
                return Err("WebDriver 不支持此传输编码".into());
            }
            chunked = true;
        }
    }
    let raw = if chunked {
        read_chunked(reader)?
    } else if let Some(size) = length {
        let mut bytes = vec![0; size];
        reader.read_exact(&mut bytes)?;
        bytes
    } else {
        let mut bytes = Vec::new();
        reader.take(MAX_BODY as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BODY {
            return Err("WebDriver 响应体过大".into());
        }
        bytes
    };
    let body = if raw.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&raw)?
    };
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_has_byte_limits_and_requires_a_complete_response() -> Result<()> {
        let parse = |fields: &str| {
            let response = format!("HTTP/1.1 200 OK\r\n{fields}");
            read_response(&mut response.as_bytes())
        };
        for header in [
            "Content-Length: -2\r\n\r\n{}",
            "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
            "Transfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{}",
            "Content-Length: 4294967295\r\n\r\n{}",
            "Content-Length: 2\r\n\r\nxx",
            "Content-Length: 2\r\n\r\n{",
            "Transfer-Encoding: chunked\r\n\r\n2\r\n{}xx0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n",
            "Transfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
        ] {
            assert!(parse(header).is_err(), "{header:?}");
        }
        assert!(parse(&format!("X: {}\r\n\r\n", "A".repeat(8192))).is_err());
        assert!(parse(&format!("{}\r\n", "X: a\r\n".repeat(4096))).is_err());
        assert_eq!(
            parse("Transfer-Encoding: chunked\r\n\r\n2;ext=1\r\n{}\r\n0\r\n\r\n")?.1,
            json!({})
        );
        assert_eq!(parse("Content-Length: 2\r\n\r\n{}")?.1, json!({}));
        Ok(())
    }
}
