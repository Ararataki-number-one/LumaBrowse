//! Cookie interchange (JSON / Netscape / Name=Value header), value masking, and pending cookie staging.
use crate::core::vault::{self, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};
use url::{Host, Url};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ITEMS: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieItem {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default)]
    pub path: String,
    #[serde(default, alias = "expirationDate")]
    pub expires: Option<f64>,
    #[serde(default, alias = "http_only")]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub same_site: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieSummaryItem {
    pub name: String,
    pub masked_value: String,
    pub domain: String,
    pub path: String,
    pub expires: Option<f64>,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCookiesView {
    pub profile_id: u32,
    pub live: bool,
    pub count: usize,
    pub domains: Vec<(String, usize)>,
    pub items: Vec<CookieSummaryItem>,
}

fn domain(raw: &str) -> Result<String> {
    let err = "Cookie 域名无效";
    let host = raw.strip_prefix('.').unwrap_or(raw);
    if host.is_empty() || host.contains('%') || host.chars().any(char::is_control) {
        return Err(err.into());
    }
    let parsed = Host::parse(host).map_err(|_| err)?;
    if let Host::Domain(s) = &parsed {
        if s.len() > 253
            || s.split('.').any(|part| {
                !(1..=63).contains(&part.len())
                    || part.starts_with('-')
                    || part.ends_with('-')
                    || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(err.into());
        }
        if raw.starts_with('.') {
            return Ok(format!(".{s}"));
        }
    } else if raw.starts_with('.')
        || !host.eq_ignore_ascii_case(&parsed.to_string()) && matches!(parsed, Host::Ipv4(_))
    {
        return Err(err.into());
    }
    Ok(parsed.to_string())
}

fn header_host(input: &str) -> Result<String> {
    if input.chars().any(char::is_control) {
        return Err("Cookie 域名无效".into());
    }
    let input = input.trim();
    if input.is_empty() {
        return Err("Name=Value 格式需要指定默认域名或填写窗口主页".into());
    }
    if input.contains("://") {
        let url = Url::parse(input).map_err(|_| "默认网址无效")?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("请使用不含登录信息的 HTTP 或 HTTPS 网址".into());
        }
        return Ok(url.host_str().ok_or("默认网址缺少域名")?.into());
    }
    Ok(input.into())
}

impl CookieItem {
    pub fn normalize(&mut self) -> Result<()> {
        if self.name.is_empty()
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_|~\x60".contains(&b))
        {
            return Err("Cookie 名称无效".into());
        }
        if self.path.is_empty() {
            self.path.push('/');
        }
        if !self.path.starts_with('/')
            || self.path.contains([';', '\\'])
            || self.value.contains(';')
            || self
                .path
                .chars()
                .chain(self.value.chars())
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err("Cookie 值或路径无效".into());
        }
        self.domain = domain(&self.domain)?;
        self.expires = self.expires.filter(|v| *v > 0.);
        self.same_site = match self.same_site.to_ascii_lowercase().as_str() {
            "none" | "no_restriction" => "none",
            "strict" => "strict",
            "" | "lax" | "unspecified" => "lax",
            _ => return Err("Cookie SameSite 无效".into()),
        }
        .into();
        Ok(())
    }

    pub fn masked(&self) -> CookieSummaryItem {
        CookieSummaryItem {
            name: self.name.clone(),
            masked_value: mask_value(&self.value),
            domain: self.domain.clone(),
            path: self.path.clone(),
            expires: self.expires,
            http_only: self.http_only,
            secure: self.secure,
            same_site: self.same_site.clone(),
        }
    }
}

fn flag(s: &str) -> Result<bool> {
    Ok(s.to_ascii_lowercase()
        .parse()
        .map_err(|_| "Netscape Cookie 标记无效")?)
}

