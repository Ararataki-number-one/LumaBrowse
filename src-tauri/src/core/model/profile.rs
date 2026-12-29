use super::profile_config::ProfileConfig;
use crate::core::clock::new_sync_uuid;
use crate::core::clock::now;
use crate::network::address::proxy_display;
use crate::network::address::proxy_has_auth;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub id: u32,
    pub config: ProfileConfig,
    pub archived: bool,
    pub pinned: bool,
    pub bookmarks: Vec<String>,
    pub bookmark_titles: BTreeMap<String, String>,
    pub last_used: u64,
    pub last_tabs: Vec<String>,
    pub active_tab: usize,
    pub favorite: bool,
    pub color: u8,
    pub created: u64,
    pub modified: u64,
    pub trashed: u64,
    #[serde(default)]
    pub sync_uuid: String,
    #[serde(default)]
    pub sync_to_phone: bool,
    #[serde(default)]
    pub sync_revision: u64,
    #[serde(default)]
    pub mobile_fingerprint: Option<Value>,
    #[serde(default)]
    pub last_synced_from_phone_at: Option<u64>,
    #[serde(default)]
    pub phone_handoff_pending: bool,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView<C = ProfileConfig> {
    pub id: u32,
    pub config: C,
    pub proxy_display: String,
    pub has_proxy_auth: bool,
    pub archived: bool,
    pub pinned: bool,
    pub favorite: bool,
    pub color: u8,
    pub last_used: u64,
    pub created: u64,
    pub modified: u64,
    pub trashed: u64,
    pub bookmarks_count: usize,
    pub sync_uuid: String,
    pub sync_to_phone: bool,
    pub sync_revision: u64,
    pub last_synced_from_phone_at: Option<u64>,
    pub phone_handoff_pending: bool,
}

impl Profile {
    pub fn ensure_sync_uuid(&mut self) -> bool {
        if self.sync_uuid.trim().is_empty() || uuid::Uuid::parse_str(&self.sync_uuid).is_err() {
            self.sync_uuid = new_sync_uuid();
            return true;
        }
        false
    }

    pub fn bump_sync_revision(&mut self) {
        self.ensure_sync_uuid();
        self.sync_revision = self.sync_revision.saturating_add(1).max(1);
        self.modified = now();
    }

    pub fn view(&self) -> ProfileView {
        self.view_with(self.config.masked(), proxy_has_auth(&self.config.proxy))
    }
    pub(crate) fn view_with<C>(&self, config: C, has_proxy_auth: bool) -> ProfileView<C> {
        ProfileView {
            id: self.id,
            config,
            proxy_display: proxy_display(&self.config.proxy),
            has_proxy_auth,
            archived: self.archived,
            pinned: self.pinned,
            favorite: self.favorite,
            color: self.color,
            last_used: self.last_used,
            created: self.created,
            modified: self.modified,
            trashed: self.trashed,
            bookmarks_count: self.bookmarks.len(),
            sync_uuid: self.sync_uuid.clone(),
            sync_to_phone: self.sync_to_phone,
            sync_revision: self.sync_revision,
            last_synced_from_phone_at: self.last_synced_from_phone_at,
            phone_handoff_pending: self.phone_handoff_pending,
        }
    }

    pub fn startup_urls(&self) -> Vec<String> {
        if self.config.restore && !self.last_tabs.is_empty() {
            return crate::browser::dashboard_url::filter_dashboard_urls(
                self.last_tabs.iter().cloned(),
            );
        }
        let mut urls = Vec::new();
        if !self.config.home.is_empty() {
            urls.push(self.config.home.clone());
        }
        urls.extend(self.config.pages.iter().cloned());
        crate::browser::dashboard_url::filter_dashboard_urls(urls)
    }
}
