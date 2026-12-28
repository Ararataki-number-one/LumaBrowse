use super::network_rules::NetworkRulesConfig;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::limits::KEEP_PROXY_SENTINEL;
use crate::core::limits::MAX_TAGS;
use crate::core::validation::label;
use crate::core::validation::local_path;
use crate::core::validation::multiline_note;
use crate::core::validation::normalize_runtime;
use crate::core::vault::Result;
use crate::network::address::proxy_arg;
use crate::network::address::proxy_has_auth;
use crate::network::address::valid;
use serde::Deserialize;
use serde::Serialize;

pub(super) fn default_runtime() -> String {
    "chromium".into()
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
    #[serde(default)]
    pub network_rules: NetworkRulesConfig,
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
            network_rules: NetworkRulesConfig::default(),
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
        self.network_rules.normalize()?;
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
