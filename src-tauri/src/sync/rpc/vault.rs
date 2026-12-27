use super::dto::VaultSyncParams;
use super::session_io::emit_sync_updated;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::node::RpcResponse;
use crate::sync::payload::SyncedVaultEntry;
use crate::sync::payload::account_to_synced_vault;
use crate::sync::payload::merge_vault_entries;
use serde_json::Value;
use serde_json::json;

pub(super) fn handle_vault_sync(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: String,
    params: Value,
) -> RpcResponse {
    let parsed: VaultSyncParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(e) => return RpcResponse::err(id, "invalid_params", e.to_string()),
    };
    let since_ms = parsed.since_ms.unwrap_or(0);

    let (stats, server_items, server_now_ms) = {
        let Ok(mut lib) = state.library.write() else {
            return RpcResponse::err(id, "internal_error", "library lock poisoned");
        };
        let stats = merge_vault_entries(&mut lib, &parsed.items, None);
        let server_now_ms = now_ms();

        let mut out: Vec<SyncedVaultEntry> = lib
            .accounts
            .iter()
            .filter(|a| since_ms <= 0 || a.effective_updated_ms() >= since_ms)
            .map(account_to_synced_vault)
            .collect();

        for (del_id, &del_ms) in &lib.deleted_accounts {
            if since_ms <= 0 || del_ms >= since_ms {
                out.push(SyncedVaultEntry {
                    id: del_id.clone(),
                    updated_at_ms: del_ms,
                    deleted: true,
                    ..Default::default()
                });
            }
        }
        (stats, out, server_now_ms)
    };

    if stats.added > 0 || stats.updated > 0 || stats.deleted > 0 || stats.conflicts > 0 {
        if let Err(e) = state.persist() {
            return RpcResponse::err(id, "persist_failed", e.to_string());
        }
        emit_sync_updated(emitter, "sync_vault");
    }

    RpcResponse::ok(
        id,
        json!({
            "serverNowMs": server_now_ms,
            "items": server_items,
            "stats": stats,
        }),
    )
}
