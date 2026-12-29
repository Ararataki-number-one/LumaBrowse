use super::cooldown::AccountOutcome;
use super::cooldown::NETWORK_SWITCH;
use super::http::client;
use super::provider::probe;
use super::types::NETWORK;
use super::types::Result;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use futures_util::StreamExt;
use futures_util::stream;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

pub(super) async fn refresh(state: &Arc<AppState>, id: &str) -> Result<()> {
    let radar = &state.sync.ai;
    let _lock = radar.probing.try_lock().map_err(|_| "正在检测")?;
    let batch: Vec<_> = radar
        .pool
        .read()
        .or_recover()
        .accounts
        .iter()
        .filter(|a| {
            a.enabled
                && !a.web()
                && (id.is_empty() || a.id == id)
                && a.retry_until <= now_ms()
                && a.cooldown <= now_ms()
                && now_ms() - a.checked > 2000
        })
        .cloned()
        .collect();
    if batch.is_empty() {
        return Ok(());
    }
    if radar.probe_client.get().is_none() {
        let _ = radar.probe_client.set(client()?);
    }
    let http = radar.probe_client.get().ok_or(NETWORK)?;
    let results: Vec<_> = stream::iter(batch.into_iter().filter_map(|mut a| {
        let lease = radar.claim(&a.id)?;
        let http = http.clone();
        Some(async move {
            let generation = a.generation;
            if let Err(e) = timeout(Duration::from_secs(15), probe(&http, &mut a))
                .await
                .unwrap_or(Err(NETWORK))
            {
                if e == NETWORK {
                    a.transient(NETWORK_SWITCH, None);
                } else {
                    a.status = "error".into();
                    a.error = e.into();
                }
            }
            a.checked = now_ms();
            a.generation = generation;
            (a, lease)
        })
    }))
    .buffer_unordered(4)
    .collect()
    .await;
    radar.change(state, "quota_updated", |p| {
        for (a, _lease) in results {
            if let Some(saved) = p.accounts.iter_mut().find(|x| x.id == a.id) {
                AccountOutcome {
                    observed: &a,
                    probe: true,
                }
                .merge(saved)
            }
        }
        Ok(())
    })
}
