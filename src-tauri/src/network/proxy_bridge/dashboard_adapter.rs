use super::http_head::Head;
use super::http_head::field_parts;
use super::state::State;
use super::system_proxy::is_loopback_host;
use crate::browser::dashboard;
use crate::core::RecoverLock;
use std::io;
use std::io::Write;
use std::net::TcpStream;
use url::Url;

pub(super) fn header_host(head: &Head) -> Option<String> {
    for field in &head.headers {
        if let Ok((name, value)) = field_parts(field)
            && name.eq_ignore_ascii_case("host")
        {
            return std::str::from_utf8(value).ok().map(str::to_owned);
        }
    }
    None
}

pub(super) fn host_header_is_own_bridge(host_val: &str, own_port: u16) -> bool {
    let trimmed = host_val.trim();
    if let Some((h, p)) = trimmed.rsplit_once(':') {
        p.parse::<u16>().ok() == Some(own_port) && is_loopback_host(h)
    } else {
        false
    }
}

/// If the incoming HTTP request targets this bridge's own loopback dashboard endpoints
/// (`/dashboard.html`, `/dashboard/api/info`, `/dashboard/api/probe`) — either in origin-form
/// or absolute-form `http://127.0.0.1:<own_port>/dashboard...` — returns `(method, path_and_query)`.
pub(super) fn match_local_dashboard_request(
    head: &Head,
    own_port: u16,
) -> Option<(String, String)> {
    let mut words = head.line.split_ascii_whitespace();
    let method = words.next()?;
    let target = words.next()?;
    let version = words.next()?;
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || words.next().is_some() {
        return None;
    }
    if !matches!(method, "GET" | "HEAD" | "POST") {
        return None;
    }
    let path_and_query = if target.starts_with('/') {
        // Origin-form request directly against 127.0.0.1:<own_port>
        if let Some(h) = header_host(head)
            && !host_header_is_own_bridge(&h, own_port)
        {
            return None;
        }
        target.to_owned()
    } else if target.to_ascii_lowercase().starts_with("http://") {
        // Absolute-form proxy request targeting 127.0.0.1:<own_port>/dashboard...
        let url = Url::parse(target).ok()?;
        let host = url.host_str()?;
        let port = url.port().unwrap_or(80);
        if port != own_port || !is_loopback_host(host) {
            return None;
        }
        url[url::Position::BeforePath..].to_owned()
    } else {
        return None;
    };

    let path_only = path_and_query
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(&path_and_query);
    if matches!(
        path_only,
        "/dashboard.html" | "/dashboard/api/info" | "/dashboard/api/probe"
    ) {
        Some((method.to_owned(), path_and_query))
    } else {
        None
    }
}

pub(super) fn extract_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

pub(super) fn write_local_http_response(
    mut client: &TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    is_head: bool,
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    client.write_all(header.as_bytes())?;
    if !is_head && !body.is_empty() {
        client.write_all(body)?;
    }
    Ok(())
}

pub(super) fn serve_local_dashboard(
    client: &TcpStream,
    state: &State,
    method: &str,
    path_and_query: &str,
    replied: &mut bool,
) -> io::Result<()> {
    let is_head = method == "HEAD";
    let ctx_opt = state.dashboard.lock().or_recover().clone();
    let Some(ctx) = ctx_opt else {
        *replied = true;
        return write_local_http_response(
            client,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Dashboard not attached",
            is_head,
        );
    };

    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    let token = extract_query_param(query, "t").unwrap_or("");
    if !ctx.verify_token(token) {
        *replied = true;
        return write_local_http_response(
            client,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Forbidden",
            is_head,
        );
    }

    match (method, path) {
        ("GET" | "HEAD", "/dashboard.html") => {
            let html = dashboard::render_dashboard_html(&ctx.token);
            *replied = true;
            write_local_http_response(
                client,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
                is_head,
            )
        }
        ("GET" | "HEAD", "/dashboard/api/info") => {
            let json = ctx.snapshot_json();
            *replied = true;
            write_local_http_response(
                client,
                "200 OK",
                "application/json; charset=utf-8",
                json.as_bytes(),
                is_head,
            )
        }
        ("GET" | "POST" | "HEAD", "/dashboard/api/probe") => {
            let json = if is_head {
                String::new()
            } else {
                ctx.run_live_probe_json()
            };
            *replied = true;
            write_local_http_response(
                client,
                "200 OK",
                "application/json; charset=utf-8",
                json.as_bytes(),
                is_head,
            )
        }
        _ => {
            *replied = true;
            write_local_http_response(
                client,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                b"Method Not Allowed",
                is_head,
            )
        }
    }
}
