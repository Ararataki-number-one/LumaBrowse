//! Run cloud commands under the operation permit and bind restores to a preview.

use super::{
    backup::pack,
    client::CloudSyncClient,
    config::{Config, read, reveal},
    contract::{Action, INVALID, IO, LOCK, Result},
    progress::APPLYING,
    restore::restore,
    signing::sha,
};
use crate::core::{RecoverLock, context::AppState, model::now_ms};
use crate::sync::{ai_quota, payload::decrypt_lpenv_bundle};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) async fn execute(
    state: Arc<AppState>,
    config: &Config,
    action: Action,
    preview: &mut Option<String>,
) -> Result<Value> {
    let client = CloudSyncClient::new(config)?;
    if matches!(action, Action::Test) {
        client.test().await?;
        return Ok(json!({"ok":true}));
    }
    let pass = reveal(&config.pass)?;
    if pass.trim().is_empty() {
        return Err("请设置 age 加密口令");
    }
    let include_ai = config.settings.include_ai_pool;
    if matches!(action, Action::Push) {
        let (data, stats) = tokio::task::spawn_blocking(move || pack(&state, &pass, include_ai))
            .await
            .map_err(|_| IO)??;
        let manifest = client.publish(data, &stats).await?;
        *preview = None;
        return Ok(json!({"manifest":manifest,"stats":stats}));
    }
    let head = client.pointer().await?.ok_or("未找到可用的云端备份")?;
    let m = serde_json::from_slice(&head.bytes).map_err(|_| INVALID)?;
    let (snapshot, data, fallback) = client.fetch_snapshot(&m).await?;
    let is_preview = matches!(action, Action::Preview);
    let ticket = format!("{}:{}", sha(&head.bytes), snapshot.digest);
    if !is_preview && preview.as_ref() != Some(&ticket) {
        return Err("快照已变更，请重新预览");
    }
    let mut result = tokio::task::spawn_blocking(move || {
        let b = decrypt_lpenv_bundle(&data, Some(&pass), None).map_err(|_| LOCK)?;
        let pool = if include_ai {
            b.ai_quota_pool
                .as_ref()
                .map(|sealed| ai_quota::open_pool(sealed, &pass))
                .transpose()?
        } else {
            None
        };
        let present = b.ai_quota_pool.is_some();
        APPLYING.set(true);
        let count = pool.as_ref().map_or(0, Vec::len);
        let result = restore(&state, b, action, pool).map(|mut v| {
            v["hasAiPool"] = json!(present);
            v["aiPoolCount"] = json!(count);
            v
        });
        APPLYING.set(false);
        result
    })
    .await
    .map_err(|_| IO)??;
    if is_preview {
        *preview = Some(ticket)
    } else if result["status"] == "Committed" || result["status"] == "Partial" {
        *preview = None;
    }
    result["snapshotSha256"] = json!(snapshot.digest);
    result["fallback"] = json!(fallback);
    result["snapshotPath"] = json!(snapshot.path);
    Ok(result)
}
pub async fn run(state: Arc<AppState>, action: Action) -> Result<Value> {
    let _operation = state
        .sync
        .cloud_operations
        .acquire()
        .await
        .map_err(|_| IO)?;
    let mut preview = state.sync.cloud.lock().await.clone();
    let mut c = read(&state.data_dir)?;
    let dir = match action {
        Action::Push => "push",
        Action::Restore(..) => "pull",
        _ => "",
    };
    let generation = state
        .sync
        .auto_cloud
        .progress
        .lock()
        .or_recover()
        .local_generation;
    let result = execute(state.clone(), &c, action, &mut preview).await;
    *state.sync.cloud.lock().await = preview;
    c.last_error = result.as_ref().err().copied().unwrap_or_default().into();
    if let Ok(v) = &result
        && !dir.is_empty()
        && (dir == "push" || matches!(v["status"].as_str(), Some("Committed" | "Partial")))
    {
        c.last_direction = dir.into();
        c.last_sync_at_ms = now_ms();
        c.last_snapshot_sha256 = v["snapshotSha256"]
            .as_str()
            .or_else(|| v["manifest"]["snapshotSha256"].as_str())
            .unwrap_or_default()
            .into();
        state.sync.auto_cloud.update(|p| {
            p.confirmed(
                (dir == "push").then_some(generation),
                c.last_snapshot_sha256.clone(),
            )
        });
    }
    if c.persist(&state.data_dir).is_err() {
        if let Ok(mut v) = result {
            v["metadataWarning"] = json!(IO);
            return Ok(v);
        }
        return Err(IO);
    }
    result
}
