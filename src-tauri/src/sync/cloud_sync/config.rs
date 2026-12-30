//! Persist protected credentials and validate cloud settings before use.

use super::contract::{IO, LOCK, Result};
use crate::core::{context::AppState, storage::atomic_write, vault};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, sync::atomic::Ordering::SeqCst};
use zeroize::{Zeroize, Zeroizing};

const CONFIG: &str = "cloud_sync_config.json";
const CONFIG_LIMIT: usize = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Settings {
    pub(super) enabled: bool,
    pub(super) auto_sync_enabled: bool,
    pub(super) include_ai_pool: bool,
    pub(super) provider: String,
    endpoint: String,
    bucket: String,
    pub(super) region: String,
    pub(super) prefix: String,
    pub(super) username: String,
    pub(super) access_key_id: String,
    path_style: bool,
    pub(super) bearer: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_sync_enabled: false,
            include_ai_pool: false,
            provider: "webdav".into(),
            endpoint: String::new(),
            bucket: String::new(),
            region: "auto".into(),
            prefix: "/lumapocket-sync/".into(),
            username: String::new(),
            access_key_id: String::new(),
            path_style: true,
            bearer: false,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudInput {
    #[serde(flatten)]
    settings: Settings,
    password: Option<String>,
    secret_access_key: Option<String>,
    passphrase: Option<String>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Config {
    #[serde(flatten)]
    pub(super) settings: Settings,
    #[serde(rename = "password_enc")]
    pub(super) password: String,
    #[serde(rename = "secret_access_key_enc")]
    pub(super) secret: String,
    #[serde(rename = "passphrase_enc")]
    pub(super) pass: String,
    pub(super) last_sync_at_ms: i64,
    pub(super) last_direction: String,
    pub(super) last_snapshot_sha256: String,
    pub(super) last_error: String,
}
pub type CloudSyncConfigView = Value;
pub(super) fn read(root: &Path) -> Result<Config> {
    let path = crate::core::paths::managed(root, Path::new(CONFIG)).map_err(|_| IO)?;
    match crate::core::paths::read_optional(&path, CONFIG_LIMIT).map_err(|_| IO)? {
        Some(b) => serde_json::from_slice(&b).map_err(|_| IO),
        None => Ok(Config::default()),
    }
}
impl Config {
    pub(super) fn persist(&self, root: &Path) -> Result<()> {
        let path = crate::core::paths::managed(root, Path::new(CONFIG)).map_err(|_| IO)?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| IO)?;
        if bytes.len() > CONFIG_LIMIT {
            return Err(IO);
        }
        atomic_write(&path, &bytes).map_err(|_| IO)
    }
    fn view(&self) -> CloudSyncConfigView {
        let mut v = json!(self.settings);
        if let (Some(view), Value::Object(fields)) = (
            v.as_object_mut(),
            json!({"hasPassword":!self.password.is_empty(),"hasSecretAccessKey":!self.secret.is_empty(),"hasPassphrase":!self.pass.is_empty(),"lastSyncAtMs":self.last_sync_at_ms,"lastDirection":self.last_direction,"lastSnapshotSha256":self.last_snapshot_sha256,"lastError":self.last_error}),
        ) {
            view.extend(fields);
        }
        v
    }
}
pub fn get(state: &AppState) -> Result<CloudSyncConfigView> {
    let mut view = read(&state.data_dir)?.view();
    view["lastRestore"] = state
        .storage
        .with(|db| db.restore_status())
        .map_err(|_| IO)?
        .unwrap_or(Value::Null);
    Ok(view)
}
impl Drop for CloudInput {
    fn drop(&mut self) {
        self.password.zeroize();
        self.secret_access_key.zeroize();
        self.passphrase.zeroize();
    }
}
fn protect(input: &Option<String>, old: &str) -> Result<String> {
    match input.as_deref() {
        None | Some("" | "********") => Ok(old.to_owned()),
        Some(v) if vault::is_protected(v) => Err("密钥格式无效"),
        Some(v) => vault::protect_string(v).map_err(|_| IO),
    }
}
pub(super) fn reveal(s: &str) -> Result<Zeroizing<String>> {
    if !s.is_empty() && !vault::is_protected(s) {
        return Err(LOCK);
    }
    vault::unprotect_string(s)
        .map(Zeroizing::new)
        .map_err(|_| LOCK)
}
pub(super) fn endpoint(s: &Settings) -> Result<Url> {
    let bad = "请使用 HTTPS 或本机测试地址，地址中不能包含凭据或参数";
    let mut u = Url::parse(&s.endpoint).map_err(|_| bad)?;
    let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(u.scheme() == "https" || local && u.scheme() == "http")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || s.endpoint.contains('\\')
    {
        return Err(bad);
    }
    if s.provider == "s3" {
        if s.bucket.is_empty()
            || s.bucket.len() > 63
            || s.bucket.split('.').any(|part| {
                part.is_empty()
                    || part.starts_with('-')
                    || part.ends_with('-')
                    || !part
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            })
            || s.region.is_empty()
            || !s
                .region
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || s.access_key_id.is_empty()
            || !s
                .access_key_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        {
            return Err("请检查 Bucket、Region 与 AccessKey");
        }
        if local && !s.path_style {
            return Err("本机 S3 请使用路径式访问");
        }
        if s.path_style {
            u.path_segments_mut()
                .map_err(|_| bad)?
                .pop_if_empty()
                .push(&s.bucket);
        } else {
            u.set_host(Some(&format!("{}.{}", s.bucket, u.host_str().ok_or(bad)?)))
                .map_err(|_| bad)?;
        }
    } else if s.provider != "webdav" {
        return Err("不支持的服务");
    }
    Ok(u)
}
pub async fn save(state: &AppState, mut input: CloudInput) -> Result<CloudSyncConfigView> {
    let _operation = state
        .sync
        .cloud_operations
        .acquire()
        .await
        .map_err(|_| IO)?;
    let mut c = read(&state.data_dir)?;
    let mut s = std::mem::take(&mut input.settings);
    s.endpoint = s.endpoint.trim().trim_end_matches('/').to_string();
    let p = s.prefix.trim().trim_matches('/');
    if p.contains("..")
        || p.contains(['\\', '%', '?', '#'])
        || p.chars().any(char::is_control)
        || p.split('/').any(|x| x == ".")
    {
        return Err("路径前缀无效");
    }
    s.prefix = if p.is_empty() {
        "/lumapocket-sync/".into()
    } else {
        format!(
            "/{}/",
            p.split('/')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("/")
        )
    };
    if input.passphrase.as_deref().is_some_and(|v| v.trim() != v) {
        return Err("口令首尾不能包含空白字符");
    }
    if s.enabled || !s.endpoint.is_empty() {
        endpoint(&s)?;
    }
    if c.settings.endpoint != s.endpoint
        || s.provider != c.settings.provider
        || s.bucket != c.settings.bucket
        || s.path_style != c.settings.path_style
    {
        c.password.clear();
        c.secret.clear();
        c.last_sync_at_ms = 0;
        c.last_snapshot_sha256.clear();
        c.last_direction.clear();
    }
    if c.settings.prefix != s.prefix {
        c.last_snapshot_sha256.clear();
        c.last_direction.clear();
        c.last_sync_at_ms = 0;
    }
    c.password = protect(&input.password, &c.password)?;
    c.secret = protect(&input.secret_access_key, &c.secret)?;
    c.pass = protect(&input.passphrase, &c.pass)?;
    if s.auto_sync_enabled && (!s.enabled || endpoint(&s)?.scheme() != "https" || c.pass.is_empty())
    {
        return Err("自动备份需要启用 HTTPS 云同步并保存加密口令");
    }
    c.settings = s;
    c.last_error.clear();
    c.persist(&state.data_dir)?;
    state
        .sync
        .auto_cloud
        .enabled
        .store(c.settings.auto_sync_enabled, SeqCst);
    state.sync.auto_cloud.wake.notify_one();

    *state.sync.cloud.lock().await = None;
    Ok(c.view())
}
