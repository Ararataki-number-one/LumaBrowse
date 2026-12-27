use super::route::Route;
use crate::browser::dashboard::DashboardServerContext;
use crate::core::RecoverLock;
use std::io;
use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Default)]
pub(super) struct Traffic {
    pub(super) connections: AtomicU64,
    pub(super) active: AtomicU64,
    pub(super) up: AtomicU64,
    pub(super) down: AtomicU64,
}

pub(super) struct State {
    pub(super) slots: Arc<tokio::sync::Semaphore>,
    pub(super) port: u16,
    pub(super) route: Mutex<Arc<Route>>,
    pub(super) dashboard: Mutex<Option<DashboardServerContext>>,
    pub(super) stopped: AtomicBool,
    pub(super) traffic: Traffic,
    pub(super) last_error: Mutex<&'static str>,
    pub(super) sockets: Mutex<Vec<Weak<TcpStream>>>,
}

impl State {
    pub(super) fn track(&self, socket: TcpStream) -> io::Result<Arc<TcpStream>> {
        let mut sockets = self.sockets.lock().or_recover();
        if self.stopped.load(Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        let socket = Arc::new(socket);
        sockets.retain(|s| s.strong_count() > 0);
        sockets.push(Arc::downgrade(&socket));
        Ok(socket)
    }
}
pub(super) struct Session {
    pub(super) state: Arc<State>,
    pub(super) client: Arc<TcpStream>,
    pub(super) _global: tokio::sync::SemaphorePermit<'static>,
    pub(super) _local: tokio::sync::OwnedSemaphorePermit,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.state.traffic.active.fetch_sub(1, Relaxed);
    }
}
