use super::gateway::gateway;
use super::http::client;
use crate::core::context::AppState;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use std::convert::Infallible;
use std::sync::Weak;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::time::timeout;

pub(super) async fn serve(state: Weak<AppState>, listener: TcpListener) {
    let Ok(http) = client() else { return };
    static GATEWAY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
    let mut workers = tokio::task::JoinSet::new();
    while let Ok((socket, _)) = listener.accept().await {
        while workers.try_join_next().is_some() {}
        let Ok(permit) = GATEWAY.try_acquire() else {
            continue;
        };
        let Some(owner) = state.upgrade() else { break };
        let client = http.clone();
        workers.spawn(async move {
            let _permit = permit;
            let activity = crate::network::idle::Activity::new();
            let service = service_fn(move |req| {
                let s = owner.clone();
                let http = client.clone();
                async move { Ok::<_, Infallible>(gateway(s, req, http).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .max_headers(64)
                .header_read_timeout(Duration::from_secs(15))
                .timer(hyper_util::rt::TokioTimer::new())
                .serve_connection(TokioIo::new(activity.track(socket)), service);
            tokio::select! {
                _=activity.idle(Duration::from_secs(100))=>{},
                _=timeout(Duration::from_secs(320),conn)=>{}
            }
        });
    }
}
