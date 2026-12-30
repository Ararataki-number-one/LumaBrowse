use super::profile::Profile;
use super::profile_config::ProfileConfig;
use super::tabular::parse_tabular;
use crate::core::clock::now;
use crate::core::limits::BACKUP_FORMAT;
use crate::core::limits::BACKUP_FORMAT_V1;
use crate::core::limits::BACKUP_LIMIT;
use crate::core::limits::MAX_BATCH;
use crate::core::limits::SETTINGS_FORMAT;
use crate::core::limits::SETTINGS_FORMAT_V1;
use crate::core::vault;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bundle {
    pub format: String,
    #[serde(deserialize_with = "read_profiles")]
    pub profiles: Vec<ProfileConfig>,
}

fn read_profiles<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> std::result::Result<Vec<ProfileConfig>, D::Error> {
    crate::core::limits::bounded_vec(reader, MAX_BATCH)
}

fn read_bookmarks<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> std::result::Result<Vec<String>, D::Error> {
    crate::core::limits::bounded_vec(reader, 1000)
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
    #[serde(deserialize_with = "read_bookmarks")]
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
            || !backup.profile.config.proxy.is_empty()
            || backup.profile.bookmark_titles.len() > 1000
            || backup.profile.bookmarks.len() > 1000
            || backup.profile.bookmarks.iter().any(|u| !valid(u))
        {
            return Err("窗口备份版本、颜色、代理设置或收藏无效".into());
        }
        let allowed: std::collections::HashSet<_> = backup.profile.bookmarks.iter().collect();
        backup
            .profile
            .bookmark_titles
            .retain(|url, _| allowed.contains(url));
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
