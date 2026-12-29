use super::connect::connect;
use super::dashboard_adapter::match_local_dashboard_request;
use super::dashboard_adapter::serve_local_dashboard;
use super::http_body::response;
use super::http_body::send;
use super::http_head::Body;
use super::http_head::Head;
use super::http_request::Request;
use super::http_request::http_connect;
use super::limits::ESTABLISHED;
use super::limits::IDLE;
use super::limits::TIMEOUT;
use super::relay::transfer_tunnel;
use super::route::Upstream;
use super::rules::{blocked_http_response, format_mock_http_response};
use super::socks5::socks_connect;
use super::state::Session;
use super::state::State;
use super::system_proxy::resolve_system_proxy;
use super::system_proxy::upstream_endpoint;
use crate::core::RecoverLock;
use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Write;
use std::net::Shutdown;
use std::net::TcpStream;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::Duration;

struct HeaderReader<'a> {
    stream: &'a TcpStream,
    deadline: Option<std::time::Instant>,
}
impl io::Read for HeaderReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(until) = self.deadline {
            let left = until
                .checked_duration_since(std::time::Instant::now())
                .ok_or(ErrorKind::TimedOut)?;
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buf)
    }
}

#[derive(Default)]
pub(super) struct FailContext {
    pub(super) host: String,
    pub(super) is_plain_get: bool,
    pub(super) is_direct: bool,
}

pub(super) fn serve(
    mut client: &TcpStream,
    state: &State,
    replied: &mut bool,
    fail_ctx: &mut FailContext,
    session: Session,
) -> io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(15)))?;
    client.set_write_timeout(Some(TIMEOUT))?;
    let mut input = BufReader::new(HeaderReader {
        stream: client,
        deadline: Some(std::time::Instant::now() + Duration::from_secs(15)),
    });
    if input.fill_buf()?.is_empty() {
        return Ok(());
    }
    let head = Head::read(&mut input)?;
    input.get_mut().deadline = None;
    client.set_read_timeout(Some(Duration::from_secs(15)))?;
    if let Some((method, path_and_query)) = match_local_dashboard_request(&head, state.port) {
        return serve_local_dashboard(client, state, &method, &path_and_query, replied);
    }
    let request = Request::parse(head)?;
    let route = state.route.lock().or_recover().clone();
    let rules = state.rules.lock().or_recover().clone();
    let is_connect = request.method == "CONNECT";
    let req_host = request.host().to_owned();
    fail_ctx.host = req_host.clone();
    fail_ctx.is_plain_get = request.method == "GET";
    fail_ctx.is_direct = route.upstream == Upstream::Direct;

    // 1. Per-profile domain / built-in tracker blocking (both HTTP and HTTPS CONNECT)
    if let Some(reason) = rules.matched_block(&req_host) {
        state.traffic.blocked.fetch_add(1, Relaxed);
        if rules.capture_requests {
            state.record_log(
                &request.method,
                &req_host,
                request.port,
                &request.origin,
                "blocked",
                &reason,
            );
        }
        *replied = true;
        client.write_all(&blocked_http_response(&reason))?;
        return Ok(());
    }

    // 2. Per-profile HTTP response mocking (plain HTTP requests served directly inside ProxyBridge)
    if !is_connect && let Some(mock) = rules.matched_mock(&req_host, &request.origin) {
        state.traffic.mocked.fetch_add(1, Relaxed);
        if rules.capture_requests {
            state.record_log(
                &request.method,
                &req_host,
                request.port,
                &request.origin,
                "mocked",
                &mock.url_pattern,
            );
        }
        *replied = true;
        client.write_all(&format_mock_http_response(mock))?;
        return Ok(());
    }

    // 3. Per-profile custom Hosts override (zero OS hosts pollution!)
    let mapped_target = rules.matched_host_override(&req_host).map(str::to_owned);
    let (target_host, target_authority) = if let Some(ref ip_or_host) = mapped_target {
        state.traffic.host_mapped.fetch_add(1, Relaxed);
        if rules.capture_requests {
            state.record_log(
                &request.method,
                &req_host,
                request.port,
                &request.origin,
                "host_mapped",
                ip_or_host,
            );
        }
        let auth = if ip_or_host.contains(':') && !ip_or_host.starts_with('[') {
            format!("[{ip_or_host}]:{}", request.port)
        } else {
            format!("{ip_or_host}:{}", request.port)
        };
        (ip_or_host.clone(), auth)
    } else {
        if rules.capture_requests {
            state.record_log(
                &request.method,
                &req_host,
                request.port,
                &request.origin,
                "allow",
                "",
            );
        }
        (req_host.clone(), request.authority.clone())
    };

    let body = request.head.body(true)?;

    // In Direct mode, automatically follow Windows System Proxy (with 2s cache, bypass & self-loop guards).
    // When a profile binds an explicit proxy (Http/Socks5), NEVER consult or fall back to system proxy!
    let (effective_upstream, remote) = match &route.upstream {
        Upstream::Direct => {
            if mapped_target.is_none()
                && let Some(sys_upstream) =
                    resolve_system_proxy(&target_host, request.port, is_connect, state.port)
                && let Some(sys_ep) = upstream_endpoint(&sys_upstream)
            {
                match connect(sys_ep, state) {
                    Ok(stream) => (sys_upstream, stream),
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::ConnectionRefused | ErrorKind::AddrNotAvailable
                        ) =>
                    {
                        // System proxy daemon is not running; fall back gracefully to direct connection.
                        (
                            Upstream::Direct,
                            super::connect::direct(&target_authority, &target_host, state)?,
                        )
                    }
                    Err(e) => return Err(e),
                }
            } else {
                (
                    Upstream::Direct,
                    super::connect::direct(&target_authority, &target_host, state)?,
                )
            }
        }
        explicit @ (Upstream::Http { host_port, .. } | Upstream::Socks5 { host_port, .. }) => {
            (explicit.clone(), connect(host_port, state)?)
        }
    };

    let upstream = &effective_upstream;
    if let Upstream::Socks5 { credentials, .. } = upstream {
        socks_connect(&remote, credentials.as_ref(), &target_host, request.port)?;
    }
    let server = remote.as_ref();
    let mut output = BufReader::new(server);
    let t = &state.traffic;
    if is_connect {
        if matches!(upstream, Upstream::Http { .. }) {
            http_connect(&mut output, &target_authority, upstream)?;
        }
        *replied = true;
        client.write_all(ESTABLISHED)?;
        for socket in [client, server] {
            socket.set_read_timeout(Some(IDLE))?;
            socket.set_write_timeout(Some(IDLE))?;
        }
        // Forward any payload that was coalesced with CONNECT headers.
        send(server, input.buffer(), &t.up)?;
        send(client, output.buffer(), &t.down)?;
        return transfer_tunnel(session, remote);
    }

    send(server, &request.forward_head(upstream)?, &t.up)?;
    let is_head = request.method == "HEAD";
    if matches!(body, Body::Length(0)) {
        return response(&mut output, client, &t.down, is_head, replied, || false);
    }
    thread::scope(|scope| {
        let upload = thread::Builder::new().spawn_scoped(scope, || {
            if body.relay(&mut input, server, &t.up).is_err() {
                let _ = server.shutdown(Shutdown::Write);
            }
        })?;
        let result = response(&mut output, client, &t.down, is_head, replied, || {
            !upload.is_finished()
        });
        let _ = client.shutdown(Shutdown::Read);
        let _ = server.shutdown(Shutdown::Both);
        upload.join().map_err(|_| ErrorKind::Other)?;
        result
    })
}
