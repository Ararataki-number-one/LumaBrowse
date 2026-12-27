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
    let mut failure = ErrorKind::AddrNotAvailable.into();
    for addr in endpoint.to_socket_addrs()? {
        if addr.port() == state.port && addr.ip().to_canonical() == LOCAL {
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
