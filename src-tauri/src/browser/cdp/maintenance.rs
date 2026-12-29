//! Explicit tab freezing and memory reclamation requested by the manager.
use super::{
    client::Client,
    targets::{CdpTarget, is_user_visible_tab_url, list_page_targets_with_timeout},
    transport::endpoint,
};
use crate::core::vault::Result;
use serde::Serialize;
use serde_json::json;
use std::time::Duration;

pub(super) const LIFECYCLE_METHOD: &str = "Page.setWebLifecycleState";

#[derive(Debug, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreezeTabsReport {
    // Only AppState knows which profile owns the loopback port.
    pub profile_id: u32,
    pub total_tabs: usize,
    pub kept_target_id: Option<String>,
    pub frozen_count: usize,
    pub skipped_count: usize,
}

fn can_freeze(target: &CdpTarget) -> bool {
    is_user_visible_tab_url(&target.url)
        && !target
            .url
            .trim()
            .to_ascii_lowercase()
            .starts_with("chrome://")
        && !crate::browser::dashboard_url::is_dashboard_url(&target.url)
}

pub(super) fn freeze_targets(
    targets: &[CdpTarget],
    requested: Option<&str>,
    mut freeze: impl FnMut(&CdpTarget) -> Result<()>,
) -> FreezeTabsReport {
    let pages = targets.iter().filter(|t| can_freeze(t));
    let kept = pages
        .clone()
        .find(|t| Some(t.id.as_str()) == requested)
        .or_else(|| pages.clone().next());
    let mut report = FreezeTabsReport {
        total_tabs: targets.len(),
        kept_target_id: kept.map(|t| t.id.clone()),
        ..Default::default()
    };
    for page in pages {
        if Some(&page.id) == report.kept_target_id.as_ref() {
            continue;
        }
        // Targets may close or reject the experimental method independently.
        if freeze(page).is_ok() {
            report.frozen_count += 1;
        }
    }
    report.skipped_count = targets.len() - report.frozen_count;
    report
}

pub fn freeze_inactive_tabs(port: u16, keep_target_id: Option<&str>) -> Result<FreezeTabsReport> {
    let timeout = Duration::from_millis(1200);
    let targets = list_page_targets_with_timeout(port, timeout)?;
    Ok(freeze_targets(&targets, keep_target_id, |target| {
        if endpoint(&target.ws_url)?.0 != port {
            return Err("CDP 页面端口不匹配".into());
        }
        let mut client = Client::open_with_timeout(&target.ws_url, timeout)?;
        client.call_with_timeout("Page.enable", json!({}), timeout)?;
        client.call_with_timeout(LIFECYCLE_METHOD, json!({"state":"frozen"}), timeout)?;
        Ok(())
    }))
}

/// Forces immediate V8 GC + Blink Oilpan + PartitionAlloc + image cache eviction across all
/// live page targets on a running Chromium browser without closing tabs or dropping logins.
pub fn purge_browser_memory(port: u16, keep_target_id: Option<&str>) -> Result<usize> {
    let targets = list_page_targets_with_timeout(port, Duration::from_millis(1200))?;
    let mut purged = 0usize;
    for target in targets.into_iter().take(24) {
        if target.ws_url.is_empty() || keep_target_id == Some(&target.id) {
            continue;
        }
        if let Ok(mut client) = Client::open(&target.ws_url) {
            let ok_mem = client
                .call("Memory.forciblyPurgeJavaScriptMemory", json!({}))
                .is_ok();
            let ok_gc = client
                .call("HeapProfiler.collectGarbage", json!({}))
                .is_ok();
            if ok_mem || ok_gc {
                purged += 1;
            }
        }
    }
    Ok(purged)
}
