//! Domain models, strict validation, backup diffing, CSV/TSV tabular import, and masked views.
use crate::accounts::{MAX_ACCOUNTS, PlatformAccount};
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::vault::{self, Result};
use crate::extensions::hub::ExtensionEntry;
use crate::network::address::{
    normalize_proxy_line, proxy_arg, proxy_display, proxy_has_auth, proxy_parts, valid,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_BATCH: usize = 100;
pub const MAX_CREATE_BATCH: usize = 500;
pub const MAX_PROFILES: usize = 3000;
pub const MAX_TAGS: usize = 8;
pub const MAX_TABS: usize = 32;
pub const KEEP_PROXY_SENTINEL: &str = "__LUMA_KEEP_PROXY__";
const SETTINGS_FORMAT: &str = "LumaBrowse/settings-v2";
const SETTINGS_FORMAT_V1: &str = "LumaBrowse/settings-v1";
const BACKUP_FORMAT: &str = "LumaBrowse/profile-backup-v2";
const BACKUP_FORMAT_V1: &str = "LumaBrowse/profile-backup-v1";
pub const BACKUP_LIMIT: usize = 32 * 1024 * 1024;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn new_sync_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn label(raw: &str, max: usize, required: bool) -> Result<String> {
    let s = raw.trim();
    if (required && s.is_empty())
        || s.chars().count() > max
        || s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(format!("名称或文本无效，最多 {max} 个字符，请勿使用控制字符").into());
    }
    Ok(s.to_owned())
}

pub fn multiline_note(raw: &str, max: usize) -> Result<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let s = normalized.trim();
    if s.chars().count() > max
        || s.chars().any(|c| {
            (c.is_control() && c != '\n' && c != '\t')
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(format!("备注无效，最多 {max} 个字符，请勿使用非法控制字符").into());
    }
    Ok(s.to_owned())
}

pub fn local_path(raw: &str) -> Result<String> {
    if raw.chars().any(char::is_control) {
        return Err("路径不能包含控制字符".into());
    }
    label(raw, 260, false)
}

pub fn clean_title(raw: &str, limit: usize) -> String {
    raw.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .skip_while(|c| c.is_whitespace())
        .take(limit)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

pub fn normalize_runtime(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "camoucat" | "camoufox" => "camoucat".into(),
        _ => "chromium".into(),
    }
}

fn default_runtime() -> String {
    "chromium".into()
}

