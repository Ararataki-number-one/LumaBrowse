//! Workbench Plugin Registry, `luma-plugin.json` manifest loader, and persisted WorkbenchState.
use crate::core::model::{label, now};
use crate::core::storage::atomic_write;
use crate::core::vault::Result;
use crate::extensions::hub::reject_link;
use crate::network::address::valid;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

pub const PLUGIN_MEDIA_DOWNLOADER: &str = "builtin.media-downloader";
pub const PLUGIN_CLOUD_DRIVE_HUB: &str = "builtin.cloud-drive-hub";
const WORKBENCH_STATE_FILE: &str = "workbench_state.json";

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_CUSTOM_PLUGINS: usize = 64;
const MAX_CLOUD_BOOKMARKS: usize = 500;
const MAX_TRANSFER_HISTORY: usize = 100;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub category: String, // "media" | "cloud" | "tool"
    pub kind: String,     // "builtin" | "web_tool" | "local_manifest"
    pub icon: String, // "download" | "cloud" | "sparkles" | "globe" | "wrench" | "terminal" | "blocks"
    pub author: String,
    pub permissions: Vec<String>,
    pub entry_url: String,
    pub default_profile_id: u32,
    pub manifest_dir: String,
    pub installed_at: u64,
}

impl Default for WorkbenchPlugin {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: "1.0.0".into(),
            description: String::new(),
            category: "tool".into(),
            kind: "web_tool".into(),
            icon: "sparkles".into(),
            author: "个人工作台".into(),
            permissions: Vec::new(),
            entry_url: String::new(),
            default_profile_id: 0,
            manifest_dir: String::new(),
            installed_at: now(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchPluginView {
    #[serde(flatten)]
    pub plugin: WorkbenchPlugin,
    pub enabled: bool,
    pub pinned: bool,
    pub builtin: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct CloudBookmark {
    pub id: String,
    pub title: String,
    pub provider_id: String,
    pub provider_name: String,
    pub clean_url: String,
    pub extract_code: String,
    pub note: String,
    pub tags: Vec<String>,
    pub profile_id: u32,
    pub created_at: u64,
}

impl Default for CloudBookmark {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            provider_id: "direct_http".into(),
            provider_name: "HTTP 直链".into(),
            clean_url: String::new(),
            extract_code: String::new(),
            note: String::new(),
            tags: Vec::new(),
            profile_id: 0,
            created_at: now(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TransferRecord {
    pub submitted_by: String,
    pub auto_pull_back: bool,
    pub id: String,
    pub source: String, // "video" | "cloud"
    pub title: String,
    pub url: String,
    pub profile_id: u32,
    pub profile_name: String,
    #[serde(default)]
    pub sync_uuid: String,
    pub quality: String,
    pub format_id: String,
    pub subtitles: bool,
    pub file_name: String,
    pub referer: String,
    pub save_dir: String,
    pub output_path: String,
    pub status: String, // "queued" | "running" | "completed" | "failed" | "cancelled"
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: u64,
    pub speed_text: String,
    pub eta_text: String,
    pub error: String,
    pub created_at: u64,
    pub updated_at: u64,
}

impl TransferRecord {
    pub(crate) fn owned_download(&self, peer: &str) -> bool {
        !peer.is_empty()
            && self.submitted_by == peer
            && matches!(self.source.as_str(), "video" | "cloud")
            && crate::network::address::valid(&self.url)
    }

    pub(crate) fn has_scoped_output(&self) -> bool {
        let root = std::path::Path::new(&self.save_dir);
        let file = std::path::Path::new(&self.output_path);
        if !root.is_absolute()
            || !file.is_absolute()
            || crate::core::paths::plain_or_absent(root).is_err()
            || crate::core::paths::plain_or_absent(file).is_err()
        {
            return false;
        }
        let Ok(meta) = std::fs::metadata(file) else {
            return false;
        };
        if !meta.is_file()
            || meta.len() != self.downloaded_bytes
            || self.total_bytes != Some(meta.len())
            || meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .is_none_or(|t| t.as_secs() > self.updated_at)
        {
            return false;
        }
        let (Ok(root), Ok(file)) = (std::fs::canonicalize(root), std::fs::canonicalize(file))
        else {
            return false;
        };
        file.starts_with(root)
    }
}

impl Default for TransferRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            submitted_by: String::new(),
            auto_pull_back: false,
            source: "video".into(),
            title: String::new(),
            url: String::new(),
            profile_id: 0,
            profile_name: String::new(),
            sync_uuid: String::new(),
            quality: String::new(),
            format_id: String::new(),
            subtitles: false,
            file_name: String::new(),
            referer: String::new(),
            save_dir: String::new(),
            output_path: String::new(),
            status: "queued".into(),
            percent: 0.0,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bytes_per_sec: 0,
            speed_text: String::new(),
            eta_text: String::new(),
            error: String::new(),
            created_at: now(),
            updated_at: now(),
        }
    }
}

fn default_pinned_plugins() -> Vec<String> {
    vec![
        PLUGIN_MEDIA_DOWNLOADER.to_owned(),
        PLUGIN_CLOUD_DRIVE_HUB.to_owned(),
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkbenchState {
    #[serde(skip)]
    pub(crate) storage_unavailable: bool,
    pub disabled_plugins: Vec<String>,
    pub pinned_plugins: Vec<String>,
    pub download_dir: String,
    pub custom_plugins: Vec<WorkbenchPlugin>,
    pub cloud_bookmarks: Vec<CloudBookmark>,
    pub cloud_drive_profiles: BTreeMap<String, u32>,
    pub transfer_history: Vec<TransferRecord>,
    pub canvas_layout: serde_json::Value,
}

impl Default for WorkbenchState {
    fn default() -> Self {
        Self {
            storage_unavailable: false,
            disabled_plugins: Vec::new(),
            pinned_plugins: default_pinned_plugins(),
            download_dir: String::new(),
            custom_plugins: Vec::new(),
            cloud_bookmarks: Vec::new(),
            cloud_drive_profiles: BTreeMap::new(),
            transfer_history: Vec::new(),
            canvas_layout: serde_json::Value::Null,
        }
    }
}

pub fn builtin_plugins() -> Vec<WorkbenchPlugin> {
    vec![
        WorkbenchPlugin {
            id: PLUGIN_MEDIA_DOWNLOADER.into(),
            name: "视频下载".into(),
            version: "1.0.0".into(),
            description: "万能链接解析 · yt-dlp / ffmpeg · 复用隔离环境 Cookie 与代理，支持多站视频、音频与字幕高速下载".into(),
            category: "media".into(),
            kind: "builtin".into(),
            icon: "video".into(),
            author: "lulu浏览器 官方内置".into(),
            permissions: vec!["隔离 Cookie".into(), "独立代理".into(), "yt-dlp / FFmpeg".into()],
            entry_url: String::new(),
            default_profile_id: 0,
            manifest_dir: String::new(),
            installed_at: 0,
        },
        WorkbenchPlugin {
            id: PLUGIN_CLOUD_DRIVE_HUB.into(),
            name: "网盘下载".into(),
            version: "1.0.0".into(),
            description: "17 家主流网盘解析 · 原生直链下载 · 环境账号隔离，自动提取分享口令密码并支持断点续传".into(),
            category: "cloud".into(),
            kind: "builtin".into(),
            icon: "cloud".into(),
            author: "lulu浏览器 官方内置".into(),
            permissions: vec!["17 家网盘识别".into(), "原生直链下载".into(), "环境账号隔离".into()],
            entry_url: String::new(),
            default_profile_id: 0,
            manifest_dir: String::new(),
            installed_at: 0,
        },
    ]
}

const WORKBENCH_LIMIT: usize = 32 * 1024 * 1024;

pub fn load_workbench_state(data_dir: &Path) -> WorkbenchState {
    load_checked(data_dir).unwrap_or_else(|_| WorkbenchState {
        storage_unavailable: true,
        ..Default::default()
    })
}
fn load_checked(data_dir: &Path) -> Result<WorkbenchState> {
    let path = crate::core::paths::managed(data_dir, Path::new(WORKBENCH_STATE_FILE))?;
    let Some(bytes) = crate::core::paths::read_optional(&path, WORKBENCH_LIMIT)? else {
        return Ok(WorkbenchState::default());
    };
    let raw = std::str::from_utf8(&bytes)?;
    let mut wb: WorkbenchState = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    // Normalize any legacy "media" source label and clear stale "running"/"queued" from previous process exit
    for rec in &mut wb.transfer_history {
        if rec.source == "media" {
            rec.source = "video".into();
        }
        if matches!(rec.status.as_str(), "running" | "queued") {
            rec.status = "cancelled".into();
            if rec.error.is_empty() {
                rec.error = "上次进程退出时已中止，可点击重试继续下载".into();
            }
            rec.speed_bytes_per_sec = 0;
            rec.speed_text.clear();
            rec.eta_text.clear();
        }
    }
    if wb.transfer_history.len() > MAX_TRANSFER_HISTORY {
        wb.transfer_history.truncate(MAX_TRANSFER_HISTORY);
    }
    Ok(wb)
}

pub fn save_workbench_state(data_dir: &Path, wb: &WorkbenchState) -> Result<()> {
    let path = crate::core::paths::managed(data_dir, Path::new(WORKBENCH_STATE_FILE))?;
    atomic_write(&path, &wb.storage_bytes()?)
}

pub fn default_download_dir(data_dir: &Path) -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        let dl = PathBuf::from(profile).join("Downloads").join("LumaBrowse");
        return dl;
    }
    data_dir.join("downloads")
}

impl WorkbenchState {
    pub(crate) fn storage_bytes(&self) -> Result<Vec<u8>> {
        if self.storage_unavailable {
            return Err("工作台原始数据读取失败，为防止覆盖请先修复文件并重启".into());
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() > WORKBENCH_LIMIT {
            return Err("工作台数据超过 32 MiB".into());
        }
        Ok(bytes)
    }

    pub fn effective_download_dir(&self, data_dir: &Path) -> PathBuf {
        let trimmed = self.download_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
        default_download_dir(data_dir)
    }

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

fn validate_plugin_id(raw: &str) -> Result<String> {
    let id = raw.trim().to_ascii_lowercase();
    if !(2..=64).contains(&id.len())
        || id.starts_with("builtin.")
        || !id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
    {
        return Err(
            "插件 ID 仅支持 2～64 位小写字母、数字、点、横杠，且不能以 builtin. 开头".into(),
        );
    }
    Ok(id)
}

fn normalize_category(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "media" => "media".into(),
        "cloud" => "cloud".into(),
        _ => "tool".into(),
    }
}

fn normalize_icon(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "video" | "download" | "cloud" | "sparkles" | "globe" | "wrench" | "terminal"
        | "blocks" => raw.trim().to_ascii_lowercase(),
        _ => "sparkles".into(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomWebPluginInput {
    pub id: Option<String>,
    pub name: String,
    pub description: String,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub entry_url: String,
    pub default_profile_id: Option<u32>,
    pub pin_to_sidebar: Option<bool>,
}

pub fn build_custom_web_plugin(input: CustomWebPluginInput) -> Result<WorkbenchPlugin> {
    let name = label(&input.name, 40, true)?;
    let description = label(&input.description, 160, false)?;
    let url = input.entry_url.trim().to_owned();
    if !valid(&url) {
        return Err("个人工具网址必须以 http:// 或 https:// 开头且不能包含明文账密".into());
    }
    let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => validate_plugin_id(custom)?,
        None => format!("tool.{}", now()),
    };
    let mut perms = vec!["隔离窗直开".to_owned()];
    if input.default_profile_id.unwrap_or(0) > 0 {
        perms.push("绑定专属环境".to_owned());
    }
    Ok(WorkbenchPlugin {
        id,
        name,
        version: "1.0.0".into(),
        description: if description.is_empty() {
            format!("快捷直达个人效率工具：{url}")
        } else {
            description
        },
        category: normalize_category(input.category.as_deref().unwrap_or("tool")),
        kind: "web_tool".into(),
        icon: normalize_icon(input.icon.as_deref().unwrap_or("sparkles")),
        author: "我的个人工具".into(),
        permissions: perms,
        entry_url: url,
        default_profile_id: input.default_profile_id.unwrap_or(0),
        manifest_dir: String::new(),
        installed_at: now(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalPluginManifestFile {
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    entry_url: String,
    #[serde(default)]
    entry_path: String,
    #[serde(default)]
    icon_path: String,
    #[serde(default)]
    default_profile_id: u32,
}

fn has_parent_dir_component(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

fn validate_relative_manifest_subpath(folder: &Path, rel_raw: &str, field: &str) -> Result<()> {
    let trimmed = rel_raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains(':')
    {
        return Err(format!("清单字段 {field} 不允许使用绝对路径或驱动器前缀").into());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("清单字段 {field} 包含非法路径穿越（..）").into());
    }
    let joined = folder.join(rel);
    if joined.exists() {
        reject_link(&joined)?;
        let canon_root = fs::canonicalize(folder)?;
        let canon_target = fs::canonicalize(&joined)?;
        if !canon_target.starts_with(&canon_root) {
            return Err(format!("清单字段 {field} 指向插件目录之外的越权路径").into());
        }
    }
    Ok(())
}

/// Validates and imports a local workbench plugin from either a folder containing `luma-plugin.json`
/// or a direct path to a `luma-plugin.json` manifest file. Strictly blocks symlinks and path traversal.
pub fn load_local_plugin_manifest(input_path: &Path) -> Result<WorkbenchPlugin> {
    if has_parent_dir_component(input_path) {
        return Err("插件路径不允许包含路径穿越片段（..）".into());
    }
    let (folder, manifest_path) = if input_path.is_file() {
        let is_manifest_name = input_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("luma-plugin.json"));
        if !is_manifest_name {
            return Err("仅支持导入标准清单文件 luma-plugin.json 或其所在目录".into());
        }
        let parent = input_path
            .parent()
            .ok_or("无法解析 luma-plugin.json 所在目录")?;
        (parent.to_path_buf(), input_path.to_path_buf())
    } else if input_path.is_dir() {
        (
            input_path.to_path_buf(),
            input_path.join("luma-plugin.json"),
        )
    } else {
        return Err("插件目录或清单文件不存在".into());
    };

    reject_link(&folder)?;
    if !manifest_path.is_file() {
        return Err("所选目录缺少标准清单文件 luma-plugin.json".into());
    }
    reject_link(&manifest_path)?;
    let canon_folder = fs::canonicalize(&folder)?;
    let canon_manifest = fs::canonicalize(&manifest_path)?;
    if !canon_manifest.starts_with(&canon_folder) {
        return Err("清单文件路径越权（脱离插件根目录）".into());
    }

    let bytes = crate::core::paths::read_optional(&manifest_path, MAX_MANIFEST_BYTES)?
        .ok_or("未找到 luma-plugin.json")?;
    let raw = std::str::from_utf8(&bytes)?;
    let parsed: LocalPluginManifestFile = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("luma-plugin.json 解析失败：{e}"))?;

    validate_relative_manifest_subpath(&folder, &parsed.entry_path, "entryPath")?;
    validate_relative_manifest_subpath(&folder, &parsed.icon_path, "iconPath")?;

    let id = validate_plugin_id(&parsed.id)?;
    let name = label(&parsed.name, 48, true)?;
    let version = if parsed.version.trim().is_empty() {
        "1.0.0".to_owned()
    } else {
        label(&parsed.version, 24, true)?
    };
    let description = label(&parsed.description, 200, false)?;
    let author = if parsed.author.trim().is_empty() {
        "本地插件".to_owned()
    } else {
        label(&parsed.author, 40, false)?
    };
    let entry_url = parsed.entry_url.trim().to_owned();
    if !entry_url.is_empty() && !valid(&entry_url) {
        return Err("清单中的 entryUrl 必须为合法 http:// 或 https:// 地址".into());
    }
    let mut permissions = Vec::new();
    for p in parsed.permissions {
        let clean = label(&p, 24, false)?;
        if !clean.is_empty() && !permissions.contains(&clean) && permissions.len() < 6 {
            permissions.push(clean);
        }
    }
    if permissions.is_empty() {
        permissions.push("本地插件".into());
    }
    let kind = if parsed.kind.eq_ignore_ascii_case("web_tool") && !entry_url.is_empty() {
        "web_tool".into()
    } else {
        "local_manifest".into()
    };

    Ok(WorkbenchPlugin {
        id,
        name,
        version,
        description,
        category: normalize_category(&parsed.category),
        kind,
        icon: normalize_icon(&parsed.icon),
        author,
        permissions,
        entry_url,
        default_profile_id: parsed.default_profile_id,
        manifest_dir: folder.display().to_string(),
        installed_at: now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_registry_enables_and_pins_video_and_cloud_plugins() {
        let wb = WorkbenchState::default();
        let views = wb.plugin_views();
        assert_eq!(views.len(), 2);
        let video = views
            .iter()
            .find(|p| p.plugin.id == PLUGIN_MEDIA_DOWNLOADER)
            .expect("missing video plugin");
        let cloud = views
            .iter()
            .find(|p| p.plugin.id == PLUGIN_CLOUD_DRIVE_HUB)
            .expect("missing cloud plugin");
        assert_eq!(video.plugin.name, "视频下载");
        assert!(video.enabled && video.pinned && video.builtin);
        assert_eq!(cloud.plugin.name, "网盘下载");
        assert!(cloud.enabled && cloud.pinned && cloud.builtin);
    }

    #[test]
    fn custom_tool_card_crud_and_atomic_persistence_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("luma-wb-crud-{}", now()));
        fs::create_dir_all(&tmp).unwrap();
        let mut wb = WorkbenchState::default();

        // Create
        let card = build_custom_web_plugin(CustomWebPluginInput {
            id: Some("tool.demo-notes".into()),
            name: "AI 提示词库".into(),
            description: "常用提示词速查".into(),
            category: Some("tool".into()),
            icon: Some("sparkles".into()),
            entry_url: "https://example.com/prompts".into(),
            default_profile_id: Some(2),
            pin_to_sidebar: Some(true),
        })
        .unwrap();
        wb.upsert_custom_plugin(card.clone()).unwrap();
        wb.set_pinned(&card.id, true).unwrap();
        save_workbench_state(&tmp, &wb).unwrap();

        // Reload from atomic disk file
        let mut reloaded = load_workbench_state(&tmp);
        assert_eq!(reloaded.plugin_views().len(), 3);
        let found = reloaded
            .plugin_views()
            .into_iter()
            .find(|v| v.plugin.id == "tool.demo-notes")
            .unwrap();
        assert_eq!(found.plugin.name, "AI 提示词库");
        assert!(found.pinned && found.enabled && !found.builtin);

        // Update + Disable + Unpin
        let updated = build_custom_web_plugin(CustomWebPluginInput {
            id: Some("tool.demo-notes".into()),
            name: "AI 知识库 Pro".into(),
            description: "更新后的说明".into(),
            category: Some("tool".into()),
            icon: Some("globe".into()),
            entry_url: "https://example.com/kb".into(),
            default_profile_id: Some(0),
            pin_to_sidebar: Some(false),
        })
        .unwrap();
        reloaded.upsert_custom_plugin(updated).unwrap();
        reloaded.set_pinned("tool.demo-notes", false).unwrap();
        reloaded.set_enabled("tool.demo-notes", false).unwrap();
        let after_edit = reloaded
            .plugin_views()
            .into_iter()
            .find(|v| v.plugin.id == "tool.demo-notes")
            .unwrap();
        assert_eq!(after_edit.plugin.name, "AI 知识库 Pro");
        assert!(!after_edit.pinned && !after_edit.enabled);

        // Builtin cannot be removed; custom can be removed
        assert!(
            reloaded
                .remove_custom_plugin(PLUGIN_MEDIA_DOWNLOADER)
                .is_err()
        );
        reloaded.remove_custom_plugin("tool.demo-notes").unwrap();
        assert_eq!(reloaded.plugin_views().len(), 2);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn validates_and_imports_luma_plugin_json_and_blocks_traversal_and_spoofing() {
        let tmp = std::env::temp_dir().join(format!("luma-plugin-test-{}", now()));
        fs::create_dir_all(&tmp).unwrap();

        // 1. Valid manifest (both folder import and direct json path import)
        let valid_json = r#"{
            "id": "my.research-panel",
            "name": "DeepSeek 科研助手",
            "version": "1.2.0",
            "description": "在独立隔离窗中一键直达效率工作台",
            "category": "tool",
            "kind": "web_tool",
            "icon": "sparkles",
            "author": "LumaLab",
            "permissions": ["隔离窗直开", "本地配置"],
            "entryUrl": "https://example.com/workbench"
        }"#;
        let manifest_file = tmp.join("luma-plugin.json");
        fs::write(&manifest_file, valid_json).unwrap();
        let loaded = load_local_plugin_manifest(&tmp).unwrap();
        assert_eq!(loaded.id, "my.research-panel");
        assert_eq!(loaded.version, "1.2.0");
        assert_eq!(loaded.category, "tool");
        assert_eq!(loaded.entry_url, "https://example.com/workbench");
        let loaded_from_file = load_local_plugin_manifest(&manifest_file).unwrap();
        assert_eq!(loaded_from_file.id, "my.research-panel");

        // 2. Builtin prefix spoofing rejected
        let spoof_json = r#"{
            "id": "builtin.evil",
            "name": "Spoof",
            "entryUrl": "https://example.com/"
        }"#;
        fs::write(&manifest_file, spoof_json).unwrap();
        assert!(load_local_plugin_manifest(&tmp).is_err());

        // 3. Unsafe URL scheme rejected
        let xss_json = r#"{
            "id": "my.bad-url",
            "name": "BadUrl",
            "entryUrl": "javascript:alert(1)"
        }"#;
        fs::write(&manifest_file, xss_json).unwrap();
        assert!(load_local_plugin_manifest(&tmp).is_err());

        // 4. Path traversal inside manifest entryPath rejected
        let traversal_json = r#"{
            "id": "my.traversal",
            "name": "Traversal",
            "entryPath": "../../Windows/System32/cmd.exe",
            "entryUrl": "https://example.com/"
        }"#;
        fs::write(&manifest_file, traversal_json).unwrap();
        assert!(load_local_plugin_manifest(&tmp).is_err());

        // 5. Path traversal in input folder path rejected
        let traversal_dir = tmp.join("sub").join("..");
        assert!(load_local_plugin_manifest(&traversal_dir).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
