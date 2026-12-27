use super::errors::build_friendly_http_502;
use super::limits::BAD_GATEWAY;
use super::session::FailContext;
use super::session::serve;
use super::state::Session;
use super::state::State;
use crate::core::RecoverLock;
use std::io::ErrorKind;
use std::io::Write;
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::Duration;

impl State {
    pub(super) fn accept(self: Arc<Self>, listener: TcpListener) {
        while !self.stopped.load(Relaxed) {
            let client = match listener.accept() {
                Ok((socket, _)) => socket,
                Err(_) => {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
            };
            static TOTAL: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(512);
            let Ok(global) = TOTAL.try_acquire() else {
                continue;
            };
            let Ok(permit) = self.slots.clone().try_acquire_owned() else {
                continue;
            };
            let Ok(client) = self.track(client) else {
                break;
            };
            let state = self.clone();
            self.traffic.connections.fetch_add(1, Relaxed);
            self.traffic.active.fetch_add(1, Relaxed);
            let session = Session {
                state: state.clone(),
                client: client.clone(),
                _global: global,
                _local: permit,
            };
            let worker = thread::Builder::new()
                .stack_size(512 * 1024)
                .name("proxy-session".into())
                .spawn(move || {
                    let mut replied = false;
                    let mut fail_ctx = FailContext::default();
                    if let Err(e) = serve(&client, &state, &mut replied, &mut fail_ctx, session)
                        && !state.stopped.load(Relaxed)
                        && !replied
                    {
                        let reason = match e.kind() {
                            ErrorKind::PermissionDenied => "代理认证失败",
                            ErrorKind::TimedOut | ErrorKind::WouldBlock => "代理连接超时",
                            ErrorKind::InvalidData => "无效的代理请求或响应",
                            _ => "代理连接或握手失败",
                        };
                        *state.last_error.lock().or_recover() = reason;
                        if fail_ctx.is_plain_get && !fail_ctx.host.is_empty() {
                            let body =
                                build_friendly_http_502(&fail_ctx.host, reason, fail_ctx.is_direct);
                            let _ = (&*client).write_all(&body);
                        } else {
                            let _ = (&*client).write_all(BAD_GATEWAY);
                        }
                    }
                });
            if worker.is_err() {
                *self.last_error.lock().or_recover() = "无法创建代理连接线程";
            }
        }
    }
}
