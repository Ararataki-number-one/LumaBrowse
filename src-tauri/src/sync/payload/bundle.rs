use super::import::{apply_env_payload_to_existing_profile, create_profile_from_env_payload};
use super::types::{LpenvBundle, LpenvImportReport, LpenvPreviewEnv, LpenvPreviewReport};
use crate::browser::cookies::CookieItem;
use crate::core::model::Library;
use crate::sync::node::SyncResult;
use std::collections::HashSet;

/// Produces a non-destructive Diff preview for an `.lpenv` bundle against the local `Library`.
pub fn preview_lpenv_bundle(lib: &Library, bundle: &LpenvBundle) -> LpenvPreviewReport {
    let mut new_count = 0usize;
    let mut update_count = 0usize;
    let mut envs = Vec::with_capacity(bundle.environments.len());

    for env in &bundle.environments {
        let existing = lib.find_by_sync_uuid(&env.sync_uuid);
        let (action, existing_profile_id, existing_name, preserved) = match existing {
            Some(p) => {
                update_count += 1;
                (
                    "update".to_owned(),
                    Some(p.id),
                    Some(p.config.name.clone()),
                    true,
                )
            }
            None => {
                new_count += 1;
                ("new".to_owned(), None, None, false)
            }
        };

        envs.push(LpenvPreviewEnv {
            sync_uuid: env.sync_uuid.clone(),
            name: env.identity.name.clone(),
            group: env.identity.group.clone(),
            action,
            existing_profile_id,
            existing_name,
            cookie_count: env.cookies.len(),
            vault_count: env.vault.len(),
            bookmark_count: env.bookmarks.len(),
            tab_count: env.tabs.urls.len(),
            has_proxy: env.network.standard.is_some(),
            has_desktop_fingerprint: env.fingerprints.desktop.is_some(),
            has_mobile_fingerprint: env.fingerprints.mobile.is_some(),
            desktop_fingerprint_preserved: preserved,
        });
    }

    LpenvPreviewReport {
        schema: bundle.schema.clone(),
        exported_at_ms: bundle.exported_at_ms,
        total_environments: envs.len(),
        new_count,
        update_count,
        environments: envs,
    }
}

/// Staged cookies per imported profile `(profile_id, cookies)`.
pub type StagedProfileCookies = Vec<(u32, Vec<CookieItem>)>;

/// Applies selected environments from a decrypted `LpenvBundle` into `Library` and returns
/// `(LpenvImportReport, StagedProfileCookies)` for cookie staging/injection.
pub fn commit_lpenv_bundle(
    lib: &mut Library,
    bundle: &LpenvBundle,
    selected_uuids: &[String],
) -> SyncResult<(LpenvImportReport, StagedProfileCookies)> {
    if selected_uuids.len() > crate::core::limits::MAX_PROFILES
        || selected_uuids.iter().any(|id| id.len() > 128)
    {
        return Err("所选环境超出加密包限制".into());
    }
    let filter: HashSet<String> = selected_uuids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if !selected_uuids.is_empty()
        && (filter.is_empty()
            || filter.iter().any(|id| {
                !bundle
                    .environments
                    .iter()
                    .any(|env| env.sync_uuid.trim().eq_ignore_ascii_case(id))
            }))
    {
        return Err("所选环境不在当前加密包中，请重新预览".into());
    }

    let mut report = LpenvImportReport::default();
    let mut cookies_per_profile: Vec<(u32, Vec<CookieItem>)> = Vec::new();

    for env in &bundle.environments {
        if !filter.is_empty() && !filter.contains(&env.sync_uuid.trim().to_ascii_lowercase()) {
            continue;
        }
        if let Some(existing_id) = lib.find_by_sync_uuid(&env.sync_uuid).map(|p| p.id) {
            let (merge_summary, cookie_items) =
                apply_env_payload_to_existing_profile(lib, existing_id, env, false, false)?;
            report.updated_profiles += 1;
            report.bookmarks_added += merge_summary.bookmarks_added;
            report.vault.added += merge_summary.vault.added;
            report.vault.updated += merge_summary.vault.updated;
            report.vault.deleted += merge_summary.vault.deleted;
            report.vault.conflicts += merge_summary.vault.conflicts;
            report.vault.ignored_stale += merge_summary.vault.ignored_stale;
            report.profile_ids.push(existing_id);
            if !cookie_items.is_empty() {
                report.cookies_staged += cookie_items.len();
                cookies_per_profile.push((existing_id, cookie_items));
            }
        } else {
            let (new_id, cookie_items, bm_added, v_stats) =
                create_profile_from_env_payload(lib, env)?;
            report.created_profiles += 1;
            report.bookmarks_added += bm_added;
            report.vault.added += v_stats.added;
            report.vault.updated += v_stats.updated;
            report.vault.deleted += v_stats.deleted;
            report.vault.conflicts += v_stats.conflicts;
            report.vault.ignored_stale += v_stats.ignored_stale;
            report.profile_ids.push(new_id);
            if !cookie_items.is_empty() {
                report.cookies_staged += cookie_items.len();
                cookies_per_profile.push((new_id, cookie_items));
            }
        }
    }

    Ok((report, cookies_per_profile))
}
