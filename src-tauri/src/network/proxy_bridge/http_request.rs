use super::connect::check;
use super::deadline::HeaderReader;
use super::http_head::field_parts;
use super::http_head::{Body, Head};
use super::route::Upstream;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::io;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Write;
use url::Host;
use url::Url;
use zeroize::Zeroizing;

pub(super) struct Request {
    pub(super) method: String,
    pub(super) authority: String,
    pub(super) port: u16,
    pub(super) origin: String,
    pub(super) head: Head,
    pub(super) body: Body,
}

fn authority_parts(raw: &str, default: Option<u16>) -> io::Result<(Host<String>, u16)> {
    check(
        !raw.is_empty()
            && raw.len() <= 1024
            && !raw.contains(['@', '%', '/', '\\', '#', '?', ','])
            && !raw.contains(char::is_whitespace),
    )?;
    let (name, port) = if !raw.ends_with(']')
        && let Some((name, text)) = raw.rsplit_once(':')
    {
        check(!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))?;
        (
            name,
            text.parse::<u16>().map_err(|_| ErrorKind::InvalidData)?,
        )
    } else {
        (raw, default.ok_or(ErrorKind::InvalidData)?)
    };
    check(port != 0)?;
    let host = Host::parse(name).map_err(|_| ErrorKind::InvalidData)?;
    match &host {
        Host::Domain(value) => {
            let domain = value.strip_suffix('.').unwrap_or(value);
            check(
                domain.len() <= 253
                    && domain
                        .split('.')
                        .all(|label| (1..=63).contains(&label.len())),
            )?;
        }
        Host::Ipv4(ip) => check(
            name == ip.to_string()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_broadcast(),
        )?,
        Host::Ipv6(ip) => {
            let ip = std::net::IpAddr::V6(*ip).to_canonical();
            check(
                !ip.is_unspecified()
                    && !ip.is_multicast()
                    && !matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast()),
            )?;
        }
    }
    Ok((host, port))
}

impl Request {
    pub(super) fn parse(head: Head) -> io::Result<Self> {
        let mut words = head.line.split(' ');
        let method = words.next().ok_or(ErrorKind::InvalidData)?.to_owned();
        let target = words.next().ok_or(ErrorKind::InvalidData)?;
        check(matches!(words.next(), Some("HTTP/1.0" | "HTTP/1.1")) && words.next().is_none())?;
        // Validate the whole frame before routing, rules or an upstream connection.
        let header = head.request_host()?;
        let body = head.body(true)?;
        if method == "CONNECT" {
            check(matches!(body, Body::Length(0)))?;
            let target = authority_parts(target, None)?;
            if let Some(value) = header {
                check(authority_parts(value, Some(443))? == target)?;
            }
            let (host, port) = target;
            return Ok(Self {
                method,
                authority: format!("{host}:{port}"),
                port,
                origin: String::new(),
                head,
                body,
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
        let destination = authority_parts(host, Some(80))?;
        if let Some(value) = header {
            check(authority_parts(value, Some(80))? == destination)?;
        }
        let url = Url::parse(target).map_err(|_| ErrorKind::InvalidData)?;
        let host = url.host_str().ok_or(ErrorKind::InvalidData)?;
        let port = url.port().unwrap_or(80);
        check(destination.0.to_string() == host && destination.1 == port)?;
        let authority = format!("{host}:{port}");
        let origin = url[url::Position::BeforePath..].to_owned();
        Ok(Self {
            method,
            authority,
            port,
            origin,
            head,
            body,
        })
    }

    pub(super) fn host(&self) -> &str {
        self.authority
            .rsplit_once(':')
            .map_or(self.authority.as_str(), |(host, _)| host)
            .trim_matches(['[', ']'])
    }

    pub(super) fn check_destination(&self, own_port: u16) -> io::Result<()> {
        // Dashboard requests were handled before this point. Never send
        // malformed self-requests, including query tokens, to any upstream.
        check(self.port != own_port || !super::system_proxy::is_loopback_host(self.host()))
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
        let host = self
            .authority
            .strip_suffix(":80")
            .unwrap_or(&self.authority);
        write!(out, "Host: {host}\r\n")?;
        for field in &self.head.headers {
            let (name, _) = field_parts(field)?;
            let name = name.to_ascii_lowercase();
            if name.starts_with("proxy-")
                || matches!(name.as_str(), "host" | "connection" | "keep-alive")
            {
                continue;
            }
            out.extend_from_slice(field);
            out.extend_from_slice(b"\r\n");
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
    reader: &mut BufReader<HeaderReader<'_>>,
    authority: &str,
    upstream: &Upstream,
) -> io::Result<()> {
    let head = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n").into_bytes();
    let mut head = Zeroizing::new(head);
    add_auth(&mut head, upstream)?;
    head.extend_from_slice(b"\r\n");
    reader.get_mut().stream.write_all(&head)?;
    let status = Head::read(reader)?.status()?;
    if status == 407 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    check((200..300).contains(&status))
}
