use super::connect::check;
use super::limits::MAX_HEAD;
use std::io;
use std::io::BufRead;
use std::io::ErrorKind;
use std::io::Read;

pub(super) fn read_line(reader: &mut impl BufRead, limit: usize) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader.take(limit as u64).read_until(b'\n', &mut line)?;
    check(line.ends_with(b"\r\n"))?;
    line.truncate(line.len() - 2);
    Ok(line)
}

pub(super) struct Head {
    pub(super) line: String,
    pub(super) headers: Vec<Vec<u8>>,
}

impl Head {
    pub(super) fn read(reader: &mut impl BufRead) -> io::Result<Self> {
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
            check(headers.len() < 512)?;
            field_parts(&field)?;
            headers.push(field);
        }
        Ok(Self { line, headers })
    }

    pub(super) fn request_host(&self) -> io::Result<Option<&str>> {
        let mut host = None;
        let mut proxy_auth = false;
        for field in &self.headers {
            let (name, value) = field_parts(field)?;
            if name.eq_ignore_ascii_case("host") {
                check(host.is_none() && !value.is_empty())?;
                host = Some(std::str::from_utf8(value).map_err(|_| ErrorKind::InvalidData)?);
            } else if name.eq_ignore_ascii_case("proxy-authorization") {
                check(!proxy_auth)?;
                proxy_auth = true;
            }
        }
        check(host.is_some() || self.line.ends_with(" HTTP/1.0"))?;
        Ok(host)
    }

    pub(super) fn body(&self, request: bool) -> io::Result<Body> {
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
            check(n <= i64::MAX as u64)?;
            Ok(Body::Length(n))
        } else if request {
            Ok(Body::Length(0))
        } else {
            Ok(Body::UntilEof)
        }
    }

    pub(super) fn status(&self) -> io::Result<u16> {
        let mut parts = self.line.split_ascii_whitespace();
        check(matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1")))?;
        let code = parts.next().ok_or(ErrorKind::InvalidData)?;
        check(code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()))?;
        let code = code.parse().map_err(|_| ErrorKind::InvalidData)?;
        check((100..=599).contains(&code))?;
        Ok(code)
    }
}

pub(super) fn field_parts(field: &[u8]) -> io::Result<(&str, &[u8])> {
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

#[derive(Clone, Copy)]
pub(super) enum Body {
    Length(u64),
    Chunked,
    UntilEof,
}
