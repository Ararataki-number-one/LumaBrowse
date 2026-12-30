//! Loopback listener, bounded connection tasks and coordinated shutdown.

use super::{
    actions::ApiRequest,
    auth::{Token, valid_token},
    http::serve,
};
use crate::core::{RecoverLock, vault::Result};
use std::{
    net::{Ipv4Addr, TcpListener},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub struct ControlServer {
    port: u16,
    token: Arc<Token>,
    stop: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
    shutdown: Arc<tokio::sync::Notify>,
}

impl ControlServer {
    pub fn start<F: Fn(ApiRequest) + Send + Sync + 'static>(
        port: u16,
        token: String,
        dispatch: F,
    ) -> Result<Self> {
        if !valid_token(&token) {
            return Err("本机控制接口需要有效令牌".into());
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = Arc::new(Token::new(token));
        let stop = Arc::new(AtomicBool::new(false));
        let (key, stopping) = (token.clone(), stop.clone());
        // Wait for socket readiness rather than polling every 15 ms. Keep the
        // eight-client limit. Only application dispatch needs blocking workers.
        let shutdown = Arc::new(tokio::sync::Notify::new());
        let wake = shutdown.clone();
        let (ready, started) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("control-api".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let listener = match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => listener,
                        Err(e) => {
                            let _ = ready.send(Err(e));
                            return;
                        }
                    };
                    if ready.send(Ok(())).is_err() {
                        return;
                    }
                    let dispatch = Arc::new(dispatch);
                    const CLIENTS: usize = 8;
                    let workers = Arc::new(tokio::sync::Semaphore::new(CLIENTS));
                    let mut tasks = tokio::task::JoinSet::<()>::new();
                    while !stopping.load(Ordering::Acquire) {
                        tokio::select! {
                            _ = wake.notified() => break,
                            _ = tasks.join_next(), if !tasks.is_empty() => {}
                            accepted = listener.accept(), if tasks.len() < CLIENTS => {
                                let Ok((stream, _)) = accepted else {
                                    tokio::time::sleep(Duration::from_millis(50)).await;
                                    continue;
                                };
                                let (key, stop, dispatch) =
                                    (key.clone(), stopping.clone(), dispatch.clone());
                                let workers = workers.clone();
                                tasks.spawn(async move {
                                    let _ = serve(stream, port, key, stop, dispatch, workers).await;
                                });
                            }
                        }
                    }
                    drop(listener);
                    tasks.shutdown().await;
                });
            })?;
        started.recv()??;
        Ok(Self {
            port,
            token,
            stop,
            worker: Mutex::new(Some(worker)),
            shutdown,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn set_token(&self, token: String) -> Result<()> {
        self.token.replace(token)
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        let worker = self.worker.lock().or_recover().take();
        if let Some(worker) = worker {
            self.shutdown.notify_one();
            let _ = worker.join();
        }
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
