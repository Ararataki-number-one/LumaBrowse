//! Workbench Plugin Registry, `luma-plugin.json` manifest loader, and persisted WorkbenchState.
mod manifest;
mod model;
mod storage;
#[cfg(test)]
mod tests;

pub use manifest::{CustomWebPluginInput, build_custom_web_plugin, load_local_plugin_manifest};
pub use model::{
    CloudBookmark, PLUGIN_CLOUD_DRIVE_HUB, PLUGIN_MEDIA_DOWNLOADER, TransferRecord,
    WorkbenchPlugin, WorkbenchPluginView, WorkbenchState, builtin_plugins,
};
pub use storage::{default_download_dir, load_workbench_state, save_workbench_state};

use crate::core::model::{label, now};
use crate::core::vault::Result;
use crate::network::address::valid;
use model::MAX_TRANSFER_HISTORY;
use std::collections::HashSet;

const MAX_CUSTOM_PLUGINS: usize = 64;
const MAX_CLOUD_BOOKMARKS: usize = 500;

impl WorkbenchState {
    pub fn plugin_views(&self) -> Vec<WorkbenchPluginView> {
        let disabled: HashSet<&str> = self.disabled_plugins.iter().map(String::as_str).collect();
        let pinned: HashSet<&str> = self.pinned_plugins.iter().map(String::as_str).collect();
        let mut out = Vec::new();
        for p in builtin_plugins() {
            let enabled = !disabled.contains(p.id.as_str());
            let is_pinned = pinned.contains(p.id.as_str());
            out.push(WorkbenchPluginView {
                plugin: p,
                enabled,
                pinned: is_pinned,
                builtin: true,
            });
        }
        for p in &self.custom_plugins {
            let enabled = !disabled.contains(p.id.as_str());
            let is_pinned = pinned.contains(p.id.as_str());
            out.push(WorkbenchPluginView {
                plugin: p.clone(),
                enabled,
                pinned: is_pinned,
                builtin: false,
            });
        }
        out
    }

    pub fn has_plugin(&self, plugin_id: &str) -> bool {
        builtin_plugins().iter().any(|p| p.id == plugin_id)
            || self.custom_plugins.iter().any(|p| p.id == plugin_id)
    }

    pub fn set_enabled(&mut self, plugin_id: &str, enabled: bool) -> Result<()> {
        if !self.has_plugin(plugin_id) {
            return Err("找不到指定的工作台插件".into());
        }
        if enabled {
            self.disabled_plugins.retain(|id| id != plugin_id);
        } else if !self.disabled_plugins.iter().any(|id| id == plugin_id) {
            self.disabled_plugins.push(plugin_id.to_owned());
        }
        Ok(())
    }

    pub fn set_pinned(&mut self, plugin_id: &str, pinned: bool) -> Result<()> {
        if !self.has_plugin(plugin_id) {
            return Err("找不到指定的工作台插件".into());
        }
        if pinned {
            if !self.pinned_plugins.iter().any(|id| id == plugin_id) {
                self.pinned_plugins.push(plugin_id.to_owned());
            }
        } else {
            self.pinned_plugins.retain(|id| id != plugin_id);
        }
        Ok(())
    }

    pub fn upsert_custom_plugin(&mut self, plugin: WorkbenchPlugin) -> Result<WorkbenchPlugin> {
        if let Some(existing) = self.custom_plugins.iter_mut().find(|p| p.id == plugin.id) {
            *existing = plugin.clone();
        } else {
            if self.custom_plugins.len() >= MAX_CUSTOM_PLUGINS {
                return Err("个人工作台自定义插件数量已达上限（64 个）".into());
            }
            self.custom_plugins.push(plugin.clone());
        }
        self.disabled_plugins.retain(|id| id != &plugin.id);
        Ok(plugin)
    }

    pub fn remove_custom_plugin(&mut self, plugin_id: &str) -> Result<()> {
        if builtin_plugins().iter().any(|p| p.id == plugin_id) {
            return Err("官方内置插件不可卸载，可通过开关停用".into());
        }
        let before = self.custom_plugins.len();
        self.custom_plugins.retain(|p| p.id != plugin_id);
        if self.custom_plugins.len() == before {
            return Err("找不到指定的自定义插件".into());
        }
        self.disabled_plugins.retain(|id| id != plugin_id);
        self.pinned_plugins.retain(|id| id != plugin_id);
        Ok(())
    }

    pub fn push_transfer_history(&mut self, rec: TransferRecord) {
        self.transfer_history.retain(|t| t.id != rec.id);
        self.transfer_history.insert(0, rec);
        if self.transfer_history.len() > MAX_TRANSFER_HISTORY {
            self.transfer_history.truncate(MAX_TRANSFER_HISTORY);
        }
    }

    pub fn save_bookmark(&mut self, mut bm: CloudBookmark) -> Result<CloudBookmark> {
        bm.title = label(&bm.title, 80, true)?;
        bm.provider_id = label(&bm.provider_id, 32, true)?;
        bm.provider_name = label(&bm.provider_name, 40, true)?;
        bm.clean_url = bm.clean_url.trim().to_owned();
        if bm.clean_url.is_empty()
            || (!valid(&bm.clean_url)
                && !bm.clean_url.starts_with("magnet:?")
                && !bm.clean_url.starts_with("ed2k://"))
        {
            return Err("网盘书签链接无效（需为 http/https 或 magnet/ed2k）".into());
        }
        bm.extract_code = label(&bm.extract_code, 32, false)?;
        bm.note = label(&bm.note, 200, false)?;
        let mut clean_tags = Vec::new();
        for t in bm.tags {
            let t = label(&t, 20, false)?;
            if !t.is_empty() && !clean_tags.contains(&t) && clean_tags.len() < 6 {
                clean_tags.push(t);
            }
        }
        bm.tags = clean_tags;
        if bm.id.trim().is_empty() {
            bm.id = format!("cbm-{}-{}", now(), self.cloud_bookmarks.len() + 1);
            bm.created_at = now();
        }
        if let Some(existing) = self.cloud_bookmarks.iter_mut().find(|x| x.id == bm.id) {
            *existing = bm.clone();
        } else {
            if self.cloud_bookmarks.len() >= MAX_CLOUD_BOOKMARKS {
                self.cloud_bookmarks.pop();
            }
            self.cloud_bookmarks.insert(0, bm.clone());
        }
        Ok(bm)
    }

    pub fn delete_bookmark(&mut self, id: &str) {
        self.cloud_bookmarks.retain(|b| b.id != id);
    }
}