fn netscape(raw: &str) -> Result<Vec<CookieItem>> {
    let mut items = Vec::new();
    for line in raw.lines() {
        let prefix = "#HttpOnly_";
        let http_only = line.starts_with(prefix);
        if line.trim().is_empty() || (!http_only && line.trim_start().starts_with('#')) {
            continue;
        }
        let fields: Vec<_> = line
            .strip_prefix(prefix)
            .unwrap_or(line)
            .splitn(8, '\t')
            .collect();
        let [host, subdomains, path, secure, expiry, name, value] = fields[..] else {
            return Err("Netscape Cookie 每行应有 7 列".into());
        };
        let mut domain = host.to_owned();
        if flag(subdomains)? && !domain.starts_with('.') {
            domain.insert(0, '.');
        }
        items.push(CookieItem {
            domain,
            name: name.into(),
            value: value.into(),
            path: path.into(),
            http_only,
            secure: flag(secure)?,
            same_site: "lax".into(),
            expires: Some(expiry.parse::<i64>().map_err(|_| "Cookie 到期时间无效")? as f64),
        });
    }
    Ok(items)
}

fn header(raw: &str, default_domain: &str) -> Result<Vec<CookieItem>> {
    let host = domain(&header_host(default_domain)?)?;
    raw.trim_matches(' ')
        .split_terminator(';')
        .map(|pair| {
            let (name, value) = pair
                .trim_matches(' ')
                .split_once('=')
                .ok_or("请使用 Name=Value 格式")?;
            Ok(CookieItem {
                name: name.into(),
                value: value.into(),
                domain: host.clone(),
                path: "/".into(),
                expires: None,
                secure: false,
                http_only: false,
                same_site: "lax".into(),
            })
        })
        .collect()
}

pub fn parse(raw: &str, default_domain: &str) -> Result<(String, Vec<CookieItem>)> {
    if raw.len() > MAX_BYTES {
        return Err("Cookie 文本不能超过 2 MB".into());
    }
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let (format, mut items) = if raw.trim_start().starts_with('[') {
        (
            "json",
            serde_json::from_str(raw).map_err(|_| "Cookie JSON 数组格式无效")?,
        )
    } else if raw.contains('\t') || raw.trim_start().starts_with("# Netscape") {
        ("netscape", netscape(raw)?)
    } else {
        ("header", header(raw, default_domain)?)
    };
    if !(1..=MAX_ITEMS).contains(&items.len()) {
        return Err(format!(
            "每批限 1～2000 条 Cookie，新增 0，替换 0，跳过 {}，失败 0",
            items.len()
        )
        .into());
    }
    for item in &mut items {
        item.normalize()?;
    }
    Ok((format.into(), items))
}

pub fn to_json(items: &[CookieItem]) -> String {
    serde_json::to_string_pretty(items).unwrap_or_else(|_| "[]".into())
}

pub fn to_netscape(items: &[CookieItem]) -> String {
    let mut out = String::from("# Netscape HTTP Cookie File\n\n");
    let flag = |b| if b { "TRUE" } else { "FALSE" };
    for c in items {
        let _ = writeln!(
            out,
            "{}{}\t{}\t{}\t{}\t{}\t{}\t{}",
            if c.http_only { "#HttpOnly_" } else { "" },
            c.domain,
            flag(c.domain.starts_with('.')),
            c.path,
            flag(c.secure),
            c.expires.unwrap_or_default().max(0.) as u64,
            c.name,
            c.value
        );
    }
    out
}

pub fn mask_value(value: &str) -> String {
    let n = value.chars().count();
    if n <= 4 {
        return "••••".into();
    }
    format!(
        "{}••••{}",
        value.chars().take(2).collect::<String>(),
        value.chars().skip(n - 2).collect::<String>()
    )
}

pub fn domain_summary(items: &[CookieItem]) -> Vec<(String, usize)> {
    let mut counts = BTreeMap::new();
    for item in items {
        *counts.entry(item.domain.clone()).or_default() += 1;
    }
    counts.into_iter().collect()
}

