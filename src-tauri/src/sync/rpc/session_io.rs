use crate::browser::cdp;
use crate::browser::cookies;
use crate::browser::cookies::CookieItem;
use crate::core::context::AppState;
use crate::sync::emitter::SyncEventEmitter;
use crate::sync::payload::SyncedEnvPayload;
use serde_json::Value;
use serde_json::json;
use std::time::Duration;

/// Unpacks an `env.pull` RPC result, compatibly accepting BOTH the canonical
/// `{ "payload": SyncedEnvPayload }` wrapper and a legacy bare `SyncedEnvPayload`.
pub fn unpack_env_pull_result(mut result: Value) -> Result<SyncedEnvPayload, serde_json::Error> {
    let payload_val = result
        .as_object_mut()
        .and_then(|m| m.remove("payload"))
        .unwrap_or(result);
    serde_json::from_value(payload_val)
}

/// Harvests live CDP cookies and active tab URLs when the profile is running,
/// falling back cleanly to DPAPI pending cookies and saved `last_tabs` when stopped.
pub fn harvest_profile_cookies_and_tabs(
    state: &AppState,
    profile_id: u32,
) -> (bool, Vec<CookieItem>, Vec<String>) {
    let cdp_port = state
        .sessions
        .lock()
        .ok()
        .and_then(|s| s.get(&profile_id).and_then(|b| b.cdp_port));

    if let Some(port) = cdp_port {
        let live_cookies = cdp::get_cookies(port).unwrap_or_else(|_| {
            cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default()
        });
        let live_tabs = cdp::list_page_targets_with_timeout(port, Duration::from_millis(800))
            .map(|targets| {
                targets
                    .into_iter()
                    .filter(|t| {
                        cdp::is_user_visible_tab_url(&t.url)
                            && !t.url.trim().is_empty()
                            && !crate::browser::dashboard::is_dashboard_url(&t.url)
                    })
                    .map(|t| t.url)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        return (true, live_cookies, live_tabs);
    }

    let pending = cookies::read_pending(&state.data_dir, profile_id).unwrap_or_default();
    let saved_tabs = state
        .library
        .read()
        .ok()
        .and_then(|lib| lib.get(profile_id).ok().map(|p| p.last_tabs.clone()))
        .unwrap_or_default();
    (false, pending, saved_tabs)
}

/// Applies normalized cookies to a profile (live CDP injection if running, else DPAPI pending staging).
pub fn apply_cookies_to_profile(
    state: &AppState,
    profile_id: u32,
    items: &[CookieItem],
) -> Result<usize, String> {
    receive_cookies(state, profile_id, items).map(|r| r.count())
}
pub(super) fn receive_cookies(
    state: &AppState,
    profile_id: u32,
    items: &[CookieItem],
) -> Result<cookies::Received, String> {
    if items.is_empty() {
        return Ok(Default::default());
    }
    let cdp_port = state
        .sessions
        .lock()
        .ok()
        .and_then(|s| s.get(&profile_id).and_then(|b| b.cdp_port));
    if let Some(port) = cdp_port {
        let _guard = cookies::lock_queues(std::iter::once(profile_id));
        cdp::set_cookies(port, items)
            .map(|accepted| cookies::Received {
                accepted,
                ..Default::default()
            })
            .map_err(|e| e.to_string())
    } else {
        cookies::stage_pending(&state.data_dir, profile_id, items).map_err(|e| e.to_string())
    }
}

pub(super) fn emit_sync_updated(emitter: Option<&SyncEventEmitter>, reason: &str) {
    if let Some(emit) = emitter {
        emit("state-changed", json!({ "reason": reason }));
        emit("sync-state-changed", json!({ "reason": reason }));
    }
}
