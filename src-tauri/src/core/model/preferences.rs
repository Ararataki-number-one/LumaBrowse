use super::profile_config::ProfileConfig;
use crate::core::limits::KEEP_PROXY_SENTINEL;
use crate::core::validation::label;
use crate::core::validation::local_path;
use crate::core::validation::normalize_runtime;
use crate::core::vault::Result;
use crate::network::address::proxy_has_auth;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;

pub(super) fn default_api_port() -> u16 {
    17890
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedFilter {
    pub name: String,
    pub fields: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub compact: bool,
    pub hide_notes: bool,
    pub hidden_columns: Vec<String>,
    pub column_widths: BTreeMap<String, u32>,
    pub per_page: u32,
    pub quick: ProfileConfig,
    pub tags: BTreeMap<String, u8>,
    pub projects: Vec<String>,
    pub project_layouts: BTreeMap<String, String>,
    pub favorite_projects: Vec<String>,
    pub check_proxy_before_open: bool,
    pub default_engine: String,
    pub engine_paths: BTreeMap<String, String>,
    pub active_kernels: BTreeMap<String, String>,
    pub filters: Vec<SavedFilter>,
    pub api_enabled: bool,
    #[serde(default = "default_api_port")]
    pub api_port: u16,
    /// Never exposed directly to frontend IPC; stored DPAPI-encrypted on disk.
    #[serde(default)]
    pub api_token: String,
    pub theme: String,
    #[serde(default)]
    pub reduce_transparency: bool,
    pub workspace: String,
    #[serde(default = "default_close_behavior")]
    pub close_behavior: String,
    pub shortcuts: BTreeMap<String, String>,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: String,
    #[serde(default)]
    pub last_update_check_at: u64,
    #[serde(default = "default_true")]
    pub show_startup_dashboard: bool,
    #[serde(default = "default_true")]
    pub kernel_auto_check_updates: bool,
    #[serde(default = "default_kernel_interval_hours")]
    pub kernel_update_interval_hours: u32,
    #[serde(default)]
    pub kernel_auto_pull_servo: bool,
    #[serde(default)]
    pub last_kernel_check_at: u64,
    #[serde(default)]
    pub auto_hibernate_enabled: bool,
    #[serde(default = "default_hibernate_ram_percent")]
    pub auto_hibernate_ram_percent: u8,
    #[serde(default = "default_hibernate_idle_mins")]
    pub auto_hibernate_idle_mins: u32,
    #[serde(default)]
    pub auto_freeze_idle_tabs: bool,
    #[serde(default = "default_freeze_idle_mins")]
    pub auto_freeze_idle_mins: u16,
    #[serde(default = "default_browser_performance_mode")]
    pub browser_performance_mode: String,
}

pub(super) fn default_close_behavior() -> String {
    "ask".into()
}

pub(super) fn default_auto_check_updates() -> bool {
    true
}

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_kernel_interval_hours() -> u32 {
    24
}

pub(super) fn default_hibernate_ram_percent() -> u8 {
    80
}

pub(super) fn default_hibernate_idle_mins() -> u32 {
    30
}

fn default_freeze_idle_mins() -> u16 {
    10
}

pub(super) fn default_browser_performance_mode() -> String {
    "eco".into()
}

pub fn default_shortcuts() -> BTreeMap<String, String> {
    let mut shortcuts = BTreeMap::new();
    shortcuts.insert("commandPalette".into(), "Ctrl+K".into());
    shortcuts.insert("newProfile".into(), "Ctrl+N".into());
    shortcuts.insert("toggleTheme".into(), "Ctrl+Shift+D".into());
    shortcuts.insert("focusSearch".into(), "/".into());
    shortcuts.insert("arrangeGrid".into(), "Ctrl+Shift+G".into());
    shortcuts.insert("shortcutsHelp".into(), "Shift+?".into());
    shortcuts
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            compact: false,
            hide_notes: false,
            hidden_columns: vec!["created".into(), "modified".into()],
            column_widths: BTreeMap::new(),
            per_page: 20,
            quick: ProfileConfig {
                name: "快捷窗口".into(),
                ..Default::default()
            },
            tags: BTreeMap::new(),
            projects: vec![],
            project_layouts: BTreeMap::new(),
            favorite_projects: vec![],
            check_proxy_before_open: false,
            default_engine: "chromium".into(),
            engine_paths: BTreeMap::new(),
            active_kernels: BTreeMap::new(),
            filters: vec![],
            api_enabled: false,
            api_port: default_api_port(),
            api_token: String::new(),
            theme: "light".into(),
            reduce_transparency: false,
            workspace: "本地工作区".into(),
            close_behavior: default_close_behavior(),
            shortcuts: default_shortcuts(),
            auto_check_updates: default_auto_check_updates(),
            skipped_update_version: String::new(),
            last_update_check_at: 0,
            show_startup_dashboard: default_true(),
            kernel_auto_check_updates: default_true(),
            kernel_update_interval_hours: default_kernel_interval_hours(),
            kernel_auto_pull_servo: false,
            last_kernel_check_at: 0,
            auto_hibernate_enabled: false,
            auto_hibernate_ram_percent: default_hibernate_ram_percent(),
            auto_hibernate_idle_mins: default_hibernate_idle_mins(),
            auto_freeze_idle_tabs: false,
            auto_freeze_idle_mins: default_freeze_idle_mins(),
            browser_performance_mode: default_browser_performance_mode(),
        }
    }
}

