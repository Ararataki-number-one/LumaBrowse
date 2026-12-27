use crate::{
    browser::cdp,
    core::{RecoverLock, context::AppState},
    network::target_policy::public_url,
};
use std::sync::Arc;
pub(crate) async fn launch_url(state: &Arc<AppState>, pid: u32, raw: &str) -> bool {
    let Some(url) = public_url(raw).await else {
        return false;
    };
    let owner = state.clone();
    tokio::task::spawn_blocking(move || {
        let session = owner.sessions.lock().or_recover().get(&pid).cloned();
        match session {
            Some(win) => win
                .cdp_port
                .is_some_and(|port| cdp::create_tab(port, &url).is_ok()),
            None => owner
                .open_profile_with_urls(None, pid, Some(vec![url]))
                .is_ok(),
        }
    })
    .await
    .unwrap_or(false)
}