fn default_api_port() -> u16 {
    17890
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ProfileConfig {
    pub fingerprint: FingerprintConfig,
    #[serde(default = "default_runtime")]
    pub runtime: String,
    pub runtime_version: String,
    pub extension_ids: Vec<String>,
    pub extensions: Vec<String>,
    pub bridge_always: bool,
    pub name: String,
    pub group: String,
    pub note: String,
    pub tags: Vec<String>,
    pub home: String,
    pub pages: Vec<String>,
    pub proxy: String,
    pub engine: String,
    pub restore: bool,
    pub mute: bool,
    pub restricted: bool,
    pub block_images: bool,
    pub block_media: bool,
    pub zoom: u16,
    pub width: u32,
    pub height: u32,
    pub theme: String,
    pub placement: String,
}

impl Default for ProfileConfig {
    fn default() -> Self {
        Self {
            fingerprint: FingerprintConfig::default(),
            runtime: default_runtime(),
            runtime_version: String::new(),
            extension_ids: vec![],
            extensions: vec![],
            bridge_always: true,
            name: String::new(),
            group: String::new(),
            note: String::new(),
            tags: vec![],
            home: String::new(),
            pages: vec![],
            proxy: String::new(),
            engine: "google".into(),
            restore: false,
            mute: false,
            restricted: false,
            block_images: false,
            block_media: false,
            zoom: 100,
            width: 1280,
            height: 840,
            theme: "system".into(),
            placement: "default".into(),
        }
    }
}

impl ProfileConfig {
    pub fn normalize(&mut self) -> Result<()> {
        self.name = label(&self.name, 40, true)?;
        self.runtime = normalize_runtime(&self.runtime);
        if self.extensions.len() > 12 {
            return Err("最多加载 12 个扩展".into());
        }
        let mut extensions = Vec::new();
        for raw in &self.extensions {
            let path = local_path(raw)?;
            if !path.is_empty() && !extensions.contains(&path) {
                extensions.push(path);
            }
        }
        self.extensions = extensions;
        self.runtime_version = label(&self.runtime_version, 128, false)?;
        let mut ids = Vec::new();
        for raw in &self.extension_ids {
            let id = label(raw, 128, false)?;
            if !id.is_empty() && !ids.contains(&id) {
                if ids.len() == 12 {
                    return Err("最多加载 12 个扩展".into());
                }
                ids.push(id);
            }
        }
        self.extension_ids = ids;
        self.group = label(&self.group, 30, false)?;
        if self.group == "默认项目" {
            self.group.clear();
        }
        self.note = multiline_note(&self.note, 400)?;
        let mut tags = Vec::new();
        for tag in &self.tags {
            let tag = label(tag, 16, false)?;
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        if tags.len() > MAX_TAGS {
            return Err("最多使用 8 个标签".into());
        }
        self.tags = tags;
        self.home = self.home.trim().into();
        if (!self.home.is_empty() && !valid(&self.home))
            || self.pages.iter().any(|s| !valid(s))
            || self.pages.len() > 8
        {
            return Err(
                "启动页最多 8 个，需以 https:// 或 http:// 开头，且不能包含用户名和密码".into(),
            );
        }
        if !matches!(
            self.engine.as_str(),
            "bing" | "baidu" | "duckduckgo" | "google" | "yahoo" | "yandex"
        ) || !matches!(self.theme.as_str(), "system" | "light" | "dark")
            || !matches!(
                self.placement.as_str(),
                "default" | "center" | "maximized" | "left" | "right"
            )
        {
            return Err("未知的搜索引擎或网页主题".into());
        }
        if !(720..=3840).contains(&self.width)
            || !(420..=2160).contains(&self.height)
            || !(50..=200).contains(&self.zoom)
        {
            return Err("请检查窗口尺寸和缩放比例".into());
        }
        if self.proxy != KEEP_PROXY_SENTINEL {
            proxy_arg(&self.proxy)?;
        }
        self.fingerprint.normalize()
    }

    pub fn clear_local_bindings(&mut self) {
        self.extensions.clear();
        self.extension_ids.clear();
        self.runtime_version.clear();
    }

    pub fn template(&self, name: &str) -> Result<Self> {
        let mut c = self.clone();
        c.name = label(name, 40, true)?;
        c.group.clear();
        c.note.clear();
        c.proxy.clear();
        c.clear_local_bindings();
        c.tags.clear();
        c.normalize()?;
        c.fingerprint.clear_identifiers();
        Ok(c)
    }

    /// Masked clone suitable for IPC to renderer (never sends plaintext proxy credentials).
    pub fn masked(&self) -> Self {
        let mut c = self.clone();
        if proxy_has_auth(&c.proxy) {
            c.proxy = KEEP_PROXY_SENTINEL.into();
        }
        c
    }
}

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

#[derive(Clone, Debug, Serialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeduplicateRoutesReport {
    pub removed: usize,
    pub kept: usize,
    pub remapped_profiles: usize,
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

    pub fn bookmarks_list(&self) -> Vec<BookmarkItem> {
        self.bookmarks
            .iter()
            .map(|url| {
                let title = self
                    .bookmark_titles
                    .get(url)
                    .cloned()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| {
                        url::Url::parse(url)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned))
                            .unwrap_or_else(|| url.clone())
                    });
                BookmarkItem {
                    title,
                    url: url.clone(),
                }
            })
            .collect()
    }

    pub fn set_bookmarks(&mut self, items: Vec<BookmarkItem>) -> Result<()> {
        if items.len() > 200 {
            return Err("单个窗口最多保存 200 个书签".into());
        }
        let mut urls = Vec::new();
        let mut titles = BTreeMap::new();
        let mut seen = HashSet::new();
        for item in items {
            let url = item.url.trim().to_owned();
            if url.is_empty() {
                continue;
            }
            if !valid(&url) {
                return Err(format!("无效的书签网址（需 http:// 或 https:// 开头）：{url}").into());
            }
            let title = label(&item.title, 80, false)?;
            if seen.insert(url.clone()) {
                urls.push(url.clone());
            }
            if !title.is_empty() {
                titles.insert(url, title);
            }
        }
        self.bookmarks = urls;
        self.bookmark_titles = titles;
        self.bump_sync_revision();
        Ok(())
    }

    pub fn merge_bookmarks(&mut self, items: &[BookmarkItem]) -> Result<usize> {
        let mut existing: HashSet<String> = self.bookmarks.iter().cloned().collect();
        let mut added = 0usize;
        for item in items {
            let url = item.url.trim().to_owned();
            if url.is_empty() {
                continue;
            }
            if !valid(&url) {
                return Err(format!("无效的书签网址（需 http:// 或 https:// 开头）：{url}").into());
            }
            let title = label(&item.title, 80, false)?;
            if existing.insert(url.clone()) {
                if self.bookmarks.len() >= 200 {
                    break;
                }
                self.bookmarks.push(url.clone());
                added += 1;
            }
            if !title.is_empty() {
                self.bookmark_titles.insert(url, title);
            }
        }
        if added > 0 || !items.is_empty() {
            self.bump_sync_revision();
        } else {
            self.modified = now();
        }
        Ok(added)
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
            return crate::browser::dashboard::filter_dashboard_urls(
                self.last_tabs.iter().cloned(),
            );
        }
        let mut urls = Vec::new();
        if !self.config.home.is_empty() {
            urls.push(self.config.home.clone());
        }
        urls.extend(self.config.pages.iter().cloned());
        crate::browser::dashboard::filter_dashboard_urls(urls)
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Route {
    pub id: String,
    pub name: String,
    pub address: String,
    pub note: String,
    pub group: String,
    pub country: String,
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub asn: String,
    pub isp: String,
    pub last_ip: String,
    pub last_latency_ms: Option<u64>,
    #[serde(default)]
    pub recent_latencies: Vec<i32>,
    pub last_error: String,
    pub last_checked_at: u64,
    pub created: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteView {
    pub id: String,
    pub name: String,
    pub address_display: String,
    pub scheme: String,
    pub host_port: String,
    pub has_auth: bool,
    pub note: String,
    pub group: String,
    pub country: String,
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub asn: String,
    pub isp: String,
    pub last_ip: String,
    pub last_latency_ms: Option<u64>,
    pub recent_latencies: Vec<i32>,
    pub last_error: String,
    pub last_checked_at: u64,
    pub created: u64,
}

impl Route {
    pub fn record_probe_latency(&mut self, ok: bool, ms: u64) {
        let sample: i32 = if ok {
            (ms.min(i32::MAX as u64) as i32).max(1)
        } else {
            -1
        };
        self.recent_latencies.push(sample);
        if self.recent_latencies.len() > 6 {
            let drain = self.recent_latencies.len() - 6;
            self.recent_latencies.drain(0..drain);
        }
    }

    pub fn new_id() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        format!(
            "rt-{}-{}-{}",
            now(),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn view(&self) -> RouteView {
        let parts = proxy_parts(&self.address).ok().flatten();
        RouteView {
            id: self.id.clone(),
            name: self.name.clone(),
            address_display: proxy_display(&self.address),
            scheme: parts
                .as_ref()
                .map(|p| p.scheme.clone())
                .unwrap_or_else(|| "http".into()),
            host_port: parts
                .as_ref()
                .map(|p| p.host_port.clone())
                .unwrap_or_default(),
            has_auth: parts.is_some_and(|p| p.credentials.is_some()),
            note: self.note.clone(),
            group: self.group.clone(),
            country: self.country.clone(),
            country_code: self.country_code.clone(),
            city: self.city.clone(),
            timezone: self.timezone.clone(),
            asn: self.asn.clone(),
            isp: self.isp.clone(),
            last_ip: self.last_ip.clone(),
            last_latency_ms: self.last_latency_ms,
            recent_latencies: self.recent_latencies.clone(),
            last_error: self.last_error.clone(),
            last_checked_at: self.last_checked_at,
            created: self.created,
        }
    }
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
}

fn default_close_behavior() -> String {
    "ask".into()
}

fn default_auto_check_updates() -> bool {
    true
}

fn default_true() -> bool {
    true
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: u64,
    pub at: u64,
    pub level: String,
    pub message: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveWindow {
    pub id: u32,
    pub name: String,
    pub tabs: Vec<String>,
    pub active: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveSession {
    pub at: u64,
    pub windows: Vec<LiveWindow>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub name: String,
    pub label: String,
    pub count: usize,
    pub running: usize,
    pub favorite: bool,
    pub layout: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bundle {
    pub format: String,
    pub profiles: Vec<ProfileConfig>,
}

impl Bundle {
    pub fn read(text: &str) -> Result<Self> {
        if text.len() > 2 * 1024 * 1024 {
            return Err("导入文件超过 2 MB".into());
        }
        let source = text.trim_start_matches('\u{feff}');
        if !source.trim_start().starts_with('{') {
            return Ok(Self {
                format: SETTINGS_FORMAT.into(),
                profiles: parse_tabular(source)?,
            });
        }
        let mut value: Self = serde_json::from_str(source)
            .map_err(|_| "不是有效的 LumaBrowse 配置，请检查 JSON 格式和字段")?;
        if !matches!(value.format.as_str(), SETTINGS_FORMAT | SETTINGS_FORMAT_V1)
            || value.profiles.is_empty()
            || value.profiles.len() > MAX_BATCH
        {
            return Err("文件版本不支持或窗口数量不在 1～100 之间".into());
        }
        for c in &mut value.profiles {
            c.normalize()?;
            c.clear_local_bindings();
            if !c.proxy.is_empty() {
                return Err("导入不接受代理设置，请导入后在本机单独配置".into());
            }
        }
        Ok(value)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileBackup {
    pub format: String,
    pub exported_at: u64,
    pub profile: BackupProfile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupProfile {
    pub config: ProfileConfig,
    pub bookmarks: Vec<String>,
    #[serde(default)]
    pub bookmark_titles: BTreeMap<String, String>,
    pub color: u8,
    pub favorite: bool,
    pub pinned: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDiffItem {
    pub field: &'static str,
    pub label: &'static str,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPreview {
    pub encrypted: bool,
    pub exported_at: u64,
    pub profile_name: String,
    pub changes: Vec<BackupDiffItem>,
}

impl ProfileBackup {
    pub fn export(p: &Profile) -> Result<String> {
        let mut config = p.config.clone();
        config.proxy.clear();
        config.clear_local_bindings();
        config.fingerprint.clear_ips();
        let backup = Self {
            format: BACKUP_FORMAT.into(),
            exported_at: now(),
            profile: BackupProfile {
                config,
                bookmarks: p.bookmarks.clone(),
                bookmark_titles: p.bookmark_titles.clone(),
                color: p.color,
                favorite: p.favorite,
                pinned: p.pinned,
            },
        };
        let text = serde_json::to_string_pretty(&backup)?;
        if text.len() > BACKUP_LIMIT {
            return Err("备份超过 32 MB".into());
        }
        Ok(text)
    }

    pub fn read(raw: &str) -> Result<(Self, bool)> {
        if raw.len() > BACKUP_LIMIT {
            return Err("备份超过 32 MB".into());
        }
        let (plain, encrypted) = vault::decrypt_backup_json(raw)?;
        let mut backup: Self = serde_json::from_str(plain.trim_start_matches('\u{feff}'))
            .map_err(|_| "不是有效的 LumaBrowse 窗口备份")?;
        if !matches!(backup.format.as_str(), BACKUP_FORMAT | BACKUP_FORMAT_V1)
            || backup.profile.color > 7
            || backup.profile.bookmarks.len() > 1000
            || backup.profile.bookmarks.iter().any(|u| !valid(u))
        {
            return Err("窗口备份版本、颜色或收藏无效".into());
        }
        backup.profile.config.normalize()?;
        backup.profile.config.clear_local_bindings();
        backup.profile.config.fingerprint.clear_ips();
        Ok((backup, encrypted))
    }

    pub fn diff(&self, target: &Profile) -> Vec<BackupDiffItem> {
        let pairs: [(&'static str, &'static str, String, String); 11] = [
            (
                "name",
                "窗口名称",
                target.config.name.clone(),
                self.profile.config.name.clone(),
            ),
            (
                "group",
                "所属项目",
                target.config.group.clone(),
                self.profile.config.group.clone(),
            ),
            (
                "note",
                "备注",
                target.config.note.clone(),
                self.profile.config.note.clone(),
            ),
            (
                "runtime",
                "运行内核",
                target.config.runtime.clone(),
                self.profile.config.runtime.clone(),
            ),
            (
                "tags",
                "标签",
                target.config.tags.join(", "),
                self.profile.config.tags.join(", "),
            ),
            (
                "fingerprint.os",
                "操作系统",
                format!(
                    "{} {}",
                    target.config.fingerprint.os, target.config.fingerprint.os_version
                ),
                format!(
                    "{} {}",
                    self.profile.config.fingerprint.os, self.profile.config.fingerprint.os_version
                ),
            ),
            (
                "fingerprint.browserVersion",
                "浏览器版本",
                target.config.fingerprint.browser_version.clone(),
                self.profile.config.fingerprint.browser_version.clone(),
            ),
            (
                "fingerprint.timezone",
                "时区",
                target.config.fingerprint.timezone.clone(),
                self.profile.config.fingerprint.timezone.clone(),
            ),
            (
                "fingerprint.languages",
                "语言",
                target.config.fingerprint.languages.join(", "),
                self.profile.config.fingerprint.languages.join(", "),
            ),
            (
                "fingerprint.webrtc",
                "WebRTC",
                target.config.fingerprint.webrtc.clone(),
                self.profile.config.fingerprint.webrtc.clone(),
            ),
            (
                "bookmarks",
                "收藏数量",
                target.bookmarks.len().to_string(),
                self.profile.bookmarks.len().to_string(),
            ),
        ];
        pairs
            .into_iter()
            .filter(|(_, _, a, b)| a != b)
            .map(|(field, label, before, after)| BackupDiffItem {
                field,
                label,
                before,
                after,
            })
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Library {
    pub profiles: Vec<Profile>,
    pub next_id: u32,
    pub groups: Vec<String>,
    pub templates: Vec<ProfileConfig>,
    pub routes: Vec<Route>,
    pub accounts: Vec<PlatformAccount>,
    #[serde(default)]
    pub deleted_accounts: BTreeMap<String, i64>,
    pub extensions: Vec<ExtensionEntry>,
    pub prefs: Preferences,
    pub version: u32,
}

impl Default for Library {
    fn default() -> Self {
        Self::empty()
    }
}

impl Library {
    pub fn empty() -> Self {
        Self {
            profiles: vec![],
            next_id: 1,
            groups: vec![],
            templates: vec![],
            routes: vec![],
            accounts: vec![],
            deleted_accounts: BTreeMap::new(),
            extensions: vec![],
            prefs: Preferences::default(),
            version: 4,
        }
    }

    pub fn seed_defaults() -> Self {
        Self::seed_defaults_aligned(None)
    }

    pub fn seed_defaults_aligned(align_major: Option<&str>) -> Self {
        let mut db = Self::empty();
        if let Some(major) = align_major.filter(|s| !s.trim().is_empty()) {
            db.prefs.quick.fingerprint.align_to_kernel_major(major);
        }
        let mut c1 = ProfileConfig {
            name: "日常工作区".into(),
            note: "默认隔离浏览器环境".into(),
            ..Default::default()
        };
        c1.fingerprint = FingerprintConfig::generate(
            Some("windows"),
            Some(&c1.fingerprint),
            "all",
            align_major.filter(|s| !s.trim().is_empty()),
        );
        let _ = db.save_profile(0, c1, 1);
        db
    }

    pub fn map_secrets(
        &mut self,
        proxy_fn: impl Fn(&str) -> Result<String>,
        secret_fn: impl Fn(&str) -> Result<String>,
    ) -> Result<()> {
        for p in &mut self.profiles {
            p.config.proxy = proxy_fn(&p.config.proxy)?;
        }
        for r in &mut self.routes {
            r.address = proxy_fn(&r.address)?;
        }
        for acc in &mut self.accounts {
            acc.password = secret_fn(&acc.password)?;
            acc.totp_secret = secret_fn(&acc.totp_secret)?;
        }
        self.prefs.quick.proxy = proxy_fn(&self.prefs.quick.proxy)?;
        self.prefs.api_token = secret_fn(&self.prefs.api_token)?;
        Ok(())
    }

    pub fn encrypted_proxy_count(&self) -> usize {
        self.profiles
            .iter()
            .filter(|p| proxy_has_auth(&p.config.proxy))
            .count()
            + self
                .routes
                .iter()
                .filter(|r| proxy_has_auth(&r.address))
                .count()
    }

    pub fn encrypted_account_count(&self) -> usize {
        self.accounts
            .iter()
            .filter(|a| !a.password.is_empty() || !a.totp_secret.is_empty())
            .count()
    }

    pub fn get(&self, id: u32) -> Result<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| "找不到指定的浏览器窗口".into())
    }

    pub fn get_mut(&mut self, id: u32) -> Result<&mut Profile> {
        self.profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| "找不到指定的浏览器窗口".into())
    }

    pub fn find_by_sync_uuid(&self, sync_uuid: &str) -> Option<&Profile> {
        let target = sync_uuid.trim();
        if target.is_empty() {
            return None;
        }
        self.profiles
            .iter()
            .find(|p| p.sync_uuid.eq_ignore_ascii_case(target))
    }

    pub fn find_by_sync_uuid_mut(&mut self, sync_uuid: &str) -> Option<&mut Profile> {
        let target = sync_uuid.trim();
        if target.is_empty() {
            return None;
        }
        self.profiles
            .iter_mut()
            .find(|p| p.sync_uuid.eq_ignore_ascii_case(target))
    }

    /// Lazily assigns unique immutable UUIDv4 `sync_uuid` values to any legacy profile
    /// lacking one (or deduplicates collisions). Returns `true` if any profile changed.
    pub fn ensure_sync_uuids(&mut self) -> bool {
        let mut seen = HashSet::with_capacity(self.profiles.len());
        let mut changed = false;
        for p in &mut self.profiles {
            if p.ensure_sync_uuid() {
                changed = true;
            }
            let key = p.sync_uuid.to_ascii_lowercase();
            if !seen.insert(key) {
                p.sync_uuid = new_sync_uuid();
                seen.insert(p.sync_uuid.to_ascii_lowercase());
                changed = true;
            }
            if p.sync_revision == 0 {
                p.sync_revision = 1;
                changed = true;
            }
        }
        changed
    }

    pub fn ensure_group(&mut self, group: &str) {
        if !group.is_empty() && !self.groups.iter().any(|g| g == group) {
            self.groups.push(group.to_owned());
        }
    }

    pub fn save_profile(
        &mut self,
        id: u32,
        mut config: ProfileConfig,
        count: usize,
    ) -> Result<Vec<u32>> {
        if id > 0 {
            let existing_proxy = self.get(id)?.config.proxy.clone();
            if config.proxy == KEEP_PROXY_SENTINEL {
                config.proxy = existing_proxy;
            }
            config.normalize()?;
            let group = config.group.clone();
            let p = self.get_mut(id)?;
            p.config = config;
            p.bump_sync_revision();
            self.ensure_group(&group);
            return Ok(vec![id]);
        }

        if !(1..=MAX_CREATE_BATCH).contains(&count) {
            return Err("单次最多批量创建 500 个窗口".into());
        }
        if self.profiles.len() + count > MAX_PROFILES {
            return Err(format!("最多支持 {MAX_PROFILES} 个窗口").into());
        }
        if config.proxy == KEEP_PROXY_SENTINEL {
            config.proxy.clear();
        }
        config.normalize()?;
        let base_name = config.name.clone();
        let group = config.group.clone();
        let ts = now();
        let mut created_ids = Vec::with_capacity(count);
        for i in 0..count {
            let mut item = config.clone();
            if count > 1 {
                let prefix: String = base_name.chars().take(34).collect();
                item.name = format!("{prefix} {:02}", i + 1);
                item.fingerprint = config.fingerprint.randomize_for_batch(i);
            }
            let pid = self.next_id;
            self.next_id += 1;
            self.profiles.push(Profile {
                id: pid,
                config: item,
                created: ts,
                modified: ts,
                sync_uuid: new_sync_uuid(),
                sync_to_phone: false,
                sync_revision: 1,
                mobile_fingerprint: None,
                last_synced_from_phone_at: None,
                phone_handoff_pending: false,
                ..Default::default()
            });
            created_ids.push(pid);
        }
        self.ensure_group(&group);
        Ok(created_ids)
    }

    pub fn clone_profile(&mut self, id: u32) -> Result<Profile> {
        if self.profiles.len() >= MAX_PROFILES {
            return Err(format!("最多支持 {MAX_PROFILES} 个窗口").into());
        }
        let src = self.get(id)?.clone();
        let mut config = src.config.clone();
        let base: String = config.name.chars().take(33).collect();
        let mut candidate = format!("{base} 副本");
        let mut n = 2u32;
        while self.profiles.iter().any(|p| p.config.name == candidate) {
            candidate = format!("{base} 副本 {n}");
            n += 1;
        }
        config.name = candidate;
        config.fingerprint = FingerprintConfig::generate(
            Some(&config.fingerprint.os),
            Some(&config.fingerprint),
            "noise",
            None,
        );
        let pid = self.next_id;
        self.next_id += 1;
        let ts = now();
        let cloned = Profile {
            id: pid,
            config,
            color: src.color,
            created: ts,
            modified: ts,
            sync_uuid: new_sync_uuid(),
            sync_to_phone: false,
            sync_revision: 1,
            mobile_fingerprint: None,
            last_synced_from_phone_at: None,
            phone_handoff_pending: false,
            ..Default::default()
        };
        self.profiles.push(cloned.clone());
        Ok(cloned)
    }

    /// Smart batch derivation from a source profile in one atomic operation:
    /// - Inherits project, extensions, bookmarks, startup pages, runtime & window preferences
    /// - Optionally generates strictly pairwise-unique 46-item fingerprints (Seed / MAC / DeviceName)
    /// - Optionally auto-assigns proxies from a chosen proxy group (with unique-only anti-collision guard)
    #[allow(clippy::too_many_arguments)]
    pub fn batch_clone_profile(
        &mut self,
        source_id: u32,
        count: usize,
        name_prefix: &str,
        start_index: u32,
        unique_fingerprints: bool,
        proxy_group: Option<&str>,
        unique_proxy_only: bool,
        fastest_healthy_only: bool,
        align_major: Option<&str>,
    ) -> Result<Vec<Profile>> {
        if !(1..=100).contains(&count) {
            return Err("单次批量衍生克隆数量范围为 1～100 个".into());
        }
        if self.profiles.len() + count > MAX_PROFILES {
            return Err(format!("最多支持 {MAX_PROFILES} 个窗口").into());
        }
        let src = self.get(source_id)?.clone();
        let raw_prefix = if name_prefix.trim().is_empty() {
            src.config.name.clone()
        } else {
            label(name_prefix, 32, true)?
        };
        let prefix: String = raw_prefix.chars().take(32).collect();

        // Resolve optional proxy pool candidates
        let assigned_routes: Vec<Option<Route>> =
            if let Some(grp) = proxy_group.map(str::trim).filter(|g| !g.is_empty()) {
                let bound_addrs: HashSet<String> = self
                    .profiles
                    .iter()
                    .filter(|p| p.trashed == 0 && !p.archived && !p.config.proxy.is_empty())
                    .map(|p| p.config.proxy.clone())
                    .collect();
                let mut candidates: Vec<Route> = self
                    .routes
                    .iter()
                    .filter(|r| match grp {
                        "__all__" => true,
                        "__ungrouped__" => r.group.is_empty(),
                        other => r.group == other,
                    })
                    .cloned()
                    .collect();
                if fastest_healthy_only {
                    candidates.retain(|r| r.last_error.is_empty());
                    if candidates.is_empty() {
                        return Err(format!(
                            "代理分组「{grp}」中没有健康可用线路（均处于异常/超时状态），已拦截分配"
                        )
                        .into());
                    }
                    candidates.sort_by_key(|r| {
                        let bound_rank: u8 = u8::from(bound_addrs.contains(&r.address));
                        let probed_rank: u8 = u8::from(r.last_latency_ms.is_none());
                        let lat = r.last_latency_ms.unwrap_or(u64::MAX / 2);
                        (bound_rank, probed_rank, lat, r.created)
                    });
                }
                if unique_proxy_only {
                    candidates.retain(|r| !bound_addrs.contains(&r.address));
                }
                if candidates.is_empty() {
                    return Err(format!("所选代理分组「{grp}」中没有可分配的代理节点").into());
                }
                if unique_proxy_only && candidates.len() < count {
                    return Err(format!(
                        "独享模式下可用未分配代理仅剩 {} 条，不足以分配给 {} 个衍生窗口",
                        candidates.len(),
                        count
                    )
                    .into());
                }
                (0..count)
                    .map(|i| Some(candidates[i % candidates.len()].clone()))
                    .collect()
            } else {
                vec![None; count]
            };

        let mut used_seeds: HashSet<u64> = self
            .profiles
            .iter()
            .map(|p| p.config.fingerprint.seed)
            .collect();
        let mut used_macs: HashSet<String> = self
            .profiles
            .iter()
            .map(|p| p.config.fingerprint.mac_address.clone())
            .collect();
        let mut used_devices: HashSet<String> = self
            .profiles
            .iter()
            .map(|p| p.config.fingerprint.device_name.clone())
            .collect();

        let ts = now();
        let mut created = Vec::with_capacity(count);
        for (i, maybe_route) in assigned_routes.into_iter().enumerate() {
            let mut config = src.config.clone();
            config.name = format!("{prefix} {:02}", start_index.saturating_add(i as u32));

            if unique_fingerprints {
                let mut fp = FingerprintConfig::generate(
                    Some(&src.config.fingerprint.os),
                    Some(&src.config.fingerprint),
                    "all",
                    align_major.filter(|s| !s.trim().is_empty()),
                );
                // Preserve source's explicit timezone/language/WebRTC/noise preferences when non-default
                fp.timezone_mode = src.config.fingerprint.timezone_mode.clone();
                fp.timezone = src.config.fingerprint.timezone.clone();
                fp.language_mode = src.config.fingerprint.language_mode.clone();
                fp.languages = src.config.fingerprint.languages.clone();
                fp.webrtc = src.config.fingerprint.webrtc.clone();
                fp.canvas = src.config.fingerprint.canvas.clone();
                fp.audio = src.config.fingerprint.audio.clone();
                fp.webgl_image = src.config.fingerprint.webgl_image.clone();
                fp.webgl_metadata = src.config.fingerprint.webgl_metadata.clone();
                fp.client_rects = src.config.fingerprint.client_rects.clone();

                // Guarantee strict pairwise uniqueness for Seed, MAC, and Device Name
                let mut salt = (i as u64) + 1;
                while used_seeds.contains(&fp.seed)
                    || used_macs.contains(&fp.mac_address)
                    || used_devices.contains(&fp.device_name)
                {
                    let rerolled = fp.randomize_for_batch(salt as usize);
                    fp.seed = rerolled.seed;
                    fp.mac_address = rerolled.mac_address;
                    fp.device_name = rerolled.device_name;
                    salt += 1;
                }
                used_seeds.insert(fp.seed);
                used_macs.insert(fp.mac_address.clone());
                used_devices.insert(fp.device_name.clone());
                config.fingerprint = fp;
            }

            if let Some(route) = maybe_route {
                config.proxy = route.address.clone();
                if !route.timezone.is_empty() {
                    config.fingerprint.timezone_mode = "custom".into();
                    config.fingerprint.timezone = route.timezone.clone();
                }
                if !route.country_code.is_empty() {
                    config.fingerprint.language_mode = "custom".into();
                    config.fingerprint.languages =
                        crate::network::probe::languages_for_country(&route.country_code);
                }
            }

            config.normalize()?;
            let pid = self.next_id;
            self.next_id += 1;
            let derived = Profile {
                id: pid,
                config,
                bookmarks: src.bookmarks.clone(),
                bookmark_titles: src.bookmark_titles.clone(),
                color: src.color,
                created: ts,
                modified: ts,
                sync_uuid: new_sync_uuid(),
                sync_to_phone: false,
                sync_revision: 1,
                mobile_fingerprint: None,
                last_synced_from_phone_at: None,
                phone_handoff_pending: false,
                ..Default::default()
            };
            self.profiles.push(derived.clone());
            created.push(derived);
        }

        let src_group = src.config.group.clone();
        self.ensure_group(&src_group);
        Ok(created)
    }

    /// Safely deduplicates routes with identical `(scheme, host, port, credentials)` while keeping
    /// the healthiest/fastest probed entry and remapping bound profiles with 0 broken links.
    pub fn deduplicate_routes(&mut self) -> DeduplicateRoutesReport {
        use crate::network::address::proxy_parts;

        let canonical_key = |addr: &str| -> String {
            match proxy_parts(addr) {
                Ok(Some(p)) => {
                    let auth = p
                        .credentials
                        .as_ref()
                        .map(|(u, pw)| format!("{u}:{pw}"))
                        .unwrap_or_default();
                    format!(
                        "{}|{}|{}|{}",
                        p.scheme,
                        p.host.to_ascii_lowercase(),
                        p.port,
                        auth
                    )
                }
                _ => addr.trim().to_ascii_lowercase(),
            }
        };

        let route_score = |r: &Route| -> (u8, u64, u8, u64) {
            // Lower tuple is better!
            let health_rank = if r.last_error.is_empty() && r.last_latency_ms.is_some() {
                0
            } else if r.last_error.is_empty() {
                1
            } else {
                2
            };
            let latency = r.last_latency_ms.unwrap_or(u64::MAX / 2);
            let geo_rank = if !r.country_code.is_empty() { 0 } else { 1 };
            (health_rank, latency, geo_rank, r.created)
        };

        let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (idx, r) in self.routes.iter().enumerate() {
            grouped
                .entry(canonical_key(&r.address))
                .or_default()
                .push(idx);
        }

        let mut keep_flags = vec![false; self.routes.len()];
        let mut remap_addrs: BTreeMap<String, String> = BTreeMap::new();
        let mut removed = 0usize;

        for indices in grouped.values() {
            let Some(&best_idx) = indices
                .iter()
                .min_by_key(|&&idx| route_score(&self.routes[idx]))
            else {
                continue;
            };
            keep_flags[best_idx] = true;
            let winner_addr = self.routes[best_idx].address.clone();
            let mut merged_group = self.routes[best_idx].group.clone();
            let mut merged_note = self.routes[best_idx].note.clone();

            for &idx in indices {
                if idx == best_idx {
                    continue;
                }
                removed += 1;
                let dup_addr = self.routes[idx].address.clone();
                if dup_addr != winner_addr {
                    remap_addrs.insert(dup_addr, winner_addr.clone());
                }
                if merged_group.is_empty() && !self.routes[idx].group.is_empty() {
                    merged_group = self.routes[idx].group.clone();
                }
                if merged_note.is_empty() && !self.routes[idx].note.is_empty() {
                    merged_note = self.routes[idx].note.clone();
                }
            }
            self.routes[best_idx].group = merged_group;
            self.routes[best_idx].note = merged_note;
        }

        let mut kept_routes = Vec::with_capacity(self.routes.len().saturating_sub(removed));
        for (idx, r) in self.routes.drain(..).enumerate() {
            if keep_flags[idx] {
                kept_routes.push(r);
            }
        }
        self.routes = kept_routes;

        let mut remapped_profiles = 0usize;
        if !remap_addrs.is_empty() {
            for p in &mut self.profiles {
                if let Some(target_addr) = remap_addrs.get(&p.config.proxy) {
                    p.config.proxy = target_addr.clone();
                    p.modified = now();
                    remapped_profiles += 1;
                }
            }
        }

        DeduplicateRoutesReport {
            removed,
            kept: self.routes.len(),
            remapped_profiles,
        }
    }

    pub fn delete_profiles(&mut self, ids: &[u32], permanent: bool) {
        let set: HashSet<u32> = ids.iter().copied().collect();
        if permanent {
            self.profiles.retain(|p| !set.contains(&p.id));
            for acc in &mut self.accounts {
                if set.contains(&acc.profile_id) {
                    acc.profile_id = 0;
                }
            }
        } else {
            let ts = now();
            for p in &mut self.profiles {
                if set.contains(&p.id) {
                    p.archived = true;
                    p.trashed = ts;
                    p.pinned = false;
                }
            }
        }
    }

    pub fn restore_profiles(&mut self, ids: &[u32]) {
        let set: HashSet<u32> = ids.iter().copied().collect();
        for p in &mut self.profiles {
            if set.contains(&p.id) {
                p.archived = false;
                p.trashed = 0;
                p.modified = now();
            }
        }
    }

    pub fn reorder_profiles(&mut self, ordered_ids: &[u32]) {
        let mut order: BTreeMap<u32, usize> = BTreeMap::new();
        for (idx, &id) in ordered_ids.iter().enumerate() {
            order.entry(id).or_insert(idx);
        }
        self.profiles
            .sort_by_key(|p| order.get(&p.id).copied().unwrap_or(usize::MAX));
    }

    pub fn save_route(
        &mut self,
        id: Option<&str>,
        name: &str,
        address: &str,
        note: &str,
        group: &str,
    ) -> Result<Route> {
        let (parsed_name, normalized) = normalize_proxy_line(address)?;
        let final_name = if name.trim().is_empty() {
            parsed_name
        } else {
            label(name, 40, true)?
        };
        let note = label(note, 180, false)?;
        let group = label(group, 30, false)?;
        if let Some(id) = id.filter(|s| !s.is_empty())
            && let Some(existing) = self.routes.iter_mut().find(|r| r.id == id)
        {
            existing.name = final_name;
            existing.address = normalized;
            existing.note = note;
            existing.group = group;
            return Ok(existing.clone());
        }
        let route = Route {
            id: Route::new_id(),
            name: final_name,
            address: normalized,
            note,
            group,
            created: now(),
            ..Default::default()
        };
        self.routes.push(route.clone());
        Ok(route)
    }

    pub fn batch_import_routes(&mut self, raw_text: &str, group: &str) -> Result<usize> {
        let group = label(group, 30, false)?;
        let lines: Vec<&str> = raw_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        if lines.is_empty() || lines.len() > MAX_CREATE_BATCH {
            return Err("每次可批量导入 1～500 条代理".into());
        }
        let mut staged = Vec::with_capacity(lines.len());
        let mut seen: HashSet<String> = self.routes.iter().map(|r| r.address.clone()).collect();
        for (idx, line) in lines.iter().enumerate() {
            let (name, addr) =
                normalize_proxy_line(line).map_err(|e| format!("第 {} 行 · {e}", idx + 1))?;
            if !seen.insert(addr.clone()) {
                return Err(format!("第 {} 行的代理已存在", idx + 1).into());
            }
            staged.push(Route {
                id: Route::new_id(),
                name,
                address: addr,
                group: group.clone(),
                created: now(),
                ..Default::default()
            });
        }
        let count = staged.len();
        self.routes.extend(staged);
        Ok(count)
    }

    pub fn delete_routes(&mut self, ids: &[String]) {
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.routes.retain(|r| !set.contains(r.id.as_str()));
    }

    pub fn save_account(
        &mut self,
        mut acc: PlatformAccount,
        keep_pw: bool,
        keep_totp: bool,
    ) -> Result<PlatformAccount> {
        if !acc.id.is_empty()
            && let Some(existing) = self.accounts.iter().find(|a| a.id == acc.id)
        {
            if keep_pw && acc.password.is_empty() {
                acc.password = existing.password.clone();
            }
            if keep_totp && acc.totp_secret.is_empty() {
                acc.totp_secret = existing.totp_secret.clone();
            }
        }
        acc.normalize()?;
        acc.updated = now();
        acc.updated_ms = now_ms();
        self.deleted_accounts.remove(&acc.id);
        if let Some(existing) = self.accounts.iter_mut().find(|a| a.id == acc.id) {
            *existing = acc.clone();
            return Ok(acc);
        }
        if self.accounts.len() >= MAX_ACCOUNTS {
            return Err(format!("最多保存 {MAX_ACCOUNTS} 个平台账号").into());
        }
        self.accounts.push(acc.clone());
        Ok(acc)
    }

    /// Atomic single-pass batch insert/upsert of platform accounts (validated before committing).
    pub fn batch_save_accounts(
        &mut self,
        inputs: Vec<PlatformAccount>,
    ) -> Result<Vec<PlatformAccount>> {
        if inputs.is_empty() {
            return Err("批量导入账号列表为空".into());
        }
        if inputs.len() > 500 {
            return Err("单次最多批量导入 500 条平台账号".into());
        }
        let ts = now();
        let ts_ms = now_ms();
        let mut staged = Vec::with_capacity(inputs.len());
        let mut existing_index: std::collections::HashMap<String, usize> = self
            .accounts
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();
        let mut new_count = 0usize;
        for (idx, mut acc) in inputs.into_iter().enumerate() {
            let is_existing = !acc.id.is_empty() && existing_index.contains_key(&acc.id);
            if !is_existing {
                new_count += 1;
            }
            acc.normalize()
                .map_err(|e| format!("第 {} 条账号格式无效：{}", idx + 1, e))?;
            acc.updated = ts;
            acc.updated_ms = ts_ms;
            staged.push(acc);
        }
        if self.accounts.len() + new_count > MAX_ACCOUNTS {
            return Err(format!("最多保存 {MAX_ACCOUNTS} 个平台账号").into());
        }
        for acc in &staged {
            self.deleted_accounts.remove(&acc.id);
            if let Some(&pos) = existing_index.get(&acc.id) {
                self.accounts[pos] = acc.clone();
            } else {
                let pos = self.accounts.len();
                existing_index.insert(acc.id.clone(), pos);
                self.accounts.push(acc.clone());
            }
        }
        Ok(staged)
    }

    pub fn delete_account(&mut self, id: &str) {
        let before = self.accounts.len();
        self.accounts.retain(|a| a.id != id);
        if self.accounts.len() < before && !id.trim().is_empty() {
            self.deleted_accounts.insert(id.to_owned(), now_ms());
            if self.deleted_accounts.len() > 5000 {
                // Prune oldest tombstone entries
                let mut by_age: Vec<(String, i64)> = self
                    .deleted_accounts
                    .iter()
                    .map(|(k, &v)| (k.clone(), v))
                    .collect();
                by_age.sort_by_key(|(_, ts)| *ts);
                for (k, _) in by_age.into_iter().take(500) {
                    self.deleted_accounts.remove(&k);
                }
            }
        }
    }

    pub fn save_project(&mut self, name: &str) -> Result<()> {
        let name = label(name, 30, true)?;
        if name == "默认项目" {
            return Err("不能使用保留项目名".into());
        }
        if self.groups.iter().any(|g| g == &name) {
            return Err("该项目已存在".into());
        }
        self.groups.push(name);
        Ok(())
    }

    pub fn rename_project(&mut self, old: &str, new_name: &str) -> Result<()> {
        let new_name = label(new_name, 30, true)?;
        if old.is_empty() || old == "默认项目" || new_name == "默认项目" {
            return Err("不能重命名默认项目".into());
        }
        if old != new_name && self.groups.iter().any(|g| g == &new_name) {
            return Err("目标项目名称已存在".into());
        }
        for g in &mut self.groups {
            if g == old {
                *g = new_name.clone();
            }
        }
        for p in &mut self.profiles {
            if p.config.group == old {
                p.config.group = new_name.clone();
                p.modified = now();
            }
        }
        self.prefs.rename_project(old, &new_name);
        Ok(())
    }

    pub fn delete_project(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        self.groups.retain(|g| g != name);
        for p in &mut self.profiles {
            if p.config.group == name {
                p.config.group.clear();
                p.modified = now();
            }
        }
        self.prefs.rename_project(name, "");
    }

    pub fn update_tag(&mut self, old: &str, new_name: &str, color: u8) -> Result<()> {
        let new_name = label(new_name, 16, old.is_empty())?;
        if color > 7 || new_name.contains([',', '，', '、']) {
            return Err("请检查标签名称或颜色".into());
        }
        if !old.is_empty() {
            self.prefs.tags.remove(old);
            for p in &mut self.profiles {
                if p.config.tags.iter().any(|t| t == old) {
                    p.config.tags.retain(|t| t != old);
                    if !new_name.is_empty() && !p.config.tags.contains(&new_name) {
                        p.config.tags.push(new_name.clone());
                    }
                    p.modified = now();
                }
            }
        }
        if !new_name.is_empty() {
            self.prefs.tags.insert(new_name, color);
        }
        Ok(())
    }

    pub fn project_summaries(&self, running_ids: &HashSet<u32>) -> Vec<ProjectSummary> {
        let mut names = vec![String::new()];
        let mut seen = HashSet::new();
        seen.insert(String::new());
        for g in &self.groups {
            if !g.is_empty() && seen.insert(g.clone()) {
                names.push(g.clone());
            }
        }
        let mut tallies: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for p in &self.profiles {
            if p.archived {
                continue;
            }
            if !p.config.group.is_empty() && seen.insert(p.config.group.clone()) {
                names.push(p.config.group.clone());
            }
            let entry = tallies.entry(p.config.group.as_str()).or_insert((0, 0));
            entry.0 += 1;
            if running_ids.contains(&p.id) {
                entry.1 += 1;
            }
        }
        let fav_set: HashSet<&str> = self
            .prefs
            .favorite_projects
            .iter()
            .map(String::as_str)
            .collect();
        let mut summaries: Vec<ProjectSummary> = names
            .into_iter()
            .map(|name| {
                let (count, running) = tallies.get(name.as_str()).copied().unwrap_or((0, 0));
                let favorite = fav_set.contains(name.as_str());
                let layout = self
                    .prefs
                    .project_layouts
                    .get(&name)
                    .cloned()
                    .unwrap_or_else(|| "grid".into());
                ProjectSummary {
                    label: if name.is_empty() {
                        "默认项目".into()
                    } else {
                        name.clone()
                    },
                    name,
                    count,
                    running,
                    favorite,
                    layout,
                }
            })
            .collect();
        summaries.sort_by_key(|s| !s.favorite);
        summaries
    }

    pub fn export_settings_json(&self) -> Result<String> {
        let profiles: Vec<ProfileConfig> = self
            .profiles
            .iter()
            .filter(|p| !p.archived)
            .take(MAX_BATCH)
            .map(|p| {
                let mut c = p.config.clone();
                c.proxy.clear();
                c.clear_local_bindings();
                c.fingerprint.clear_identifiers();
                c
            })
            .collect();
        let bundle = Bundle {
            format: SETTINGS_FORMAT.into(),
            profiles,
        };
        Ok(serde_json::to_string_pretty(&bundle)?)
    }

    /// Allowlisted public metadata snapshot for `lumactl.exe` (never contains secrets, notes, URLs, or cookies).
    pub(crate) fn public_bytes(&self) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Summary<'a> {
            version: &'static str,
            api_enabled: bool,
            windows: Vec<Window<'a>>,
            projects: Vec<ProjectSummary>,
            project_layouts: &'a BTreeMap<String, String>,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Window<'a> {
            id: u32,
            name: &'a str,
            runtime: &'a str,
            extensions_count: usize,
            group: &'a str,
            tags: &'a [String],
            favorite: bool,
            connection: String,
            fingerprint: Fingerprint<'a>,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Fingerprint<'a> {
            enabled: bool,
            os: &'a str,
            os_version: &'a str,
            browser_version: &'a str,
            timezone: &'a str,
            webrtc: &'a str,
            canvas: &'a str,
        }
        let windows = self
            .profiles
            .iter()
            .filter(|p| !p.archived)
            .map(|p| {
                let c = &p.config;
                let label = proxy_display(&c.proxy);
                let scheme = label.split_whitespace().next().unwrap_or_default();
                let connection = if label.ends_with(" (已认证)") {
                    format!("{scheme} (已认证)")
                } else {
                    scheme.to_owned()
                };
                let fp = &c.fingerprint;
                Window {
                    id: p.id,
                    name: &c.name,
                    runtime: &c.runtime,
                    extensions_count: c.extensions.len() + c.extension_ids.len(),
                    group: &c.group,
                    tags: &c.tags,
                    favorite: p.favorite,
                    connection,
                    fingerprint: Fingerprint {
                        enabled: fp.enabled,
                        os: &fp.os,
                        os_version: &fp.os_version,
                        browser_version: &fp.browser_version,
                        timezone: &fp.timezone,
                        webrtc: &fp.webrtc,
                        canvas: &fp.canvas,
                    },
                }
            })
            .collect();
        Ok(serde_json::to_vec(&Summary {
            version: env!("CARGO_PKG_VERSION"),
            api_enabled: self.prefs.api_enabled,
            windows,
            projects: self.project_summaries(&HashSet::new()),
            project_layouts: &self.prefs.project_layouts,
        })?)
    }
    pub fn public_snapshot(&self) -> Value {
        self.public_bytes()
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null)
    }
}

/// CSV / TSV tabular importer (fail-closed on unknown or sensitive columns).
pub fn parse_tabular(text: &str) -> Result<Vec<ProfileConfig>> {
    let clean = text
        .trim_start_matches('\u{feff}')
        .trim_start_matches(['\n', '\r']);
    let first = clean.lines().next().ok_or("文件为空")?;
    let sep = if first.contains('\t') { '\t' } else { ',' };
    let data = split_csv_rows(clean, sep)?;
    if !(2..=MAX_BATCH + 1).contains(&data.len()) {
        return Err("表格需要一行表头以及 1 至 100 条窗口配置".into());
    }
    let mut names = HashSet::new();
    let mut keys = Vec::new();
    for raw in &data[0] {
        let field = match raw.to_lowercase().as_str() {
            "窗口名称" | "name" => "name",
            "项目" | "group" | "project" => "group",
            "标签" | "tags" => "tags",
            "启动网址" | "网址" | "urls" | "home" => "home",
            "备注" | "note" => "note",
            "搜索引擎" | "engine" => "engine",
            _ => return Err("表格只支持窗口名称、项目、标签、启动网址、搜索引擎和备注".into()),
        };
        if !names.insert(field) {
            return Err("表格中存在重复列".into());
        }
        keys.push(field);
    }
    if !names.contains("name") {
        return Err("缺少「窗口名称」列".into());
    }
    let mut result = Vec::new();
    for (n, line) in data.iter().enumerate().skip(1) {
        if line.len() != keys.len() {
            return Err(format!("第 {} 行的列数与表头不一致", n + 1).into());
        }
        let mut c = ProfileConfig::default();
        for (key, value) in keys.iter().zip(line) {
            if value.is_empty() {
                continue;
            }
            match *key {
                "name" => c.name = value.clone(),
                "group" => c.group = value.clone(),
                "note" => c.note = value.clone(),
                "engine" => {
                    c.engine = match value.to_lowercase().as_str() {
                        "必应" | "microsoft bing" => "bing".into(),
                        "百度" => "baidu".into(),
                        x => x.into(),
                    };
                }
                "tags" => {
                    c.tags = value
                        .split([',', '，', '|', '、'])
                        .map(str::to_owned)
                        .collect();
                }
                "home" => {
                    let mut list = value
                        .split(['|', '\n', '\r'])
                        .map(str::trim)
                        .filter(|v| !v.is_empty());
                    c.home = list.next().unwrap_or("").into();
                    c.pages = list.map(str::to_owned).collect();
                }
                _ => unreachable!(),
            }
        }
        c.normalize()
            .map_err(|e| format!("第 {} 行 · {e}", n + 1))?;
        result.push(c);
    }
    Ok(result)
}

fn split_csv_rows(input: &str, separator: char) -> Result<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let (mut record, mut field) = (Vec::new(), String::new());
    let (mut quoted, mut end_quote) = (false, false);
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    end_quote = true;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == separator || matches!(c, '\n' | '\r') {
            record.push(field.trim().to_owned());
            field.clear();
            end_quote = false;
            if record.len() > 8 {
                return Err("表格列数过多".into());
            }
            if c != separator {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if record.iter().any(|s| !s.is_empty()) {
                    rows.push(std::mem::take(&mut record));
                } else {
                    record.clear();
                }
            }
            if rows.len() > MAX_BATCH + 1 {
                return Err("每次最多导入 100 个窗口".into());
            }
        } else if end_quote {
            if !c.is_whitespace() {
                return Err("结束引号后需要分隔符或换行".into());
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == '"' {
            return Err("字段中的引号需要用双引号转义".into());
        } else {
            field.push(c);
        }
    }
    if quoted {
        return Err("表格中的引号未闭合".into());
    }
    record.push(field.trim().to_owned());
    if record.iter().any(|s| !s.is_empty()) {
        rows.push(record);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_masking_and_keep_proxy_sentinel() {
        let mut db = Library::empty();
        let cfg = ProfileConfig {
            name: "测试窗口".into(),
            proxy: "socks5://alice:topsecret@127.0.0.1:1080".into(),
            ..Default::default()
        };
        let ids = db.save_profile(0, cfg, 1).unwrap();
        let view = db.get(ids[0]).unwrap().view();
        let view_json = serde_json::to_string(&view).unwrap();
        assert!(!view_json.contains("topsecret"));
        assert!(view.has_proxy_auth);
        assert_eq!(view.config.proxy, KEEP_PROXY_SENTINEL);

        // Editing name with KEEP_PROXY_SENTINEL preserves secret proxy intact.
        let mut edited = view.config.clone();
        edited.name = "更新名称".into();
        db.save_profile(ids[0], edited, 1).unwrap();
        assert_eq!(
            db.get(ids[0]).unwrap().config.proxy,
            "socks5://alice:topsecret@127.0.0.1:1080"
        );
    }

    #[test]
    fn tabular_import_and_public_snapshot_hygiene() {
        let rows =
            parse_tabular("窗口名称,项目,标签,备注\n主店,跨境,\"Amazon,VIP\",私密备注").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].tags, ["Amazon", "VIP"]);

        let mut db = Library::empty();
        let mut c = rows[0].clone();
        c.proxy = "http://user:pwSecret@127.0.0.1:8080".into();
        db.save_profile(0, c, 1).unwrap();
        let snap = db.public_snapshot().to_string();
        assert!(!snap.contains("pwSecret"));
        assert!(!snap.contains("私密备注"));
        assert!(snap.contains("HTTP (已认证)"));

        // Encrypted single-profile backup export, preview diff, and zero secret leak
        let plain_backup = ProfileBackup::export(&db.profiles[0]).unwrap();
        assert!(!plain_backup.contains("pwSecret"));
        let enc_backup = vault::encrypt_backup_json(&plain_backup).unwrap();
        assert!(!enc_backup.contains("主店"));
        let (parsed, was_encrypted) = ProfileBackup::read(&enc_backup).unwrap();
        assert!(was_encrypted);
        let mut modified = db.profiles[0].clone();
        modified.config.name = "改名窗口".into();
        let diff = parsed.diff(&modified);
        assert!(diff.iter().any(|d| d.field == "name"));
    }

    #[test]
    fn batch_clone_and_deduplicate_routes() {
        let mut db = Library::empty();
        let src_cfg = ProfileConfig {
            name: "母版店铺".into(),
            group: "日本站点".into(),
            pages: vec![
                "https://a.example.test/".into(),
                "https://b.example.test/".into(),
            ],
            ..Default::default()
        };
        let ids = db.save_profile(0, src_cfg, 1).unwrap();
        let src_id = ids[0];
        db.get_mut(src_id)
            .unwrap()
            .set_bookmarks(vec![BookmarkItem {
                title: "Seller Central".into(),
                url: "https://sellercentral.amazon.co.jp/".into(),
            }])
            .unwrap();

        // Add 5 distinct routes in group "日本住宅" + 1 duplicate slower route
        for i in 1..=5 {
            db.save_route(
                None,
                &format!("JP-{i}"),
                &format!("socks5://u:p@127.0.0.1:{}", 12000 + i),
                "",
                "日本住宅",
            )
            .unwrap();
        }
        // Duplicate of JP-1 with worse latency vs healthy JP-1
        db.routes[0].last_latency_ms = Some(48);
        let dup = db
            .save_route(
                None,
                "JP-1-DUP",
                "socks5://u:p@127.0.0.1:12001",
                "duplicate",
                "日本住宅",
            )
            .unwrap();
        db.routes
            .iter_mut()
            .find(|r| r.id == dup.id)
            .unwrap()
            .last_latency_ms = Some(320);

        let dedup = db.deduplicate_routes();
        assert_eq!(dedup.removed, 1);
        assert_eq!(dedup.kept, 5);
        assert_eq!(db.routes[0].last_latency_ms, Some(48));

        let clones = db
            .batch_clone_profile(
                src_id,
                5,
                "衍生店",
                1,
                true,
                Some("日本住宅"),
                true,
                true,
                Some("148"),
            )
            .unwrap();
        assert_eq!(clones.len(), 5);
        let seeds: HashSet<u64> = clones.iter().map(|c| c.config.fingerprint.seed).collect();
        let macs: HashSet<String> = clones
            .iter()
            .map(|c| c.config.fingerprint.mac_address.clone())
            .collect();
        let devs: HashSet<String> = clones
            .iter()
            .map(|c| c.config.fingerprint.device_name.clone())
            .collect();
        let proxies: HashSet<String> = clones.iter().map(|c| c.config.proxy.clone()).collect();
        assert_eq!(seeds.len(), 5);
        assert_eq!(macs.len(), 5);
        assert_eq!(devs.len(), 5);
        assert_eq!(proxies.len(), 5);
        assert!(clones.iter().all(|c| c.config.group == "日本站点"));
        assert!(clones.iter().all(|c| c.bookmarks.len() == 1));
    }

    #[test]
    fn preferences_accept_warm_theme_and_reduce_transparency() {
        let mut prefs = Preferences {
            theme: "warm".into(),
            reduce_transparency: true,
            ..Default::default()
        };
        assert!(prefs.check().is_ok());
        let masked = prefs.masked();
        assert_eq!(masked["theme"], "warm");
        assert_eq!(masked["reduceTransparency"], true);

        prefs.theme = "neon-invalid".into();
        assert!(prefs.check().is_err());
    }
}
