//! Per-operation deadlines for small handshakes. Ordinary payload reads
//! keep the connection's idle timeout, including streaming downloads.
use std::{
    io::{self, ErrorKind, Read},
    net::TcpStream,
    time::{Duration, Instant},
};

pub(super) struct HeaderReader<'a> {
    pub(super) stream: &'a TcpStream,
    deadline: Option<Instant>,
}

impl<'a> HeaderReader<'a> {
    pub(super) fn new(stream: &'a TcpStream, limit: Duration) -> Self {
        Self {
            stream,
            deadline: Some(Instant::now() + limit),
        }
    }

    pub(super) fn begin(&mut self, limit: Duration) {
        self.deadline = Some(Instant::now() + limit);
    }

    pub(super) fn finish(&mut self, idle: Duration) -> io::Result<()> {
        self.deadline = None;
        self.stream.set_read_timeout(Some(idle))
    }
}

impl Read for HeaderReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(until) = self.deadline {
            let left = until
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
                .ok_or(ErrorKind::TimedOut)?;
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::{Ipv4Addr, TcpListener},
    };

    #[test]
    fn expired_handshake_rejects_even_queued_bytes_but_payload_is_readable() -> io::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut peer = TcpStream::connect(listener.local_addr()?)?;
        let (stream, _) = listener.accept()?;
        peer.write_all(b"queued")?;
        let mut reader = HeaderReader::new(&stream, Duration::ZERO);
        let mut data = [0; 6];
        assert_eq!(
            reader.read(&mut data).unwrap_err().kind(),
            ErrorKind::TimedOut
        );
        reader.finish(Duration::from_secs(1))?;
        reader.read_exact(&mut data)?;
        assert_eq!(&data, b"queued");
        Ok(())
    }
}