impl Preferences {
    pub fn masked(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_else(|_| json!({}));
        if let Some(obj) = v.as_object_mut() {
            obj.remove("apiToken");
            if proxy_has_auth(&self.quick.proxy) {
                v["quick"]["proxy"] = Value::String(KEEP_PROXY_SENTINEL.into());
            }
        }
        v
    }

    pub fn check(&mut self) -> Result<()> {
        self.workspace = label(&self.workspace, 24, true)?;
        self.default_engine = normalize_runtime(&self.default_engine);
        self.quick.normalize()?;
        self.quick.fingerprint.clear_identifiers();
        if self.api_port < 1024 {
            return Err("API 端口范围为 1024～65535".into());
        }
        if !matches!(self.theme.as_str(), "system" | "dark" | "light" | "warm")
            || !matches!(self.per_page, 0 | 10 | 20 | 50 | 100)
        {
            return Err("显示设置无效".into());
        }
        if self.close_behavior.is_empty() {
            self.close_behavior = default_close_behavior();
        }
        if !matches!(self.close_behavior.as_str(), "ask" | "tray" | "exit") {
            return Err("主窗口关闭策略无效（仅支持 ask / tray / exit）".into());
        }
        let mut clean_shortcuts = default_shortcuts();
        for (k, v) in &self.shortcuts {
            let key = if k == "quickCreate" {
                "newProfile".to_owned()
            } else {
                label(k, 32, false)?
            };
            let combo = label(v, 32, false)?;
            if !key.is_empty() && !combo.is_empty() && clean_shortcuts.contains_key(&key) {
                clean_shortcuts.insert(key, combo);
            }
        }
        self.shortcuts = clean_shortcuts;
        let mut normalized_active = BTreeMap::new();
        for (k, v) in &self.active_kernels {
            let fam = normalize_runtime(k);
            let id = label(v, 128, false)?;
            if !id.is_empty() {
                normalized_active.insert(fam, id);
            }
        }
        self.active_kernels = normalized_active;

        let mut normalized_paths = BTreeMap::new();
        for (k, v) in &self.engine_paths {
            let fam = normalize_runtime(k);
            let path = local_path(v)?;
            if !path.is_empty() {
                normalized_paths.insert(fam, path);
            }
        }
        self.engine_paths = normalized_paths;

        for (name, mode) in &self.project_layouts {
            if name == "默认项目"
                || label(name, 30, false)? != *name
                || !matches!(mode.as_str(), "grid" | "cascade" | "split" | "free")
            {
                return Err("项目名称或窗口排列方式无效".into());
            }
        }
        for (k, v) in &self.tags {
            if label(k, 16, true)? != *k || *v > 7 {
                return Err("标签设置无效".into());
            }
        }
        for w in self.column_widths.values_mut() {
            *w = (*w).clamp(64, 560);
        }
        self.filters.retain(|f| !f.name.trim().is_empty());
        if self.filters.len() > 24 {
            self.filters.truncate(24);
        }
        self.skipped_update_version = label(&self.skipped_update_version, 64, false)?;
        self.kernel_update_interval_hours = self.kernel_update_interval_hours.clamp(1, 720);
        self.auto_hibernate_ram_percent = self.auto_hibernate_ram_percent.clamp(50, 95);
        self.auto_hibernate_idle_mins = self.auto_hibernate_idle_mins.clamp(5, 720);
        self.auto_freeze_idle_mins = self.auto_freeze_idle_mins.clamp(1, 120);
        if self.browser_performance_mode.is_empty() {
            self.browser_performance_mode = default_browser_performance_mode();
        }
        if !matches!(
            self.browser_performance_mode.as_str(),
            "balanced" | "eco" | "ultra"
        ) {
            return Err("浏览器性能与省内存模式无效（仅支持 balanced / eco / ultra）".into());
        }
        Ok(())
    }

    pub fn rename_project(&mut self, old: &str, new: &str) {
        if old.is_empty() {
            return;
        }
        if let Some(mode) = self.project_layouts.remove(old)
            && !new.is_empty()
        {
            self.project_layouts.insert(new.to_owned(), mode);
        }
        for list in [&mut self.projects, &mut self.favorite_projects] {
            if new.is_empty() {
                list.retain(|g| g != old);
            } else {
                for g in list.iter_mut().filter(|g| *g == old) {
                    *g = new.to_owned();
                }
            }
        }
        if self.quick.group == old {
            self.quick.group = new.to_owned();
        }
    }
}
