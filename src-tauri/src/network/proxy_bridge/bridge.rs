use super::limits::LOCAL;
use super::route::BridgeSnapshot;
use super::route::Route;
use super::route::Upstream;
use super::rules::{NetworkLogEntry, RuleSet};
use super::state::State;
use super::state::Traffic;
use crate::browser::dashboard;
use crate::browser::dashboard::DashboardServerContext;
use crate::core::RecoverLock;
use crate::core::vault::Result;
use std::collections::VecDeque;
use std::net::Shutdown;
use std::net::TcpListener;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;

pub struct ProxyBridge {
    pub(super) state: Arc<State>,
    pub(super) listener: Mutex<Option<JoinHandle<()>>>,
}

impl ProxyBridge {
    pub fn start(proxy_str: &str) -> Result<Self> {
        let route = Route::parse(proxy_str)?;
        let listener = TcpListener::bind((LOCAL, 0))?;
        let state = Arc::new(State {
            slots: Arc::new(tokio::sync::Semaphore::new(128)),
            port: listener.local_addr()?.port(),
            route: Mutex::new(route),
            rules: Mutex::new(Arc::new(RuleSet::default())),
            logs: Mutex::new(VecDeque::new()),
            next_log_id: AtomicU64::new(0),
            dashboard: Mutex::new(None),
            stopped: AtomicBool::new(false),
            traffic: Traffic::default(),
            last_error: Mutex::new(""),
            sockets: Mutex::new(Vec::new()),
        });
        let acceptor = state.clone();
        let handle = thread::Builder::new()
            .name("proxy-listener".into())
            .spawn(move || acceptor.accept(listener))?;
        Ok(Self {
            state,
            listener: Mutex::new(Some(handle)),
        })
    }

    pub fn port(&self) -> u16 {
        self.state.port
    }

    pub fn local_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port())
    }

    pub fn set_rules(&self, rules: RuleSet) {
        *self.state.rules.lock().or_recover() = Arc::new(rules);
    }

    pub fn network_logs(&self) -> Vec<NetworkLogEntry> {
        self.state
            .logs
            .lock()
            .or_recover()
            .iter()
            .cloned()
            .collect()
    }

    pub fn clear_network_logs(&self) {
        self.state.logs.lock().or_recover().clear();
    }

    pub fn set_upstream(&self, proxy_str: &str) -> Result<()> {
        let route = Route::parse(proxy_str)?;
        let mut current = self.state.route.lock().or_recover();
        *current = route;
        *self.state.last_error.lock().or_recover() = "";
        if let Some(ref ctx) = *self.state.dashboard.lock().or_recover() {
            let (mode, masked) = dashboard::masked_proxy_summary(proxy_str);
            ctx.update_proxy_summary(mode, masked);
        }
        Ok(())
    }

    /// Attaches a per-launch token-gated startup dashboard (`工作台`) served strictly on this
    /// bridge's own loopback port, returning its full launch URL.
    pub fn attach_dashboard(&self, ctx: DashboardServerContext) -> String {
        let token = ctx.token.clone();
        *self.state.dashboard.lock().or_recover() = Some(ctx);
        format!("http://127.0.0.1:{}/dashboard.html?t={token}", self.port())
    }

    /// Check the hot counters without locking the route or copying any strings.
    pub(crate) fn traffic_counters(&self) -> (u64, u64, u64, u64) {
        let t = &self.state.traffic;
        (
            t.up.load(Relaxed),
            t.down.load(Relaxed),
            t.active.load(Relaxed),
            t.connections.load(Relaxed),
        )
    }

    pub fn snapshot(&self) -> BridgeSnapshot {
        let route = self.state.route.lock().or_recover();
        let t = &self.state.traffic;
        BridgeSnapshot {
            port: self.port(),
            mode: match route.upstream {
                Upstream::Direct => "direct",
                Upstream::Http { .. } => "http",
                Upstream::Socks5 { .. } => "socks5",
            }
            .into(),
            target: route.target.clone(),
            connections: t.connections.load(Relaxed),
            active: t.active.load(Relaxed),
            bytes_up: t.up.load(Relaxed),
            bytes_down: t.down.load(Relaxed),
            blocked_count: t.blocked.load(Relaxed),
            mocked_count: t.mocked.load(Relaxed),
            host_mapped_count: t.host_mapped.load(Relaxed),
            last_error: self.state.last_error.lock().or_recover().to_string(),
        }
    }

    pub fn shutdown(&self) {
        let mut listener = self.listener.lock().or_recover();
        if let Some(handle) = listener.take() {
            self.state.stopped.store(true, Relaxed);
            for socket in self
                .state
                .sockets
                .lock()
                .or_recover()
                .drain(..)
                .filter_map(|s| s.upgrade())
            {
                let _ = socket.shutdown(Shutdown::Both);
            }
            let _ = TcpStream::connect_timeout(
                &(LOCAL, self.port()).into(),
                Duration::from_millis(500),
            );
            let _ = handle.join();
        }
    }
}

impl Drop for ProxyBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}
