use crate::core::context::AppState;

pub(super) fn resolve_synced_profile_for_rpc(
    state: &AppState,
    sync_uuid_raw: &str,
) -> Result<(u32, String, String), (&'static str, String)> {
    let trimmed = sync_uuid_raw.trim();
    if trimmed.is_empty() {
        return Ok((0, "本机网络（系统代理）".to_owned(), String::new()));
    }
    let lib = state
        .library
        .read()
        .map_err(|_| ("internal_error", "library lock poisoned".to_owned()))?;
    match lib.find_by_sync_uuid(trimmed) {
        Some(p) if !p.archived && p.trashed == 0 && p.sync_to_phone => {
            Ok((p.id, p.config.name.clone(), p.sync_uuid.clone()))
        }
        Some(_) => Err((
            "sync_disabled",
            "Target profile is not enabled for phone sync".to_owned(),
        )),
        None => Err(("not_found", "Unknown syncUuid".to_owned())),
    }
}
