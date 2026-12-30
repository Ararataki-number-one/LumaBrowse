use super::connect::check;
use super::deadline::HeaderReader;
use super::http_head::Body;
use super::http_head::Head;
use super::http_head::field_parts;
use super::http_head::read_line;
use super::limits::IDLE;
use super::limits::MAX_HEAD;
use super::limits::TIMEOUT;
use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

pub(super) fn send(mut to: &TcpStream, data: &[u8], counter: &AtomicU64) -> io::Result<()> {
    to.write_all(data)?;
    counter.fetch_add(data.len() as u64, Relaxed);
    Ok(())
}

pub(super) fn copy(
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

impl Body {
    pub(super) fn relay(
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
                            && !line.iter().any(|b| b.is_ascii_control() && *b != b'\t'),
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
                    let name = name.to_ascii_lowercase();
                    check(!matches!(
                        name.as_str(),
                        "content-length"
                            | "transfer-encoding"
                            | "host"
                            | "connection"
                            | "authorization"
                    ))?;
                    if !name.starts_with("proxy-") {
                        line.extend_from_slice(b"\r\n");
                        send(to, &line, counter)?;
                    }
                }
            }
        }
    }
}

pub(super) fn response(
    server: &mut BufReader<HeaderReader<'_>>,
    client: &TcpStream,
    counter: &AtomicU64,
    is_head: bool,
    replied: &mut bool,
    uploading: impl Fn() -> bool,
) -> io::Result<()> {
    let mut interim_count = 0;
    loop {
        if let Err(e) = server.fill_buf() {
            if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) && uploading() {
                continue;
            }
            return Err(e);
        }
        server.get_mut().begin(TIMEOUT);
        let head = Head::read(server)?;
        let status = head.status()?;
        if status == 407 {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let interim = status < 200;
        check(status != 101)?;
        let framing = head.body(false)?;
        if interim {
            interim_count += 1;
            check(interim_count <= 16)?;
            server.get_mut().finish(TIMEOUT)?;
        }
        let body = if is_head || interim || matches!(status, 204 | 304) {
            Body::Length(0)
        } else {
            framing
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
            server.get_mut().finish(IDLE)?;
            client.set_write_timeout(Some(IDLE))?;
            return body.relay(server, client, counter);
        }
    }
}
