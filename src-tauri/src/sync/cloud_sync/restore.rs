//! Preview merges or stage and commit a selected generation.

use super::contract::{Action, MERGE, Result};
use crate::core::{RecoverLock, context::AppState};
use crate::sync::{
    ai_quota,
    payload::{LpenvBundle, commit_lpenv_bundle, merge_vault_entries, preview_lpenv_bundle},
    workbench_sync::{plan_merge, simulate_merge},
};
use serde_json::{Value, json};

pub(super) fn restore(
    state: &AppState,
    mut bundle: LpenvBundle,
    action: Action,
    entries: Option<Vec<ai_quota::SensitiveJson>>,
) -> Result<Value> {
    let wb = bundle.workbench.take().unwrap_or_default();
    if let Action::Restore(selected, include) = action {
        use crate::{
            browser::{cdp, cookies},
            core::storage::RestorePlan,
        };
        let id = uuid::Uuid::new_v4().to_string();
        // Global order for durable writers: library, board, AI, cookie stripes, redb.
        // Readers retain the old committed state until all file replacements succeed.
        let writers = (state.writer.reserve(), state.board_writer.reserve());
        let library = state.library.reserve();
        let board = state.workbench.reserve();
        let pool = state.sync.ai.pool.reserve();
        let mut next = state.library.read().map_err(|_| MERGE)?.clone();
        let mut next_board = state.workbench.read().map_err(|_| MERGE)?.clone();
        let mut next_pool = state.sync.ai.pool.read().map_err(|_| MERGE)?.clone();
        let mut plan = RestorePlan {
            id: id.clone(),
            files: vec![],
        };
        if selected
            .iter()
            .any(|s| !bundle.environments.iter().any(|p| &p.sync_uuid == s))
        {
            return Err(MERGE);
        }
        bundle
            .environments
            .retain(|p| selected.contains(&p.sync_uuid));
        let (report, batches) = commit_lpenv_bundle(&mut next, &bundle, &[]).map_err(|_| MERGE)?;
        let vault = merge_vault_entries(&mut next, &bundle.vault, None);
        let stats = if include {
            let (response, metadata) =
                plan_merge(&state.data_dir, &mut next_board, wb).map_err(|_| MERGE)?;
            plan.add("workbench_sync_state.json".into(), metadata)
                .map_err(|_| MERGE)?;
            plan.add(
                "workbench_state.json".into(),
                next_board.storage_bytes().map_err(|_| MERGE)?,
            )
            .map_err(|_| MERGE)?;
            response.stats
        } else {
            Default::default()
        };
        let added = if let Some(entries) = entries {
            let added = ai_quota::plan_pool(&next, &mut next_pool, entries)?;
            if added > 0 {
                plan.add("quota_pool.dpapi".into(), next_pool.encoded()?)
                    .map_err(|_| MERGE)?;
            }
            added
        } else {
            0
        };
        let guards = cookies::lock_queues(batches.iter().map(|(id, _)| *id));
        let mut seen = std::collections::HashSet::new();
        for (pid, items) in &batches {
            if items.is_empty() {
                continue;
            }
            if !seen.insert(*pid) {
                return Err(MERGE);
            }
            let (bytes, r) = cookies::prepare(&state.data_dir, *pid, items).map_err(|_| MERGE)?;
            if r.count() != items.len() {
                return Err("Cookie 容量或格式不符，恢复未提交");
            }
            plan.add(format!("pending_cookies/{pid}.dpapi"), bytes)
                .map_err(|_| MERGE)?;
        }
        let status = state
            .storage
            .with(|db| db.commit_restore(&next, plan, None))
            .map_err(|_| MERGE)?;
        if status != "Committed" {
            return Ok(json!({"restoreId":id,"status":status}));
        }
        {
            let mut lib = library.write();
            let mut wb = board.write();
            let mut quota = pool.write();
            *lib = next;
            *wb = next_board;
            *quota = next_pool;
        }
        drop((guards, pool, board, library));
        let lib = state.library.read().or_recover().clone();
        let wb = state.workbench.read().or_recover().clone();
        state.sync.auto_cloud.library_changed(&lib);
        state.sync.auto_cloud.board_changed(&wb);
        drop(writers);
        // Browser I/O happens after durable commit. A failed live write stays
        // encrypted in the queue and retries independently of conflict merges.
        let mut pending = 0;
        for pid in seen {
            let port = state
                .sessions
                .lock()
                .or_recover()
                .get(&pid)
                .and_then(|s| s.cdp_port);
            if let Some(port) = port
                && cookies::deliver(&state.data_dir, pid, |items| cdp::set_cookies(port, items))
                    .is_err()
            {
                pending += 1;
            }
        }
        if pending > 0 {
            let _ = state.storage.with(|db| db.mark_partial(&id));
        }
        Ok(
            json!({"restoreId":id,"status":if pending>0{"Partial"}else{"Committed"},"pendingProfiles":pending,"profiles":report,"workbench":stats,"vault":vault,"aiPoolAdded":added}),
        )
    } else {
        let mut profiles = preview_lpenv_bundle(&state.library.read().or_recover(), &bundle);
        for e in &mut profiles.environments {
            e.name = crate::core::validation::public_label(&e.name).to_owned();
            e.group.clear();
            e.existing_name = None;
        }
        let totals = json!({"memos":wb.memos.len(),"cloudBookmarks":wb.cloud_bookmarks.len(),"webTools":wb.web_tools.len()});
        let changes = simulate_merge(state, wb).map_err(|_| MERGE)?;
        let mut scratch = state.library.read().or_recover().clone();
        let vault = merge_vault_entries(&mut scratch, &bundle.vault, None);
        Ok(
            json!({"profiles":profiles,"workbench":totals,"changes":changes,"vaultCount":bundle.vault.len(),"vault":vault}),
        )
    }
}
