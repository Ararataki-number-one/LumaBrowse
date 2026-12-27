//! Encrypted two-object backup. Only the manifest and age ciphertext cross the HTTP boundary.
use super::{
    payload::*,
    rpc::{apply_cookies_to_profile, harvest_profile_cookies_and_tabs},
    workbench_sync::{build_local_workbench_sync_payload, merge_workbench_sync, simulate_merge},
};
use crate::core::RecoverLock;
use crate::{
    core::{model::now_ms, state::AppState, storage::atomic_write, vault},
    updater::{BridgeGuard, build_updater_http_client},
};
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::Arc};
use zeroize::{Zeroize, Zeroizing};
type Result<T> = std::result::Result<T, &'static str>;
const CONFIG: &str = "cloud_sync_config.json";
const MANIFEST: &str = "manifest.json";
const SNAP: &str = "vault-snapshot.lpenv";
const SCHEMA: &str = "lumapocket.cloud.v1";
// PocketChat limits decompressed cloud JSON to 32 MiB. Keep old snapshots readable.
const MAX_CLOUD_JSON_BYTES: usize = 32 * 1024 * 1024;
const CLOUD_TOO_LARGE: &str = "云快照原始数据超过手机可恢复的 32 MiB 上限，请减少同步环境后重试";
const IO: &str = "无法读写云同步配置";
const NET: &str = "连接失败，请检查服务地址和网络";
const AUTH: &str = "访问被拒绝，请检查账号、密钥与权限";
const MERGE: &str = "合并未完成，请检查本地存储";
const LOCK: &str = "无法解密，请检查口令或 Windows 账户";

