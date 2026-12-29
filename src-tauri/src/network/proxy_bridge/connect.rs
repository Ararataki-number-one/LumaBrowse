use super::limits::LOCAL;
use super::limits::TIMEOUT;
use super::state::State;
use std::io;
use std::io::ErrorKind;
use std::net::TcpStream;
use std::net::ToSocketAddrs;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub(super) fn connect(endpoint: &str, state: &State) -> io::Result<Arc<TcpStream>> {
    dial(endpoint, state, None)
}

pub(super) fn direct(endpoint: &str, host: &str, state: &State) -> io::Result<Arc<TcpStream>> {
    dial(endpoint, state, Some(host))
}

// Allow explicit local browsing and user-selected local upstreams. Never
// silently turn a public hostname into a local connection on a second lookup.
pub(super) fn allowed_address(host: &str, ip: std::net::IpAddr) -> bool {
    let ip = ip.to_canonical();
    if ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if let Ok(literal) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        return ip == literal.to_canonical();
    }
    if ip.is_loopback() {
        return host.trim_end_matches('.').eq_ignore_ascii_case("localhost");
    }
    match ip {
        std::net::IpAddr::V4(v4) => !v4.is_link_local() && !v4.is_broadcast(),
        std::net::IpAddr::V6(v6) => !v6.is_unicast_link_local(),
    }
}

fn dial(endpoint: &str, state: &State, host: Option<&str>) -> io::Result<Arc<TcpStream>> {
    let mut failure = ErrorKind::AddrNotAvailable.into();
    for addr in endpoint.to_socket_addrs()? {
        if host.is_some_and(|name| !allowed_address(name, addr.ip()))
            || (addr.port() == state.port && addr.ip().to_canonical() == LOCAL)
        {
            continue;
        }
        if state.stopped.load(Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        match TcpStream::connect_timeout(&addr, TIMEOUT) {
            Ok(socket) => {
                socket.set_read_timeout(Some(TIMEOUT))?;
                socket.set_write_timeout(Some(TIMEOUT))?;
                return state.track(socket);
            }
            Err(e) => failure = e,
        }
    }
    Err(failure)
}

pub(super) fn check(valid: bool) -> io::Result<()> {
    if valid {
        Ok(())
    } else {
        Err(ErrorKind::InvalidData.into())
    }
}
