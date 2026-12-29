use super::types::{CONFLICT_SUFFIX, SyncedVaultEntry, VaultMergeStats};
use crate::accounts::{PlatformAccount, decode_base32, extract_totp_secret};
use crate::core::model::{Library, label, new_sync_uuid, now, now_ms};
use crate::network::address::valid;
use crate::sync::node::SyncResult;

/// Extracts and normalizes a TOTP secret to uppercase whitespace-free Base32.
/// Returns `Ok(String::new())` for empty input.
pub fn normalize_totp_for_sync(raw: &str) -> SyncResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let cleaned = extract_totp_secret(trimmed)?;
    decode_base32(&cleaned)?;
    Ok(cleaned)
}

fn domain_from_url(url_str: &str) -> String {
    url::Url::parse(url_str)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_default()
}

fn make_conflict_title(base: &str) -> String {
    let clean = base.trim();
    if clean.ends_with(CONFLICT_SUFFIX) {
        return clean.chars().take(40).collect();
    }
    let suffix_chars = CONFLICT_SUFFIX.chars().count();
    let max_prefix = 40usize.saturating_sub(suffix_chars);
    let prefix: String = clean.chars().take(max_prefix).collect();
    format!("{prefix}{CONFLICT_SUFFIX}")
}

/// Converts a local `PlatformAccount` to cross-platform `SyncedVaultEntry`.
pub fn account_to_synced_vault(acc: &PlatformAccount) -> SyncedVaultEntry {
    let totp =
        normalize_totp_for_sync(&acc.totp_secret).unwrap_or_else(|_| acc.totp_secret.clone());
    SyncedVaultEntry {
        id: acc.id.clone(),
        title: acc.platform.clone(),
        url: acc.url.clone(),
        domain: domain_from_url(&acc.url),
        username: acc.username.clone(),
        password: acc.password.clone(),
        totp_secret: totp,
        note: acc.note.clone(),
        updated_at_ms: acc.effective_updated_ms(),
        deleted: false,
    }
}