#[derive(Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    enabled: bool,
    auto_sync_enabled: bool,
    include_ai_pool: bool,
    provider: String,
    endpoint: String,
    bucket: String,
    region: String,
    prefix: String,
    username: String,
    access_key_id: String,
    path_style: bool,
    bearer: bool,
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
struct Config {
    #[serde(flatten)]
    settings: Settings,
    #[serde(rename = "password_enc")]
    password: String,
    #[serde(rename = "secret_access_key_enc")]
    secret: String,
    #[serde(rename = "passphrase_enc")]
    pass: String,
    last_sync_at_ms: i64,
    last_direction: String,
    last_snapshot_sha256: String,
    last_error: String,
}
pub type CloudSyncConfigView = Value;
fn read(root: &Path) -> Result<Config> {
    match fs::read(root.join(CONFIG)) {
        Ok(b) => serde_json::from_slice(&b).map_err(|_| IO),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(_) => Err(IO),
    }
}
impl Config {
    fn persist(&self, root: &Path) -> Result<()> {
        atomic_write(
            &root.join(CONFIG),
            &serde_json::to_vec_pretty(self).map_err(|_| IO)?,
        )
        .map_err(|_| IO)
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
    Ok(read(&state.data_dir)?.view())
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
fn reveal(s: &str) -> Result<Zeroizing<String>> {
    if !s.is_empty() && !vault::is_protected(s) {
        return Err(LOCK);
    }
    vault::unprotect_string(s)
        .map(Zeroizing::new)
        .map_err(|_| LOCK)
}
fn endpoint(s: &Settings) -> Result<Url> {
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
    let mut preview = state.sync.cloud.lock().await;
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
    if !c.settings.auto_sync_enabled {
        state.sync.auto_cloud.dirty.store(0, SeqCst);
    }
    *preview = None;
    Ok(c.view())
}
fn sha(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new()
        .chain_update(block.map(|x| x ^ 0x36))
        .chain_update(data)
        .finalize();
    Sha256::new()
        .chain_update(block.map(|x| x ^ 0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}
fn signature(secret: &str, region: &str, stamp: &str, canonical: &str) -> String {
    let date = &stamp[..8];
    let scope = format!("{date}/{region}/s3/aws4_request");
    let key = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let key = hmac(
        &hmac(&hmac(&key, region.as_bytes()), b"s3"),
        b"aws4_request",
    );
    let msg = format!("AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}", sha(canonical));
    hmac(&key, msg.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
const SIGNED: &str = "host;x-amz-content-sha256;x-amz-date";
fn canonical(method: &Method, url: &Url, hash: &str, stamp: &str) -> String {
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    format!(
        "{method}\n{}\n\nhost:{host}\nx-amz-content-sha256:{hash}\nx-amz-date:{stamp}\n\n{SIGNED}\n{hash}",
        url.path()
    )
}
struct CloudSyncClient<'a> {
    c: &'a Config,
    http: reqwest::Client,
    _guard: Option<BridgeGuard>,
    base: Url,
}
impl<'a> CloudSyncClient<'a> {
    fn new(c: &'a Config) -> Result<Self> {
        if !c.settings.enabled {
            return Err("请先启用并保存云同步");
        }
        let base = endpoint(&c.settings)?;
        // Loopback DAV needs extension methods (MKCOL, PROPFIND). Never send
        // local credentials through a user-configured HTTP proxy.
        let (http, guard) = if matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        {
            let client = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(120))
                .build()
                .map_err(|_| NET)?;
            (client, None)
        } else {
            let (client, guard) = build_updater_http_client(10, Some(120)).map_err(|_| NET)?;
            (client, Some(guard))
        };
        Ok(Self {
            c,
            http,
            _guard: guard,
            base,
        })
    }
    fn url(&self, path: &str) -> Url {
        let mut u = self.base.clone();
        let mut full = String::new();
        for b in path.trim_start_matches('/').bytes() {
            if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                full.push(b as char)
            } else {
                full.push_str(&format!("%{b:02X}"))
            }
        }
        u.set_path(&format!(
            "{}/{}",
            self.base.path().trim_end_matches('/'),
            full
        ));
        u
    }
    async fn request(&self, m: Method, path: &str, body: Vec<u8>) -> Result<reqwest::Response> {
        let s = &self.c.settings;
        let url = self.url(path);
        let mut r = self.http.request(m.clone(), url.clone());
        if s.provider == "s3" {
            let key = reveal(&self.c.secret)?;
            if key.is_empty() {
                return Err(AUTH);
            }
            let stamp = chrono::DateTime::from_timestamp_millis(now_ms())
                .ok_or(NET)?
                .format("%Y%m%dT%H%M%SZ")
                .to_string();
            let hash = sha(&body);
            let sig = signature(&key, &s.region, &stamp, &canonical(&m, &url, &hash, &stamp));
            r=r.header("x-amz-content-sha256",hash).header("x-amz-date",&stamp).header("Authorization",format!("AWS4-HMAC-SHA256 Credential={}/{}/{}/s3/aws4_request, SignedHeaders={SIGNED}, Signature={sig}",s.access_key_id,&stamp[..8],s.region));
        } else {
            let pw = reveal(&self.c.password)?;
            if s.bearer {
                r = r.bearer_auth(pw.as_str())
            } else if !s.username.is_empty() {
                r = r.basic_auth(&s.username, Some(pw.as_str()))
            }
            if m.as_str() == "PROPFIND" {
                r = r.header("Depth", "0")
            }
        }
        let resp = r.body(body).send().await.map_err(|_| NET)?;
        if matches!(resp.status().as_u16(), 401 | 403) {
            return Err(AUTH);
        }
        Ok(resp)
    }
    async fn ensure(&self) -> Result<()> {
        if self.c.settings.provider == "webdav" {
            let mut dir = String::new();
            for seg in self.c.settings.prefix.trim_matches('/').split('/') {
                dir.push_str(seg);
                dir.push('/');
                let r = self
                    .request(Method::from_bytes(b"MKCOL").map_err(|_| NET)?, &dir, vec![])
                    .await?;
                if !r.status().is_success() && !matches!(r.status().as_u16(), 405 | 301) {
                    return Err("无法创建 WebDAV 目录");
                }
            }
        }
        Ok(())
    }
    async fn test(&self) -> Result<()> {
        self.ensure().await?;
        let p = &self.c.settings.prefix;
        let dav = self.c.settings.provider == "webdav";
        if dav
            && self
                .request(Method::from_bytes(b"PROPFIND").map_err(|_| NET)?, p, vec![])
                .await?
                .status()
                .is_success()
        {
            return Ok(());
        }
        let path = if dav {
            p.clone()
        } else {
            format!("{p}{MANIFEST}")
        };
        let r = self.request(Method::HEAD, &path, vec![]).await?;
        if r.status().is_success() || !dav && r.status() == 404 {
            Ok(())
        } else {
            Err(NET)
        }
    }
    async fn put(&self, file: &str, data: Vec<u8>) -> Result<()> {
        let r = self
            .request(
                Method::PUT,
                &format!("{}{file}", self.c.settings.prefix),
                data,
            )
            .await?;
        if r.status().is_success() {
            Ok(())
        } else {
            Err("上传失败，请检查远端目录与写入权限")
        }
    }
    async fn fetch(&self, file: &str, limit: usize) -> Result<Vec<u8>> {
        let mut r = self
            .request(
                Method::GET,
                &format!("{}{file}", self.c.settings.prefix),
                vec![],
            )
            .await?;
        if !r.status().is_success() {
            return Err("未找到可用的云端备份");
        }
        let mut b = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| NET)? {
            if b.len() + chunk.len() > limit {
                return Err("远端文件过大");
            }
            b.extend_from_slice(&chunk)
        }
        Ok(b)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    schema: String,
    updated_at_ms: i64,
    device_name: String,
    snapshot_sha256: String,
    size_bytes: usize,
    format: String,
}
pub enum Action {
    Test,
    Push,
    Preview,
    Restore(Vec<String>, bool),
}
fn cloud_json(bundle: &LpenvBundle) -> Result<Zeroizing<Vec<u8>>> {
    let bytes = serde_json::to_vec(bundle)
        .map(Zeroizing::new)
        .map_err(|_| "生成云快照失败")?;
    if bytes.len() > MAX_CLOUD_JSON_BYTES {
        return Err(CLOUD_TOO_LARGE);
    }
    Ok(bytes)
}
fn pack(state: &AppState, pass: &str, include_ai: bool) -> Result<(Vec<u8>, Value)> {
    let ids: Vec<_> = state
        .library
        .read()
        .or_recover()
        .profiles
        .iter()
        .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
        .map(|p| p.id)
        .collect();
    let mut environments = Vec::new();
    for id in ids {
        let (_, cookies, tabs) = harvest_profile_cookies_and_tabs(state, id);
        let lib = state.library.read().or_recover();
        let p = lib.get(id).map_err(|_| IO)?;
        if p.sync_to_phone && !p.archived && p.trashed == 0 {
            environments.push(build_env_payload(
                &lib,
                p,
                &cookies,
                &tabs,
                PullModules::all(),
            ));
        }
    }
    let wb = build_local_workbench_sync_payload(state).map_err(|_| IO)?;
    let stats = json!({"environments":environments.len(),"memos":wb.memos.len(),"cloudBookmarks":wb.cloud_bookmarks.len(),"webTools":wb.web_tools.len()});
    let vault =
        {
            let lib = state.library.read().or_recover();
            let mut entries: Vec<_> = lib
                .accounts
                .iter()
                .filter(|a| a.profile_id == 0)
                .map(account_to_synced_vault)
                .collect();
            entries.extend(lib.deleted_accounts.iter().map(|(id, &updated_at_ms)| {
                SyncedVaultEntry {
                    id: id.clone(),
                    updated_at_ms,
                    deleted: true,
                    ..Default::default()
                }
            }));
            entries
        };
    let bundle = LpenvBundle {
        ai_quota_pool: include_ai
            .then(|| super::ai_quota::seal_pool(state, pass))
            .transpose()?,
        vault,
        schema: BUNDLE_SCHEMA_V2.into(),
        exported_at_ms: now_ms(),
        environments,
        workbench: Some(wb),
    };
    let data = encrypt_lpenv_json(&cloud_json(&bundle)?, Some(pass.trim()), None, false)
        .map_err(|_| "加密失败，请检查口令及快照大小")?;
    if data.len() > MAX_LPENV_BYTES {
        return Err("快照超过大小上限");
    }
    Ok((data, stats))
}
fn restore(state: &AppState, mut bundle: LpenvBundle, action: Action) -> Result<Value> {
    let wb = bundle.workbench.take().unwrap_or_default();
    if let Action::Restore(selected, include) = action {
        let ((report, cookies), vault) = {
            let mut lib = state.library.write().or_recover();
            let mut next = lib.clone();
            bundle
                .environments
                .retain(|p| selected.contains(&p.sync_uuid));
            let report = commit_lpenv_bundle(&mut next, &bundle, &[]).map_err(|_| MERGE)?;
            let vault = merge_vault_entries(&mut next, &bundle.vault, None);
            *lib = next;
            (report, vault)
        };
        state.persist().map_err(|_| MERGE)?;
        for (pid, items) in cookies {
            apply_cookies_to_profile(state, pid, &items).map_err(|_| MERGE)?;
        }
        let stats = if include {
            merge_workbench_sync(state, wb).map_err(|_| MERGE)?.stats
        } else {
            Default::default()
        };
        Ok(json!({"profiles":report,"workbench":stats,"vault":vault}))
    } else {
        let mut profiles = preview_lpenv_bundle(&state.library.read().or_recover(), &bundle);
        for e in &mut profiles.environments {
            e.name = super::rpc::public_label(&e.name).to_owned();
            e.group.clear();
            e.existing_name = None;
        }
        let totals = json!({"memos":wb.memos.len(),"cloudBookmarks":wb.cloud_bookmarks.len(),"webTools":wb.web_tools.len()});
        let changes = simulate_merge(state, wb).map_err(|_| MERGE)?;
        let mut scratch = state.library.read().or_recover().clone();
        let vault = merge_vault_entries(&mut scratch, &bundle.vault, None);
        Ok(
            json!({"profiles":profiles,"workbench":totals,"changes":changes,"vaultCount":bundle.vault.len(),"vault":vault}),
        )
    }
}
async fn execute(
    state: Arc<AppState>,
    config: &Config,
    action: Action,
    preview: &mut Option<String>,
) -> Result<Value> {
    let client = CloudSyncClient::new(config)?;
    if matches!(action, Action::Test) {
        client.test().await?;
        return Ok(json!({"ok":true}));
    }
    let pass = reveal(&config.pass)?;
    if pass.trim().is_empty() {
        return Err("请设置 age 加密口令");
    }
    let include_ai = config.settings.include_ai_pool;
    if matches!(action, Action::Push) {
        let (data, stats) = tokio::task::spawn_blocking(move || pack(&state, &pass, include_ai))
            .await
            .map_err(|_| IO)??;
        let manifest = Manifest {
            schema: SCHEMA.into(),
            updated_at_ms: now_ms(),
            device_name: "LumaBrowse-Desktop".into(),
            snapshot_sha256: sha(&data),
            size_bytes: data.len(),
            format: "age-v1".into(),
        };
        client.ensure().await?;
        client.put(SNAP, data).await?;
        client
            .put(MANIFEST, serde_json::to_vec(&manifest).map_err(|_| IO)?)
            .await?;
        *preview = None;
        return Ok(json!({"manifest":manifest,"stats":stats}));
    }
    let invalid = "云端清单无效";
    let manifest: Manifest =
        serde_json::from_slice(&client.fetch(MANIFEST, 16384).await?).map_err(|_| invalid)?;
    if manifest.schema != SCHEMA
        || manifest.format != "age-v1"
        || manifest.size_bytes > MAX_LPENV_BYTES
    {
        return Err(invalid);
    }
    let data = client.fetch(SNAP, MAX_LPENV_BYTES).await?;
    if sha(&data) != manifest.snapshot_sha256 || data.len() != manifest.size_bytes {
        return Err("SHA-256 校验失败，已拒绝恢复");
    }
    let is_preview = matches!(action, Action::Preview);
    if !is_preview && preview.as_ref() != Some(&manifest.snapshot_sha256) {
        return Err("快照已变更，请重新预览");
    }
    *preview = None;
    let mut result = tokio::task::spawn_blocking(move || {
        let b = decrypt_lpenv_bundle(&data, Some(&pass), None).map_err(|_| LOCK)?;
        let pool = if include_ai {
            b.ai_quota_pool
                .as_ref()
                .map(|sealed| super::ai_quota::open_pool(sealed, &pass))
                .transpose()?
        } else {
            None
        };
        let present = b.ai_quota_pool.is_some();
        APPLYING.set(true);
        let result = restore(&state, b, action).and_then(|mut v| {
            v["hasAiPool"] = json!(present);
            v["aiPoolCount"] = json!(pool.as_ref().map_or(0, Vec::len));
            if !is_preview && let Some(entries) = pool {
                v["aiPoolAdded"] = json!(super::ai_quota::merge_pool(&state, entries)?);
            }
            Ok(v)
        });
        APPLYING.set(false);
        result
    })
    .await
    .map_err(|_| IO)??;
    if is_preview {
        *preview = Some(manifest.snapshot_sha256.clone())
    }
    result["snapshotSha256"] = json!(manifest.snapshot_sha256);
    Ok(result)
}
pub async fn run(state: Arc<AppState>, action: Action) -> Result<Value> {
    let mut preview = state.sync.cloud.lock().await;
    let mut c = read(&state.data_dir)?;
    let dir = match action {
        Action::Push => "push",
        Action::Restore(..) => "pull",
        _ => "",
    };
    let dirty = state.sync.auto_cloud.dirty.load(SeqCst);
    let result = execute(state.clone(), &c, action, &mut preview).await;
    if result.is_ok() && !dir.is_empty() {
        let _ = state
            .sync
            .auto_cloud
            .dirty
            .compare_exchange(dirty, 0, SeqCst, SeqCst);
    }
    c.last_error = result.as_ref().err().copied().unwrap_or_default().into();
    if let Ok(v) = &result
        && !dir.is_empty()
    {
        c.last_direction = dir.into();
        c.last_sync_at_ms = now_ms();
        c.last_snapshot_sha256 = v["snapshotSha256"]
            .as_str()
            .or_else(|| v["manifest"]["snapshotSha256"].as_str())
            .unwrap_or_default()
            .into();
    }
    c.persist(&state.data_dir)?;
    result
}

use std::sync::{
    Mutex, OnceLock, Weak,
    atomic::{AtomicBool, AtomicI64, Ordering::SeqCst},
};
thread_local! {static APPLYING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
#[derive(Default)]
pub struct AutoCloud {
    enabled: AtomicBool,
    dirty: AtomicI64,
    owner: OnceLock<Weak<AppState>>,
    library: Mutex<Option<String>>,
    board: Mutex<Option<String>>,
    exiting: AtomicBool,
}
impl AutoCloud {
    pub fn init(&self, state: &Arc<AppState>) {
        let _ = self.owner.set(Arc::downgrade(state));
        self.enabled.store(
            read(&state.data_dir).is_ok_and(|c| c.settings.auto_sync_enabled),
            SeqCst,
        );
        self.library_changed(&state.library.read().or_recover());
        self.board_changed(&state.workbench.read().or_recover());
    }
    pub fn pool_changed(&self, root: &Path) {
        if self.enabled.load(SeqCst)
            && !APPLYING.get()
            && read(root).is_ok_and(|c| c.settings.include_ai_pool)
        {
            self.dirty.store(now_ms(), SeqCst);
        }
    }
    pub fn library_changed(&self, lib: &crate::core::model::Library) {
        let synced = lib
            .profiles
            .iter()
            .filter(|p| p.sync_to_phone)
            .collect::<Vec<_>>();
        self.observe(
            &self.library,
            (&synced, &lib.accounts, &lib.deleted_accounts),
            "env",
            "env_updated",
        );
    }
    pub fn board_changed(&self, wb: &crate::plugins::registry::WorkbenchState) {
        self.observe(
            &self.board,
            (&wb.canvas_layout, &wb.cloud_bookmarks, &wb.custom_plugins),
            "workbench",
            "workbench_updated",
        );
    }
    fn observe(&self, slot: &Mutex<Option<String>>, data: impl Serialize, topic: &str, kind: &str) {
        let Ok(bytes) = serde_json::to_vec(&data) else {
            return;
        };
        let digest = sha(Zeroizing::new(bytes));
        let mut lock = slot.lock().or_recover();
        if lock.as_ref() == Some(&digest) {
            return;
        }
        if lock.replace(digest).is_none() {
            return;
        }
        if let Some(state) = self.owner.get().and_then(Weak::upgrade) {
            state.sync.events.publish(None, topic, kind, json!({}));
        }
        if self.enabled.load(SeqCst) && !APPLYING.get() {
            self.dirty.store(now_ms(), SeqCst);
        }
    }
    pub fn on_exit(&self) {
        if self.exiting.swap(true, SeqCst) || self.dirty.load(SeqCst) == 0 {
            return;
        }
        if let Some(state) = self.owner.get().and_then(Weak::upgrade) {
            let _ = std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(async {
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_secs(15),
                            auto_upload(state, true),
                        )
                        .await;
                    });
                }
            })
            .join();
        }
    }
}
pub async fn watch_changes(owner: Weak<AppState>) {
    while let Some(state) = owner.upgrade() {
        if state.sync.auto_cloud.exiting.load(SeqCst) {
            break;
        }
        let failed = auto_upload(state, false).await;
        tokio::time::sleep(std::time::Duration::from_secs(if failed { 60 } else { 1 })).await;
    }
}
async fn auto_upload(state: Arc<AppState>, exit: bool) -> bool {
    let auto = &state.sync.auto_cloud;
    let at = auto.dirty.load(SeqCst);
    if at == 0 || (!exit && now_ms() - at < 15000) {
        return false;
    }
    let mut preview = state.sync.cloud.lock().await;
    let Ok(mut c) = read(&state.data_dir) else {
        return true;
    };
    if auto.dirty.load(SeqCst) != at
        || !c.settings.enabled
        || !c.settings.auto_sync_enabled
        || c.pass.is_empty()
        || !endpoint(&c.settings).is_ok_and(|u| u.scheme() == "https")
    {
        return false;
    }
    let result = execute(state.clone(), &c, Action::Push, &mut preview).await;
    c.last_error = result.as_ref().err().copied().unwrap_or_default().into();
    if let Ok(v) = &result {
        c.last_sync_at_ms = now_ms();
        c.last_direction = "push".into();
        c.last_snapshot_sha256 = v["manifest"]["snapshotSha256"]
            .as_str()
            .unwrap_or_default()
            .into();
        let _ = auto.dirty.compare_exchange(at, 0, SeqCst, SeqCst);
    }
    let _ = c.persist(&state.data_dir);
    result.is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn auto_upload_off_by_default_debounced_and_no_restore_echo() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let a = AppState::init(root.join("state"), root.clone()).unwrap();
        let auto = &a.sync.auto_cloud;
        assert!(!auto.enabled.load(SeqCst));
        let cfg = |endpoint: &str| {
            serde_json::from_value(json!({"provider":"webdav","enabled":true,"autoSyncEnabled":true,"endpoint":endpoint,"passphrase":"unit-test-phrase"})).unwrap()
        };
        assert!(save(&a, cfg("http://127.0.0.1:18888")).await.is_err());
        save(&a, cfg("https://example.invalid")).await.unwrap();
        a.library
            .write()
            .unwrap()
            .deleted_accounts
            .insert("test".into(), 123);
        a.persist().unwrap();
        let at = auto.dirty.load(SeqCst);
        assert!(at > 0);
        assert!(!auto_upload(a.clone(), false).await);
        assert_eq!(auto.dirty.load(SeqCst), at);
        auto.dirty.store(0, SeqCst);
        a.persist().unwrap();
        assert_eq!(auto.dirty.load(SeqCst), 0);
        APPLYING.set(true);
        a.library
            .write()
            .unwrap()
            .deleted_accounts
            .insert("restored".into(), 321);
        a.persist().unwrap();
        APPLYING.set(false);
        assert_eq!(auto.dirty.load(SeqCst), 0);
        drop(a);
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn cloud_json_limit_counts_uncompressed_utf8_bytes() {
        let mut bundle = LpenvBundle {
            ai_quota_pool: None,
            vault: Vec::new(),
            schema: BUNDLE_SCHEMA_V2.into(),
            exported_at_ms: 1,
            environments: vec![],
            workbench: Some(CloudWorkbenchBundle {
                memos: vec![crate::sync::SyncedMemo {
                    content: "界".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        };
        let limit = 32 * 1024 * 1024;
        let padding = limit - cloud_json(&bundle).unwrap().len();
        bundle.workbench.as_mut().unwrap().memos[0]
            .content
            .push_str(&"x".repeat(padding));
        assert_eq!(cloud_json(&bundle).unwrap().len(), limit);
        bundle.workbench.as_mut().unwrap().memos[0]
            .content
            .push('x');
        assert_eq!(cloud_json(&bundle).unwrap_err(), CLOUD_TOO_LARGE);
    }
    #[test]
    fn rfc4231_case1() {
        assert_eq!(
            hmac(&[0x0b; 20], b"Hi There")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }
    #[test]
    fn aws_s3_get_object() {
        let stamp = "20130524T000000Z";
        let canonical = canonical(
            &Method::GET,
            &"https://examplebucket.s3.amazonaws.com/test.txt"
                .parse()
                .unwrap(),
            &sha(""),
            stamp,
        )
        .replace("\nx-amz-content-", "\nrange:bytes=0-9\nx-amz-content-")
        .replace("host;", "host;range;");
        assert_eq!(
            sha(&canonical),
            "7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972"
        );
        assert_eq!(
            signature(
                "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
                "us-east-1",
                stamp,
                &canonical
            ),
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[tokio::test]
    async fn opt_in_pool_nested_age_and_safe_disabled_restore() -> super::super::node::SyncResult<()>
    {
        use crate::sync::ai_quota::{merge_pool, open_pool, seed_for_tests};
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let a = AppState::init(root.join("a"), root.clone())?;
        let b = AppState::init(root.join("b"), root.clone())?;
        let secret = "only-a-test-credential";
        let gateway = "independent-test-local-token";
        let pass = "unit-test-strong-pass";
        seed_for_tests(&a, secret, gateway)?;
        let old = pack(&a, pass, false)?.0;
        let bundle = decrypt_lpenv_bundle(&old, Some(pass), None)?;
        assert!(
            bundle.ai_quota_pool.is_none()
                && !serde_json::to_value(bundle)?
                    .as_object()
                    .unwrap()
                    .contains_key("aiQuotaPool")
        );
        let data = pack(&a, pass, true)?.0;
        let bundle = decrypt_lpenv_bundle(&data, Some(pass), None)?;
        let sealed = bundle.ai_quota_pool.unwrap();
        assert_eq!(sealed.as_object().unwrap().len(), 2);
        assert_eq!(sealed["format"], "age-v1");
        assert!(!sealed.to_string().contains(secret));
        let entries = open_pool(&sealed, pass)?;
        assert!(!serde_json::to_string(&entries)?.contains(gateway));
        assert_eq!(entries[0]["apiKey"], secret);
        assert_eq!(merge_pool(&b, entries.clone())?, 1);
        assert_eq!(merge_pool(&b, entries)?, 0);
        let view = b.sync.ai.view(&b, false);
        assert!(!view.to_string().contains(secret));
        assert_eq!(view["accounts"][0]["enabled"], false);
        assert_eq!(view["accounts"][0]["modelFilter"], "gpt-");
        assert!(open_pool(&sealed, "wrong").is_err());
        a.sync.ai.stop();
        drop((a, b));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
}