pub fn view_from_items(profile_id: u32, live: bool, items: &[CookieItem]) -> ProfileCookiesView {
    ProfileCookiesView {
        profile_id,
        live,
        count: items.len(),
        domains: domain_summary(items),
        items: items.iter().map(CookieItem::masked).collect(),
    }
}

fn pending_path(data_dir: &Path, profile_id: u32) -> std::path::PathBuf {
    data_dir
        .join("pending_cookies")
        .join(format!("{profile_id}.dpapi"))
}

use crate::core::{RecoverLock, storage::atomic_write};
use std::sync::{Mutex, MutexGuard};

static QUEUES: [Mutex<()>; 128] = [const { Mutex::new(()) }; 128];
pub(crate) fn lock_queues(ids: impl Iterator<Item = u32>) -> Vec<MutexGuard<'static, ()>> {
    ids.map(|id| id as usize % QUEUES.len())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|i| QUEUES[i].lock().or_recover())
        .collect()
}
#[derive(Serialize, Deserialize, Default, PartialEq)]
enum Delivery {
    #[default]
    Pending,
    Applying,
    Acknowledged,
    RetryPending,
}
#[derive(Default, Serialize, Deserialize)]
struct Batch {
    revision: u64,
    state: Delivery,
    items: Vec<CookieItem>,
}
#[derive(Default, Serialize, Debug)]
pub struct Received {
    pub accepted: usize,
    pub replaced: usize,
    pub skipped: usize,
    pub failed: usize,
}
impl Received {
    pub fn count(&self) -> usize {
        self.accepted + self.replaced
    }
}
fn load(path: &Path) -> Result<Batch> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Batch::default()),
        Err(e) => return Err(e.into()),
    };
    let plain = zeroize::Zeroizing::new(vault::unprotect_string(&raw)?);
    let mut batch: Batch = if plain.trim_start().starts_with('[') {
        Batch {
            items: serde_json::from_str(&plain)?,
            ..Default::default()
        }
    } else {
        serde_json::from_str(&plain)?
    };
    if batch.state == Delivery::Acknowledged {
        batch.items.clear();
    }
    Ok(batch)
}
fn encode(b: &Batch) -> Result<Vec<u8>> {
    let plain = zeroize::Zeroizing::new(serde_json::to_string(b)?);
    Ok(vault::protect_string(&plain)?.into_bytes())
}
/// Caller holds the corresponding queue lock through commit.
pub(crate) fn prepare(root: &Path, id: u32, items: &[CookieItem]) -> Result<(Vec<u8>, Received)> {
    let mut b = load(&pending_path(root, id))?;
    let mut result = Received::default();
    for mut item in items.iter().cloned() {
        if item.normalize().is_err() {
            result.failed += 1;
            continue;
        }
        if let Some(old) = b
            .items
            .iter_mut()
            .find(|c| c.domain == item.domain && c.name == item.name && c.path == item.path)
        {
            *old = item;
            result.replaced += 1;
        } else if b.items.len() < MAX_ITEMS {
            b.items.push(item);
            result.accepted += 1;
        } else {
            result.skipped += 1;
        }
    }
    b.state = Delivery::Pending;
    b.revision = b
        .revision
        .checked_add(1)
        .ok_or("cookie revision exhausted")?;
    Ok((encode(&b)?, result))
}
pub fn stage_pending(root: &Path, id: u32, items: &[CookieItem]) -> Result<Received> {
    let _locks = lock_queues(std::iter::once(id));
    let (bytes, result) = prepare(root, id, items)?;
    if result.count() > 0 {
        atomic_write(&pending_path(root, id), &bytes)?;
    }
    Ok(result)
}
pub fn read_pending(root: &Path, id: u32) -> Result<Vec<CookieItem>> {
    let _locks = lock_queues(std::iter::once(id));
    Ok(load(&pending_path(root, id))?.items)
}
pub fn deliver(
    root: &Path,
    id: u32,
    apply: impl FnOnce(&[CookieItem]) -> Result<usize>,
) -> Result<()> {
    let _locks = lock_queues(std::iter::once(id));
    let path = pending_path(root, id);
    let mut b = load(&path)?;
    if b.state == Delivery::Acknowledged {
        fs::remove_file(path)?;
        return Ok(());
    }
    if b.items.is_empty() {
        return Ok(());
    }
    b.state = Delivery::Applying;
    atomic_write(&path, &encode(&b)?)?;
    let ok = apply(&b.items).is_ok_and(|n| n == b.items.len());
    if load(&path)?.revision != b.revision {
        return Err("Cookie 暂存已更新".into());
    }
    b.state = if ok {
        Delivery::Acknowledged
    } else {
        Delivery::RetryPending
    };
    atomic_write(&path, &encode(&b)?)?;
    if !ok {
        return Err("Cookie 写入待重试".into());
    }
    fs::remove_file(path)?;
    Ok(())
}
pub fn clear_pending(data_dir: &Path, profile_id: u32) {
    let _locks = lock_queues(std::iter::once(profile_id));
    let _ = fs::remove_file(pending_path(data_dir, profile_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_serializes_imports_and_retries_after_crash() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let (_, base) = parse("a=1", "example.com")?;
        std::thread::scope(|s| {
            for n in 0..2 {
                let mut batch = vec![base[0].clone(); 1000];
                for (i, c) in batch.iter_mut().enumerate() {
                    c.name = format!("k{n}_{i}");
                }
                let dir = &root;
                s.spawn(move || assert_eq!(stage_pending(dir, 1, &batch).unwrap().accepted, 1000));
            }
        });
        let mut changed = base[0].clone();
        changed.name = "k0_1".into();
        let r = stage_pending(&root, 1, &[changed, base[0].clone()])?;
        assert_eq!((r.replaced, r.skipped, r.count()), (1, 1, 1));
        let path = pending_path(&root, 1);
        let mut b = load(&path)?;
        b.state = Delivery::Applying;
        atomic_write(&path, &encode(&b)?)?;
        assert!(deliver(&root, 1, |_| Ok(0)).is_err());
        deliver(&root, 1, |items| {
            assert_eq!(items.len(), 2000);
            Ok(items.len())
        })?;
        assert!(!path.exists());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
    #[test]
    fn parses_all_three_formats_and_masks() {
        let (_, json_items) = parse(
            r#"[{"name":"sid","value":"secret1234","domain":".example.com","httpOnly":true}]"#,
            "",
        )
        .unwrap();
        assert_eq!(json_items[0].masked().masked_value, "se••••34");
        let ns = to_netscape(&json_items);
        let (fmt, ns_items) = parse(&ns, "").unwrap();
        assert_eq!(fmt, "netscape");
        assert_eq!(ns_items, json_items);
        let (fmt2, hdr_items) = parse("a=1; b=hello", "https://shop.example.com/").unwrap();
        assert_eq!(fmt2, "header");
        assert_eq!(hdr_items.len(), 2);
        assert_eq!(hdr_items[0].domain, "shop.example.com");

        // DPAPI pending cookie staging roundtrip
        let dir = std::env::temp_dir().join(format!("luma-v2-ck-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        stage_pending(&dir, 9, &json_items).unwrap();
        let disk = fs::read_to_string(pending_path(&dir, 9)).unwrap();
        assert!(!disk.contains("secret1234"));
        assert!(disk.starts_with(vault::PREFIX));
        assert!(deliver(&dir, 9, |_| Err("CDP offline".into())).is_err());
        assert_eq!(read_pending(&dir, 9).unwrap(), json_items);
        deliver(&dir, 9, |items| Ok(items.len())).unwrap();
        assert!(read_pending(&dir, 9).unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
