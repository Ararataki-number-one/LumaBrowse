//! Interrupt an in-progress CDP handshake, frame read or write on the exact
//! observer socket. Never disconnect the profile's persistent control session.
use crate::core::{RecoverLock, Result};
use std::{
    net::{Shutdown, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
pub(super) struct StopSignal {
    stopped: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}

impl StopSignal {
    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(super) fn check(&self) -> Result<()> {
        if self.stopped() {
            return Err("观察流已取消".into());
        }
        Ok(())
    }

    pub(super) fn watch(&self, socket: &TcpStream) -> Result<()> {
        let mut slot = self.socket.lock().or_recover();
        self.check()?;
        *slot = Some(socket.try_clone()?);
        Ok(())
    }

    pub(super) fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        let socket = self.socket.lock().or_recover().take();
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, net::TcpListener, time::Duration};

    #[test]
    fn cancellation_disconnects_only_the_registered_observer() -> Result<()> {
        let server = TcpListener::bind(("127.0.0.1", 0))?;
        let mut observer = TcpStream::connect(server.local_addr()?)?;
        let (_peer, _) = server.accept()?;
        let signal = StopSignal::default();
        signal.watch(&observer)?;
        observer.set_read_timeout(Some(Duration::from_secs(2)))?;
        signal.cancel();
        signal.cancel();
        let result = observer.read(&mut [0; 1]);
        assert!(match result {
            Ok(n) => n == 0,
            Err(e) => !matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
        });
        assert!(signal.watch(&observer).is_err());
        Ok(())
    }
}