/// Merges incoming vault/2FA entries into `Library` with tombstone & conflict-copy protection:
/// - `totpSecret` normalized to uppercase whitespace-free Base32
/// - `deleted: true` tombstones prevent resurrection of older versions
/// - On password/TOTP conflict for the same `id`, NEVER drops a secret: keeps newer entry as
///   primary and preserves older entry as `<title>（冲突副本）`!
pub fn merge_vault_entries(
    lib: &mut Library,
    incoming: &[SyncedVaultEntry],
    bind_profile_id: Option<u32>,
) -> VaultMergeStats {
    let mut stats = VaultMergeStats::default();
    let now_ts_ms = now_ms();

    for raw_entry in incoming {
        let id = raw_entry.id.trim().to_owned();
        if id.is_empty() {
            continue;
        }
        let incoming_ts_ms = if raw_entry.updated_at_ms > 0 {
            raw_entry.updated_at_ms
        } else {
            now_ts_ms
        };

        if raw_entry.deleted {
            let entry_tomb = lib
                .deleted_accounts
                .entry(id.clone())
                .or_insert(incoming_ts_ms);
            if incoming_ts_ms > *entry_tomb {
                *entry_tomb = incoming_ts_ms;
            }
            if let Some(pos) = lib.accounts.iter().position(|a| a.id == id) {
                if incoming_ts_ms >= lib.accounts[pos].effective_updated_ms() {
                    lib.accounts.remove(pos);
                    stats.deleted += 1;
                } else {
                    stats.ignored_stale += 1;
                }
            }
            continue;
        }

        // Tombstone guard: prevent resurrecting deleted accounts from older replicas.
        if let Some(&tomb_ms) = lib.deleted_accounts.get(&id)
            && tomb_ms >= incoming_ts_ms
        {
            stats.ignored_stale += 1;
            continue;
        }

        let clean_totp = normalize_totp_for_sync(&raw_entry.totp_secret).unwrap_or_default();
        let clean_title = label(
            if raw_entry.title.trim().is_empty() {
                if raw_entry.domain.trim().is_empty() {
                    "已同步账号"
                } else {
                    raw_entry.domain.trim()
                }
            } else {
                raw_entry.title.trim()
            },
            40,
            true,
        )
        .unwrap_or_else(|_| "已同步账号".to_owned());
        let clean_user = label(
            if raw_entry.username.trim().is_empty() {
                "unknown"
            } else {
                raw_entry.username.trim()
            },
            160,
            true,
        )
        .unwrap_or_else(|_| "unknown".to_owned());
        let clean_url = if !raw_entry.url.trim().is_empty() && valid(raw_entry.url.trim()) {
            raw_entry.url.trim().to_owned()
        } else if !raw_entry.domain.trim().is_empty() {
            let candidate = format!("https://{}", raw_entry.domain.trim());
            if valid(&candidate) {
                candidate
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let clean_note = label(raw_entry.note.trim(), 180, false).unwrap_or_default();
        let clean_pass: String = raw_entry
            .password
            .chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect();

        if let Some(pos) = lib.accounts.iter().position(|a| a.id == id) {
            let local = lib.accounts[pos].clone();
            let local_ms = local.effective_updated_ms();

            let pass_conflict = !local.password.is_empty()
                && !clean_pass.is_empty()
                && local.password != clean_pass;
            let totp_conflict = !local.totp_secret.is_empty()
                && !clean_totp.is_empty()
                && local.totp_secret != clean_totp;
            let secret_wiped = (!local.password.is_empty() && clean_pass.is_empty())
                || (!local.totp_secret.is_empty() && clean_totp.is_empty());

            let incoming_acc = PlatformAccount {
                id: id.clone(),
                profile_id: bind_profile_id.unwrap_or(local.profile_id),
                platform: clean_title,
                url: clean_url,
                username: clean_user,
                password: clean_pass,
                totp_secret: clean_totp,
                note: clean_note,
                updated: (incoming_ts_ms / 1000).max(1) as u64,
                updated_ms: incoming_ts_ms,
            };

            if pass_conflict || totp_conflict || secret_wiped {
                // NEVER silently drop a password or 2FA secret!
                let (primary, mut loser) = if incoming_ts_ms >= local_ms {
                    (incoming_acc, local)
                } else {
                    (local, incoming_acc)
                };
                lib.accounts[pos] = primary;
                loser.id = format!("conflict-{}", new_sync_uuid());
                loser.platform = make_conflict_title(&loser.platform);
                loser.updated = now();
                loser.updated_ms = now_ts_ms;
                // Avoid duplicate identical conflict copies on repeated syncs.
                let already_saved = lib.accounts.iter().any(|existing| {
                    existing.platform == loser.platform
                        && existing.username == loser.username
                        && existing.password == loser.password
                        && existing.totp_secret == loser.totp_secret
                });
                if !already_saved && lib.accounts.len() < crate::accounts::MAX_ACCOUNTS {
                    lib.accounts.push(loser);
                }
                lib.deleted_accounts.remove(&id);
                stats.conflicts += 1;
            } else if incoming_ts_ms > local_ms {
                lib.accounts[pos] = incoming_acc;
                lib.deleted_accounts.remove(&id);
                stats.updated += 1;
            } else {
                stats.ignored_stale += 1;
            }
        } else {
            if lib.accounts.len() >= crate::accounts::MAX_ACCOUNTS {
                continue;
            }
            lib.deleted_accounts.remove(&id);
            let mut acc = PlatformAccount {
                id,
                profile_id: bind_profile_id.unwrap_or(0),
                platform: clean_title,
                url: clean_url,
                username: clean_user,
                password: clean_pass,
                totp_secret: clean_totp,
                note: clean_note,
                updated: (incoming_ts_ms / 1000).max(1) as u64,
                updated_ms: incoming_ts_ms,
            };
            if acc.normalize().is_ok() {
                acc.updated_ms = incoming_ts_ms;
                lib.accounts.push(acc);
                stats.added += 1;
            }
        }
    }

    stats
}
