use super::connect::check;
use super::http_head::Head;
use super::http_head::field_parts;
use super::route::Upstream;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::io;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Write;
use std::net::TcpStream;
use url::Host;
use url::Url;
use zeroize::Zeroizing;

pub(super) struct Request {
    pub(super) method: String,
    pub(super) authority: String,
    pub(super) port: u16,
    pub(super) origin: String,
    pub(super) head: Head,
}

impl Request {
    pub(super) fn parse(head: Head) -> io::Result<Self> {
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

    pub(super) fn host(&self) -> &str {
        self.authority
            .rsplit_once(':')
            .map_or(self.authority.as_str(), |(host, _)| host)
            .trim_matches(['[', ']'])
    }

    pub(super) fn forward_head(&self, upstream: &Upstream) -> io::Result<Zeroizing<Vec<u8>>> {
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

pub(super) fn add_auth(out: &mut Vec<u8>, upstream: &Upstream) -> io::Result<()> {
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

pub(super) fn http_connect(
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
