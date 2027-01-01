use super::model::WorkbenchPlugin;
use crate::core::model::{label, now};
use crate::core::vault::Result;
use crate::extensions::hub::reject_link;
use crate::network::address::valid;
use serde::Deserialize;
use std::{
    fs,
    path::{Component, Path},
};

const MAX_MANIFEST_BYTES: usize = 256 * 1024;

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
