//! Collect opted-in profile, vault and workbench data into an encrypted bundle.

use super::contract::{IO, Result};
use crate::core::{RecoverLock, context::AppState, model::now_ms};
use crate::sync::{
    ai_quota,
    payload::{
        BUNDLE_SCHEMA_V2, EnvironmentBudget, LpenvBundle, MAX_LPENV_BYTES, PullModules,
        SyncedVaultEntry, account_to_synced_vault, build_env_payload, bundle_bytes,
        encrypt_lpenv_json,
    },
    rpc::harvest_profile_cookies_and_tabs,
    workbench_sync::build_local_workbench_sync_payload,
};
use serde_json::{Value, json};
use zeroize::Zeroizing;

// PocketChat limits decompressed cloud JSON to 32 MiB. Keep old snapshots readable.

pub(super) const CLOUD_TOO_LARGE: &str =
    "云快照原始数据超过手机可恢复的 32 MiB 上限，请减少同步环境后重试";

pub(super) fn cloud_json(bundle: &LpenvBundle) -> Result<Zeroizing<Vec<u8>>> {
    bundle_bytes(bundle).map_err(|_| CLOUD_TOO_LARGE)
}
pub(super) fn pack(state: &AppState, pass: &str, include_ai: bool) -> Result<(Vec<u8>, Value)> {
    let ids: Vec<_> = state
        .library
        .read()
        .or_recover()
        .profiles
        .iter()
        .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
        .map(|p| p.id)
        .collect();
    let mut environments = Vec::new();
    let mut budget = EnvironmentBudget::default();
    for id in ids {
        let (_, cookies, tabs) = harvest_profile_cookies_and_tabs(state, id);
        let lib = state.library.read().or_recover();
        let p = lib.get(id).map_err(|_| IO)?;
        if p.sync_to_phone && !p.archived && p.trashed == 0 {
            let env = build_env_payload(&lib, p, &cookies, &tabs, PullModules::all());
            drop(lib);
            budget.account(&env).map_err(|_| CLOUD_TOO_LARGE)?;
            environments.push(env);
        }
    }
    let wb = build_local_workbench_sync_payload(state).map_err(|_| IO)?;
    let mut stats = json!({"environments":environments.len(),"memos":wb.memos.len(),"cloudBookmarks":wb.cloud_bookmarks.len(),"webTools":wb.web_tools.len()});
    let vault =
        {
            let lib = state.library.read().or_recover();
            let mut entries: Vec<_> = lib
                .accounts
                .iter()
                .filter(|a| a.profile_id == 0)
                .map(account_to_synced_vault)
                .collect();
            entries.extend(lib.deleted_accounts.iter().map(|(id, &updated_at_ms)| {
                SyncedVaultEntry {
                    id: id.clone(),
                    updated_at_ms,
                    deleted: true,
                    ..Default::default()
                }
            }));
            entries
        };
    let (ai_quota_pool, count) = if include_ai {
        let (sealed, n) = ai_quota::seal_pool(state, pass)?;
        (Some(sealed), n)
    } else {
        (None, 0)
    };
    stats["vaultCount"] = json!(vault.len());
    stats["aiQuotaCount"] = json!(count);
    stats["nodeId"] = json!(
        state
            .sync
            .current_node()
            .map(|n| n.node_id().to_string())
            .unwrap_or_default()
    );
    let bundle = LpenvBundle {
        ai_quota_pool,
        vault,
        schema: BUNDLE_SCHEMA_V2.into(),
        exported_at_ms: now_ms(),
        environments,
        workbench: Some(wb),
    };
    let data = encrypt_lpenv_json(&cloud_json(&bundle)?, Some(pass.trim()), None, false)
        .map_err(|_| "加密失败，请检查口令及快照大小")?;
    if data.len() > MAX_LPENV_BYTES {
        return Err("快照超过大小上限");
    }
    Ok((data, stats))
}
