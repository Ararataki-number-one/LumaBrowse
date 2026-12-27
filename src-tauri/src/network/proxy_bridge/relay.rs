use super::limits::IDLE;
use super::state::Session;
use std::io;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Write;
use std::net::Shutdown;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

// Handshake, proxy selection and HTTP parsing remain synchronous. Established
// tunnels share a bounded reactor, with one independent FIN per direction.
pub(super) fn transfer_tunnel(session: Session, remote: Arc<TcpStream>) -> io::Result<()> {
    static IO: OnceLock<io::Result<tokio::runtime::Runtime>> = OnceLock::new();
    let rt = IO
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("bridge-io")
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|e| io::Error::from(e.kind()))?;
    session.client.set_nonblocking(true)?;
    remote.set_nonblocking(true)?;
    let client = session.client.try_clone()?;
    let server = remote.try_clone()?;
    client.set_nonblocking(true)?;
    server.set_nonblocking(true)?;
    rt.spawn(async move {
        // Register from the long-lived reactor, not from a handshake
        // thread about to exit (Windows cancels pending thread I/O).
        let Ok(a) = tokio::net::TcpStream::from_std(client) else {
            return;
        };
        let Ok(b) = tokio::net::TcpStream::from_std(server) else {
            return;
        };
        let activity = crate::network::idle::Activity::new();
        let traffic = &session.state.traffic;
        let local = EndpointIo {
            stream: &a,
            raw: &session.client,
        };
        let upstream = EndpointIo {
            stream: &b,
            raw: &remote,
        };
        let both = async {
            tokio::try_join!(
                pump(&local, &upstream, &traffic.up, &activity),
                pump(&upstream, &local, &traffic.down, &activity)
            )
        };
        tokio::select! {_=both=>{},_=activity.idle(IDLE)=>{}}
    });
    Ok(())
}

pub(super) struct EndpointIo<'a> {
    pub(super) stream: &'a tokio::net::TcpStream,
    pub(super) raw: &'a TcpStream,
}

// A duplicated Winsock handle can miss an edge when data and FIN arrive
// together. Only one pump owns each direction. Recheck the nonblocking
// socket after a quiet second without resetting the duplex idle deadline.
pub(super) async fn transfer_io<F: std::future::Future<Output = io::Result<()>>>(
    ready: impl Fn() -> F,
    mut attempt: impl FnMut(bool) -> io::Result<usize>,
) -> io::Result<usize> {
    loop {
        match attempt(false) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            result => return result,
        }
        match tokio::time::timeout(Duration::from_secs(1), ready()).await {
            Ok(result) => result?,
            Err(_) => match attempt(true) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                result => return result,
            },
        }
    }
}

pub(super) async fn pump(
    from: &EndpointIo<'_>,
    to: &EndpointIo<'_>,
    count: &AtomicU64,
    activity: &crate::network::idle::Activity,
) -> io::Result<()> {
    let mut buf = vec![0u8; 8192];
    let mut input = from.raw;
    let mut output = to.raw;
    loop {
        let n = transfer_io(
            || from.stream.readable(),
            |probe| {
                if probe {
                    input.read(&mut buf)
                } else {
                    from.stream.try_read(&mut buf)
                }
            },
        )
        .await?;
        if n == 0 {
            return to.raw.shutdown(Shutdown::Write);
        }
        let mut tail = &buf[..n];
        while !tail.is_empty() {
            let written = transfer_io(
                || to.stream.writable(),
                |probe| {
                    if probe {
                        output.write(tail)
                    } else {
                        to.stream.try_write(tail)
                    }
                },
            )
            .await?;
            if written == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            tail = &tail[written..];
            count.fetch_add(written as u64, Relaxed);
            activity.touch();
        }
    }
}
