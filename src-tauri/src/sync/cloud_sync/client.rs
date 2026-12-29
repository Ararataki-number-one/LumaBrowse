//! WebDAV and S3 requests, bounded downloads and generation publication.

use super::config::{Config, endpoint, reveal};
use super::contract::{AUTH, CONFLICT, INVALID, IO, NET, Result};
use super::manifest::{MANIFEST, SCHEMA, Snapshot};
use super::signing::{SIGNED, canonical, sha, signature};
use crate::{
    core::model::now_ms,
    updater::{BridgeGuard, build_updater_http_client},
};
use reqwest::{Method, Url};
use serde_json::{Value, json};

pub(super) struct Object {
    pub(super) bytes: Vec<u8>,
    etag: Option<String>,
}

pub(super) struct CloudSyncClient<'a> {
    c: &'a Config,
    http: reqwest::Client,
    _guard: Option<BridgeGuard>,
    base: Url,
}
impl<'a> CloudSyncClient<'a> {
    pub(super) fn new(c: &'a Config) -> Result<Self> {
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
        self.conditional(m, path, body, None).await
    }
    async fn conditional(
        &self,
        m: Method,
        path: &str,
        body: Vec<u8>,
        condition: Option<&str>,
    ) -> Result<reqwest::Response> {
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
        if let Some(tag) = condition {
            r = r.header(
                if tag == "*" {
                    "If-None-Match"
                } else {
                    "If-Match"
                },
                tag,
            );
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
            for sub in ["snapshots/", "manifests/"] {
                let r = self
                    .request(
                        Method::from_bytes(b"MKCOL").map_err(|_| NET)?,
                        &format!("{dir}{sub}"),
                        vec![],
                    )
                    .await?;
                if !r.status().is_success() && !matches!(r.status().as_u16(), 405 | 301) {
                    return Err(NET);
                }
            }
        }
        Ok(())
    }
    pub(super) async fn test(&self) -> Result<()> {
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
    async fn put(&self, file: &str, data: Vec<u8>, condition: Option<&str>) -> Result<()> {
        let r = self
            .conditional(
                Method::PUT,
                &format!("{}{file}", self.c.settings.prefix),
                data,
                condition,
            )
            .await?;
        match r.status().as_u16() {
            200..=299 => Ok(()),
            409 | 412 => Err(CONFLICT),
            _ => Err("上传失败，请检查远端目录与写入权限"),
        }
    }
    async fn get(&self, file: &str, limit: usize) -> Result<Option<Object>> {
        let mut r = self
            .request(
                Method::GET,
                &format!("{}{file}", self.c.settings.prefix),
                vec![],
            )
            .await?;
        if r.status() == 404 {
            return Ok(None);
        }
        if r.status() != 200 {
            return Err(NET);
        }
        let etag = r
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .filter(|s| s.starts_with('"') && s.ends_with('"'))
            .map(str::to_owned);
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| NET)? {
            if bytes.len() + chunk.len() > limit {
                return Err("远端文件过大");
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Some(Object { bytes, etag }))
    }
    pub(super) async fn pointer(&self) -> Result<Option<Object>> {
        self.get(MANIFEST, 64 * 1024).await
    }
    async fn verified(&self, s: &Snapshot) -> Result<Vec<u8>> {
        let data = self
            .get(&s.path, s.size)
            .await?
            .ok_or("未找到可用的云端备份")?
            .bytes;
        if data.len() != s.size || sha(&data) != s.digest {
            return Err("SHA-256 校验失败，已拒绝恢复");
        }
        Ok(data)
    }
    pub(super) async fn fetch_snapshot(&self, m: &Value) -> Result<(Snapshot, Vec<u8>, bool)> {
        let current = Snapshot::parse(m, false)?;
        match self.verified(&current).await {
            Ok(data) => Ok((current, data, false)),
            Err(e) if m["schema"] == SCHEMA && m["previousSnapshotPath"].is_string() => {
                let previous = Snapshot::parse(m, true)?;
                let data = self.verified(&previous).await.map_err(|_| e)?;
                Ok((previous, data, true))
            }
            Err(e) => Err(e),
        }
    }
    pub(super) async fn publish(&self, data: Vec<u8>, stats: &Value) -> Result<Value> {
        self.ensure().await?;
        let base = self.pointer().await?;
        let previous = if let Some(old) = &base {
            let m: Value = serde_json::from_slice(&old.bytes).map_err(|_| INVALID)?;
            Some(self.fetch_snapshot(&m).await?.0)
        } else {
            None
        };
        let at = now_ms();
        let generation = format!("{at}-{:08x}", uuid::Uuid::new_v4().as_fields().0);
        let path = format!("snapshots/{generation}.lpenv");
        let archive = format!("manifests/{generation}.json");
        let digest = sha(&data);
        let mut m = json!({"schema":SCHEMA,"version":2,"updatedAtMs":at,"deviceName":"LumaBrowse-Desktop",
            "format":"age-v1","generation":generation,"snapshotPath":path,"manifestPath":archive,
            "sha256":digest,"snapshotSha256":digest,"sizeBytes":data.len(),"envCount":stats["environments"],
            "summary":stats,"nodeId":stats["nodeId"],"vaultCount":stats["vaultCount"],"aiQuotaCount":stats["aiQuotaCount"],"previousGeneration":null});
        if let Some(prev) = previous {
            m["previousGeneration"] = json!(prev.generation);
            m["previousSnapshotPath"] = json!(prev.path);
            m["previousSha256"] = json!(prev.digest);
            m["previousSizeBytes"] = json!(prev.size);
        }
        let snapshot = Snapshot::parse(&m, false)?;
        self.put(&path, data, Some("*")).await?;
        self.verified(&snapshot).await?;
        let raw = serde_json::to_vec(&m).map_err(|_| IO)?;
        self.put(&archive, raw.clone(), Some("*")).await?;
        if self
            .get(&archive, 65536)
            .await?
            .is_none_or(|o| o.bytes != raw)
        {
            return Err(INVALID);
        }
        // DAV stores without strong ETags only support an optimistic recheck.
        let condition = match &base {
            None => Some("*"),
            Some(o) => o.etag.as_deref(),
        };
        if condition.is_none()
            && self.pointer().await?.as_ref().map(|o| &o.bytes) != base.as_ref().map(|o| &o.bytes)
        {
            return Err(CONFLICT);
        }
        let published = self.put(MANIFEST, raw.clone(), condition).await;
        if published == Err(CONFLICT) {
            return Err(CONFLICT);
        }
        // Recover a lost acknowledgement only if the exact pointer is visible.
        if self.pointer().await?.is_none_or(|o| o.bytes != raw) {
            return Err(published.err().unwrap_or(CONFLICT));
        }
        // Preserve the entire immutable chain. No deletion without a safe
        // listing/lease protocol across all writers.
        Ok(m)
    }
}
