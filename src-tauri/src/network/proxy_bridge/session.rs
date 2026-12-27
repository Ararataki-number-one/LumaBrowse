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
use std::thread;
use std::time::Duration;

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
    let mut input = BufReader::new(client);
    if input.fill_buf()?.is_empty() {
        return Ok(());
    }
    let head = Head::read(&mut input)?;
    if let Some((method, path_and_query)) = match_local_dashboard_request(&head, state.port) {
        return serve_local_dashboard(client, state, &method, &path_and_query, replied);
    }
    let request = Request::parse(head)?;
    let route = state.route.lock().or_recover().clone();
    let is_connect = request.method == "CONNECT";
    fail_ctx.host = request.host().to_owned();
    fail_ctx.is_plain_get = request.method == "GET";
    fail_ctx.is_direct = route.upstream == Upstream::Direct;

    let body = request.head.body(true)?;

    // In Direct mode, automatically follow Windows System Proxy (with 2s cache, bypass & self-loop guards).
    // When a profile binds an explicit proxy (Http/Socks5), NEVER consult or fall back to system proxy!
    let (effective_upstream, remote) = match &route.upstream {
        Upstream::Direct => {
            if let Some(sys_upstream) =
                resolve_system_proxy(request.host(), request.port, is_connect, state.port)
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
                        (Upstream::Direct, connect(&request.authority, state)?)
                    }
                    Err(e) => return Err(e),
                }
            } else {
                (Upstream::Direct, connect(&request.authority, state)?)
            }
        }
        explicit @ (Upstream::Http { host_port, .. } | Upstream::Socks5 { host_port, .. }) => {
            (explicit.clone(), connect(host_port, state)?)
        }
    };

    let upstream = &effective_upstream;
    if let Upstream::Socks5 { credentials, .. } = upstream {
        socks_connect(&remote, credentials.as_ref(), request.host(), request.port)?;
    }
    let server = remote.as_ref();
    let mut output = BufReader::new(server);
    let t = &state.traffic;
    if is_connect {
        if matches!(upstream, Upstream::Http { .. }) {
            http_connect(&mut output, &request.authority, upstream)?;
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
