//! Shared read deadline for loopback transports. A partial read must not
//! restart the entire timeout for the next byte in a header or frame.
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::{Duration, Instant},
};

pub(super) struct ReplyReader {
    inner: BufReader<TcpStream>,
    deadline: Instant,
    write_limit: Duration,
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "浏览器响应超时"))
}

impl ReplyReader {
    pub(super) fn connect(port: u16, timeout: Duration) -> io::Result<Self> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let socket =
            TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), remaining(deadline)?)?;
        socket.set_write_timeout(Some(timeout))?;
        socket.set_nodelay(true)?;
        Ok(Self {
            inner: BufReader::new(socket),
            deadline,
            write_limit: timeout,
        })
    }

    pub(super) fn get_mut(&mut self) -> &mut TcpStream {
        self.inner.get_mut()
    }
    pub(super) fn get_ref(&self) -> &TcpStream {
        self.inner.get_ref()
    }

    pub(super) fn read_until_deadline(&mut self, at: Instant) {
        self.deadline = at;
    }

    pub(super) fn send_packet(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        let deadline = Instant::now()
            .checked_add(self.write_limit)
            .ok_or(io::ErrorKind::InvalidInput)?;
        while !bytes.is_empty() {
            let socket = self.get_mut();
            socket.set_write_timeout(Some(remaining(deadline)?))?;
            match socket.write(bytes) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn arm(&self) -> io::Result<()> {
        if self.inner.buffer().is_empty() {
            self.get_ref()
                .set_read_timeout(Some(remaining(self.deadline)?))?;
        }
        Ok(())
    }
}

impl Read for ReplyReader {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        self.arm()?;
        self.inner.read(data)
    }
}

impl BufRead for ReplyReader {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.arm()?;
        self.inner.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.inner.consume(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_reply_does_not_renew_the_deadline() -> io::Result<()> {
        let server = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut reader = ReplyReader::connect(server.local_addr()?.port(), Duration::from_secs(2))?;
        let (mut peer, _) = server.accept()?;
        peer.write_all(b"a")?;
        reader.read_exact(&mut [0; 1])?;
        reader.read_until_deadline(Instant::now());
        peer.write_all(b"b")?;
        assert_eq!(
            reader.read_exact(&mut [0; 1]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        Ok(())
    }
}
