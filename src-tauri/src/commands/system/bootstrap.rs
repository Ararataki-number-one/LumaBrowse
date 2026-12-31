//! Initial shell state and optional compact profile projection.

use crate::browser::{fingerprint, win32_layout};
use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    model::{ActivityEntry, ProfileConfig},
    state::{ControlApiStatus, DpapiStatus, RunningSessionView},
};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Arc, atomic::Ordering};
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub version: &'static str,
    pub data_dir: String,
    pub background_test_mode: bool,
    pub profiles: Box<serde_json::value::RawValue>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub compact_profiles: bool,
    pub projects: Vec<crate::core::model::ProjectSummary>,
    pub routes: Vec<crate::core::model::RouteView>,
    pub accounts: Vec<crate::accounts::PlatformAccountView>,
    pub extensions: Vec<crate::extensions::hub::ExtensionEntry>,
    pub templates: Vec<ProfileConfig>,
    pub installed_kernels: Vec<crate::browser::engine_manager::InstalledKernel>,
    pub detected_engines: Vec<crate::browser::engines::DetectedEngine>,
    pub prefs: Value,
    pub running: Vec<RunningSessionView>,
    pub activities: Vec<ActivityEntry>,
    pub unread_activities: u64,
    pub control_api: ControlApiStatus,
    pub dpapi: DpapiStatus,
    pub recovery: Option<crate::core::model::LiveSession>,
    pub fingerprint_presets: &'static Value,
    pub workbench_plugins: Vec<crate::plugins::registry::WorkbenchPluginView>,
}

#[tauri::command]
pub async fn get_bootstrap_state(
    state: State<'_, Arc<AppState>>,
    compact: Option<bool>,
) -> Result<BootstrapState, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let running_ids = state.running_ids();
        let lib = state.library.read().or_recover();
        let compact_profiles = compact == Some(true) && lib.profiles.len() >= 32;
        let rows = crate::commands::bootstrap::Rows {
            authenticated: Default::default(),
            profiles: &lib.profiles,
            base: compact_profiles.then_some(&lib.prefs.quick),
        };
        let profiles = serde_json::value::to_raw_value(&rows).map_err(err)?;
        // Reuse proxy classification from the masked projection. Keep metadata
        // and profiles under a single library read, even during concurrent edits.
        let dpapi = DpapiStatus {
            enabled: true,
            encrypted_proxies: rows.authenticated.get()
                + lib
                    .routes
                    .iter()
                    .filter(|r| crate::network::address::proxy_has_auth(&r.address))
                    .count(),
            encrypted_accounts: lib.encrypted_account_count(),
            encrypted_api_token: !lib.prefs.api_token.is_empty(),
        };
        let projects = lib.project_summaries(&running_ids);
        let routes = lib.routes.iter().map(|r| r.view()).collect();
        let accounts = lib.accounts.iter().map(|a| a.masked()).collect();
        let extensions = lib.extensions.clone();
        let templates = lib.templates.iter().map(|t| t.masked()).collect();
        let prefs = lib.prefs.masked();
        drop(lib);
        let workbench_plugins = state.workbench.read().or_recover().plugin_views();

        Ok(BootstrapState {
            compact_profiles,
            version: env!("CARGO_PKG_VERSION"),
            data_dir: state.data_dir.display().to_string(),
            background_test_mode: win32_layout::background_test_mode(),
            profiles,
            projects,
            routes,
            accounts,
            extensions,
            templates,
            installed_kernels: state.installed_kernels(),
            detected_engines: state.detected_engines(),
            prefs,
            running: state.running_views(),
            activities: state.activities.lock().or_recover().clone(),
            unread_activities: state.unread_activities.load(Ordering::Relaxed),
            control_api: state.control_api_status(),
            dpapi,
            recovery: state.recovery.lock().or_recover().clone(),
            fingerprint_presets: fingerprint::ui_presets(),
            workbench_plugins,
        })
    })
    .await
    .map_err(err)?
}
