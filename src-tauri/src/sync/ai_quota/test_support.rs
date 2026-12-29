use super::account::account;
use super::types::INVALID;
use super::types::Result;
use crate::core::context::AppState;
use serde_json::json;

#[cfg(test)]
pub(super) fn record_attempt(
    state: &AppState,
    id: &str,
    failover: bool,
    start: std::time::Instant,
) {
    let ms = start.elapsed().as_millis().clamp(1, u32::MAX as u128) as u64;
    let _ = state.sync.ai.metrics(state, "quota_updated", |p| {
        let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
        a.usage.requests = a.usage.requests.saturating_add(1);
        a.usage.latency_sum = a.usage.latency_sum.saturating_add(ms);
        if failover {
            p.usage.failovers = p.usage.failovers.saturating_add(1);
            a.usage.failovers = a.usage.failovers.saturating_add(1)
        } else {
            p.usage.requests = p.usage.requests.saturating_add(1)
        }
        Ok(())
    });
}
#[cfg(test)]
pub(super) fn record_tokens(state: &AppState, id: &str, n: u64) {
    if n == 0 {
        return;
    }
    let _ = state.sync.ai.metrics(state, "quota_updated", |p| {
        let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
        a.usage.tokens = a.usage.tokens.saturating_add(n);
        p.usage.tokens = p.usage.tokens.saturating_add(n);
        Ok(())
    });
}

#[cfg(test)]
pub(in crate::sync) fn seed_for_tests(state: &AppState, key: &str, token: &str) -> Result<String> {
    let a = account(
        state,
        &json!({"name":"QA","apiKey":key,"mode":"api_key","provider":"openai","modelFilter":"gpt-"}),
    )?;
    let id = a.id.clone();
    state.sync.ai.change(state, "quota_updated", |p| {
        p.accounts.push(a);
        p.token = token.to_owned();
        Ok(id)
    })
}

use super::http::client;
use super::listener::serve;
use crate::core::RecoverLock;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub(super) const TOKEN: &str = "test-only-gateway-secret";
pub(super) const KEYS: [&str; 2] = ["test-first-credential", "test-second-credential"];

pub(super) fn json_reply(code: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {code} Mock\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

pub(super) struct GatewayTest {
    pub(super) state: Arc<AppState>,
    pub(super) ids: [String; 2],
    servers: [TcpListener; 2],
    url: String,
}
impl GatewayTest {
    pub(super) async fn start() -> Self {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root).unwrap();
        let bind = || TcpListener::bind(("127.0.0.1", 0));
        let listener = bind().await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let servers = [bind().await.unwrap(), bind().await.unwrap()];
        let radar = &state.sync.ai;
        let ids = [0, 1].map(|index| {
            let a = account(
                &state,
                &json!({
                    "provider":"openai_compatible", "mode":"api_key","apiKey":KEYS[index],
                    "name":format!("fixture {index}"), "priority":index + 1,
                    "baseUrl":format!("http://{}",servers[index].local_addr().unwrap())
                }),
            )
            .unwrap();
            let id = a.id.clone();
            radar.pool.write().or_recover().accounts.push(a);
            id
        });
        {
            let mut p = radar.pool.write().or_recover();
            p.token = TOKEN.into();
            p.port = port;
            p.active = ids[0].clone();
        }
        *radar.listener.lock().or_recover() =
            Some(tokio::spawn(serve(Arc::downgrade(&state), listener)));
        Self {
            state,
            ids,
            servers,
            url: format!("http://127.0.0.1:{port}/v1/models"),
        }
    }

    pub(super) async fn accept(&self, index: usize) -> TcpStream {
        let (mut socket, _) =
            tokio::time::timeout(Duration::from_secs(6), self.servers[index].accept())
                .await
                .unwrap()
                .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") && request.len() < 8192 {
            request.push(socket.read_u8().await.unwrap());
        }
        let text = String::from_utf8(request).unwrap();
        assert!(text.starts_with("GET /v1/models ") && text.contains(KEYS[index]));
        assert!(!text.contains(TOKEN));
        socket
    }

    pub(super) async fn respond(&self, index: usize, reply: String) {
        let mut socket = self.accept(index).await;
        // Dropping after the request simulates an upstream connection failure.
        if !reply.is_empty() {
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    }
    pub(super) async fn get(&self) -> reqwest::Response {
        client()
            .unwrap()
            .get(&self.url)
            .bearer_auth(TOKEN)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .unwrap()
    }
    pub(super) async fn failover(&self, reply: String) {
        let (response, (), ()) = tokio::join!(
            self.get(),
            self.respond(0, reply),
            self.respond(1, json_reply(200, r#"{"ok":true}"#))
        );
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["x-luma-account-id"], self.ids[1]);
        assert_eq!(response.headers()["x-luma-failover-count"], "1");
        assert_eq!(
            response.json::<serde_json::Value>().await.unwrap(),
            json!({"ok":true})
        );
    }
    pub(super) fn expire_first(&self) {
        let mut p = self.state.sync.ai.pool.write().or_recover();
        assert_eq!(p.accounts[0].status, "cooldown");
        p.active = self.ids[0].clone();
        p.accounts[0].cooldown = crate::core::model::now_ms() - 1;
    }
    pub(super) async fn close(self) {
        let root = self.state.data_dir.clone();
        self.state.stop_and_flush();
        drop(self);
        tokio::task::yield_now().await;
        let _ = std::fs::remove_dir_all(root);
    }
}
