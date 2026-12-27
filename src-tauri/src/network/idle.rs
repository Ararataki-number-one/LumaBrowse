//! Duplex idle deadline. Only successful non-empty I/O counts as progress.
//! One timer covers both directions, including a blocked write after a FIN.
use crate::core::RecoverLock;
use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::{Instant, sleep_until},
};

#[derive(Clone)]
pub(crate) struct Activity(Arc<Mutex<Instant>>);
impl Activity {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }
    pub fn track<T>(&self, inner: T) -> Tracked<T> {
        Tracked {
            inner,
            activity: self.clone(),
        }
    }
    fn touch(&self) {
        *self.0.lock().or_recover() = Instant::now();
    }
    pub async fn idle(&self, limit: Duration) {
        loop {
            let deadline = *self.0.lock().or_recover() + limit;
            if deadline <= Instant::now() {
                return;
            }
            sleep_until(deadline).await;
        }
    }
}
pub(crate) struct Tracked<T> {
    inner: T,
    activity: Activity,
}
impl<T: AsyncRead + Unpin> AsyncRead for Tracked<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.activity.touch();
        }
        result
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for Tracked<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        if matches!(result,Poll::Ready(Ok(n)) if n>0) {
            self.activity.touch();
        }
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn idle_deadline_releases_stalled_writer_and_reader() {
        for write in [false, true] {
            let (socket, _peer) = tokio::io::duplex(1);
            let activity = Activity::new();
            let mut socket = activity.track(socket);
            tokio::select! {
                _=activity.idle(Duration::from_millis(30)) => {},
                _=async {if write {socket.write_all(&[1,2]).await.unwrap();}else{socket.read_u8().await.unwrap();}} => panic!("stalled operation completed"),
                _=tokio::time::sleep(Duration::from_secs(2))=>panic!("idle deadline missed")
            }
        }
    }
}
