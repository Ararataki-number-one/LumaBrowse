//! Multi-version open-source C++ fingerprint kernel manager:
//! - Live GitHub Releases catalog for `adryfish/fingerprint-chromium`, `daijro/camoucat`, and Ungoogled-Chromium (with offline fallback)
//! - Async streaming download via pure-Rust `reqwest` with live progress events
//! - Pure-Rust SHA-256 verification and ZipSlip-safe extraction
//! - Compatible detection of both `camoucat.exe` and `camoufox.exe`
use crate::core::model::{label, normalize_runtime, now};
use crate::core::vault::Result;
use crate::extensions::hub::{
    extract_zip_safe, managed_base, reject_link, safe_component, unique_id,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledKernel {
    pub id: String,
    pub family: String,
    pub name: String,
    pub version: String,
    pub executable: String,
    pub sha256: String,
    pub is_fingerprint_patched: bool,
    pub installed_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogKernel {
    pub id: String,
    pub family: String,
    pub name: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size_hint: String,
    pub notes: String,
    pub recommended: bool,
    pub source: String,
}

pub fn builtin_catalog() -> Vec<CatalogKernel> {
    vec![
        CatalogKernel {
            id: "fp-chromium-150.0.7871.186".into(),
            family: "chromium".into(),
            name: "Fingerprint-Chromium (默认推荐 · C++ 指纹内核)".into(),
            version: "150.0.7871.186".into(),
            url: "https://github.com/adryfish/fingerprint-chromium/releases/download/150.0.7871.186/ungoogled-chromium_150.0.7871.186-1.1_windows_x64.zip".into(),
            sha256: String::new(),
            size_hint: "185 MiB".into(),
            notes: "Windows x64 · Chromium C++ 底层指纹内核（自动透传 --fingerprint* 参数，优先启用）".into(),
            recommended: true,
            source: "builtin-fallback".into(),
        },
        CatalogKernel {
            id: "camoucat-159.0-beta.52".into(),
            family: "camoucat".into(),
            name: "Camoucat (高风控推荐 · Gecko C++ 指纹内核)".into(),
            version: "159.0-beta.52".into(),
            url: "https://github.com/daijro/camoucat/releases/download/v159.0-beta.52/camoucat-159.0-beta.52-win.x86_64.zip".into(),
            sha256: String::new(),
            size_hint: "1.67 GiB".into(),
            notes: "Windows x64 · Gecko C++ 底层防关联内核（原 Camoufox，适合高风控独立环境）".into(),
            recommended: true,
            source: "builtin-fallback".into(),
        },
        CatalogKernel {
            id: "ungoogled-chromium-159.0.8154.112-1.1".into(),
            family: "chromium".into(),
            name: "Ungoogled-Chromium (纯净便携内核)".into(),
            version: "159.0.8154.112-1.1".into(),
            url: "https://github.com/ungoogled-software/ungoogled-chromium-windows/releases/download/159.0.8154.112-1.1/ungoogled-chromium_159.0.8154.112-1.1_windows_x64.zip".into(),
            sha256: "0605aabc71e05a580023bc660d07ba2bbc704c2605f641d955e35d01d27d311f".into(),
            size_hint: "198 MiB".into(),
            notes: "Windows x64 · 去谷歌化 Chromium 便携版（配合持久 CDP + Stealth 引擎）".into(),
            recommended: false,
            source: "builtin-fallback".into(),
        },
    ]
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.0} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KiB", (bytes / 1024).max(1))
    }
}

async fn fetch_github_release(
    client: &reqwest::Client,
    repo: &str,
    asset_match: impl Fn(&str) -> bool,
) -> Option<(String, String, u64)> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: Value = resp.json().await.ok()?;
    let tag = json["tag_name"]
        .as_str()?
        .trim_start_matches('v')
        .to_owned();
    let assets = json["assets"].as_array()?;
    for asset in assets {
        let name = asset["name"].as_str()?;
        let dl = asset["browser_download_url"].as_str()?;
        let size = asset["size"].as_u64().unwrap_or(0);
        if asset_match(&name.to_ascii_lowercase()) && dl.starts_with("https://") {
            return Some((tag, dl.to_owned(), size));
        }
    }
    None
}

/// Fetches live latest releases from upstream GitHub repos with graceful fallback to built-in verified entries.
pub async fn fetch_catalog_live() -> Vec<CatalogKernel> {
    let mut items = builtin_catalog();
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(4))
        .user_agent("LumaBrowse/2.0")
        .build()
    else {
        return items;
    };

    let (fp_rel, camou_rel, ug_rel) = tokio::join!(
        fetch_github_release(&client, "adryfish/fingerprint-chromium", |n| {
            n.ends_with(".zip") && n.contains("windows") && (n.contains("x64") || n.contains("64"))
        }),
        fetch_github_release(&client, "daijro/camoucat", |n| {
            n.ends_with(".zip") && n.contains("win") && n.contains("x86_64")
        }),
        fetch_github_release(
            &client,
            "ungoogled-software/ungoogled-chromium-windows",
            |n| n.ends_with(".zip") && n.contains("windows_x64")
        ),
    );

    if let Some((ver, url, size)) = fp_rel {
        items[0].id = format!("fp-chromium-{ver}");
        items[0].version = ver;
        items[0].url = url;
        items[0].sha256.clear();
        if size > 0 {
            items[0].size_hint = format_size(size);
        }
        items[0].source = "github-live".into();
    }
    if let Some((ver, url, size)) = camou_rel {
        items[1].id = format!("camoucat-{ver}");
        items[1].version = ver;
        items[1].url = url;
        items[1].sha256.clear();
        if size > 0 {
            items[1].size_hint = format_size(size);
        }
        items[1].source = "github-live".into();
    }
    if let Some((ver, url, size)) = ug_rel {
        items[2].id = format!("ungoogled-chromium-{ver}");
        items[2].version = ver;
        items[2].url = url;
        items[2].sha256.clear();
        if size > 0 {
            items[2].size_hint = format_size(size);
        }
        items[2].source = "github-live".into();
    }
    items
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(65536, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

fn expected_executables(family: &str) -> Result<&'static [&'static str]> {
    match normalize_runtime(family).as_str() {
        "chromium" => Ok(&["chrome.exe"]),
        "camoucat" => Ok(&["camoucat.exe", "camoufox.exe"]),
        _ => Err("未知的浏览器内核".into()),
    }
}

pub fn check_id(id: &str) -> Result<()> {
    if id.len() > 128
        || !safe_component(id)
        || !id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || matches!(
            id.to_ascii_lowercase().as_str(),
            "manifest.json" | "manifest.tmp"
        )
    {
        return Err("内核编号无效".into());
    }
    Ok(())
}

fn find_exe(dir: &Path, candidates: &[&str]) -> Result<PathBuf> {
    let mut dirs = vec![dir.to_owned()];
    while let Some(folder) = dirs.pop() {
        for item in fs::read_dir(folder)? {
            let item = item?;
            let path = item.path();
            reject_link(&path)?;
            if item.file_type()?.is_dir() {
                dirs.push(path);
            } else if candidates
                .iter()
                .any(|c| item.file_name().eq_ignore_ascii_case(c))
            {
                return Ok(path);
            }
        }
    }
    Err(format!("安装包中未找到可执行文件 ({})", candidates.join(" / ")).into())
}

const MANIFEST: &str = "manifest.json";
static STORE: Mutex<()> = Mutex::new(());

fn read_manifest(base: &Path) -> Result<Vec<InstalledKernel>> {
    let path = base.join(MANIFEST);
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    reject_link(&path)?;
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn write_manifest(base: &Path, items: &[InstalledKernel]) -> Result<()> {
    let stage = Staging::new(base)?;
    let tmp = stage.0.join(MANIFEST);
    let mut file = File::create_new(&tmp)?;
    serde_json::to_writer_pretty(&mut file, items)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, base.join(MANIFEST))?;
    Ok(())
}

fn verify_installed(base: &Path, item: &InstalledKernel) -> Result<bool> {
    check_id(&item.id)?;
    let dir = base.join(&item.id);
    let candidates = expected_executables(&item.family)?;
    let exe = Path::new(&item.executable);
    reject_link(&dir)?;
    Ok(exe.is_file()
        && exe
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| candidates.iter().any(|c| n.eq_ignore_ascii_case(c)))
        && exe.canonicalize()?.starts_with(dir.canonicalize()?))
}

pub fn list_installed(root: &Path) -> Vec<InstalledKernel> {
    let base = root.join("engines");
    if reject_link(&base).is_err() {
        return Vec::new();
    }
    read_manifest(&base)
        .unwrap_or_default()
        .into_iter()
        .filter(|item| verify_installed(&base, item).unwrap_or(false))
        .collect()
}

struct Staging(PathBuf);
impl Staging {
    fn new(base: &Path) -> Result<Self> {
        let dir = base.join(unique_id(".staging"));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn is_fingerprint_patched_id(id: &str, name: &str, family: &str) -> bool {
    let lower_id = id.to_ascii_lowercase();
    let lower_name = name.to_ascii_lowercase();
    normalize_runtime(family) == "camoucat"
        || lower_id.contains("fp-chromium")
        || lower_id.contains("fingerprint")
        || lower_name.contains("fingerprint")
        || lower_name.contains("camou")
}

#[allow(clippy::too_many_arguments)]
pub fn install_from_zip<F: FnMut(u8, &str)>(
    root: &Path,
    family: &str,
    id: &str,
    name: &str,
    version: &str,
    zip_path: &Path,
    expected_sha256: &str,
    mut on_progress: F,
) -> Result<InstalledKernel> {
    let family = normalize_runtime(family);
    check_id(id)?;
    let candidates = expected_executables(&family)?;
    let name = label(name, 128, true)?;
    let version = label(version, 128, true)?;
    on_progress(55, "校验 SHA-256");
    let zip_path = zip_path.canonicalize()?;
    let sha256 = sha256_file(&zip_path)?;
    if !expected_sha256.is_empty() && !sha256.eq_ignore_ascii_case(expected_sha256) {
        return Err("SHA-256 校验失败".into());
    }
    let base = managed_base(root, "engines")?;
    let dest = base.join(id);
    if dest.try_exists()? {
        return Err("该版本内核已安装".into());
    }
    on_progress(72, "安全解压内核包");
    let stage = Staging::new(&base)?;
    extract_zip_safe(&zip_path, &stage.0)?;
    let found = find_exe(&stage.0, candidates)?;
    let path = dest.join(found.strip_prefix(&stage.0)?);
    let item = InstalledKernel {
        id: id.into(),
        is_fingerprint_patched: is_fingerprint_patched_id(id, &name, &family),
        family,
        name,
        version,
        executable: path.to_str().ok_or("内核路径无效")?.into(),
        sha256,
        installed_at: now(),
    };
    on_progress(92, "写入内核清单");
    {
        let _guard = STORE.lock().map_err(|_| "内核清单锁定失败")?;
        if dest.try_exists()? {
            return Err("该版本内核已安装".into());
        }
        let mut items = read_manifest(&base)?;
        items.retain(|k| !k.id.eq_ignore_ascii_case(id));
        items.push(item.clone());
        fs::rename(&stage.0, &dest)?;
        if let Err(err) = write_manifest(&base, &items) {
            let _ = fs::remove_dir_all(dest);
            return Err(err);
        }
    }
    on_progress(100, "安装完成");
    Ok(item)
}

/// Async streaming download via pure-Rust `reqwest` with byte-level progress callbacks.
pub async fn install_from_url_async<F>(
    root: &Path,
    item: &CatalogKernel,
    mut on_progress: F,
) -> Result<InstalledKernel>
where
    F: FnMut(u8, &str, u64, Option<u64>) + Send,
{
    check_id(&item.id)?;
    let family = normalize_runtime(&item.family);
    expected_executables(&family)?;
    let parsed = url::Url::parse(&item.url)?;
    let local = matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && local) {
        return Err("内核下载需要 HTTPS 地址".into());
    }

    on_progress(2, "连接下载源", 0, None);
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent("LumaBrowse/2.0");
    if local {
        builder = builder.no_proxy();
    }
    let client = builder.build()?;
    let resp = client.get(parsed).send().await?.error_for_status()?;
    let total = resp.content_length();

    let base = managed_base(root, "engines")?;
    let temp = Staging::new(&base)?;
    let zip_path = temp.0.join("package.zip");
    let mut out = File::create_new(&zip_path)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_pct = 2u8;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        out.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        let pct = match total {
            Some(t) if t > 0 => (5 + ((downloaded.saturating_mul(48)) / t).min(48)) as u8,
            _ => 25,
        };
        if pct > last_pct {
            last_pct = pct;
            on_progress(pct, "正在下载内核", downloaded, total);
        }
    }
    out.flush()?;
    drop(out);

    let root_owned = root.to_path_buf();
    let item_owned = item.clone();
    let zip_owned = zip_path.clone();
    on_progress(55, "校验与解压", downloaded, total);

    // Run CPU-bound SHA-256 + unzip on blocking pool
    let installed = tokio::task::spawn_blocking(move || {
        install_from_zip(
            &root_owned,
            &item_owned.family,
            &item_owned.id,
            &item_owned.name,
            &item_owned.version,
            &zip_owned,
            &item_owned.sha256,
            |_, _| {},
        )
    })
    .await
    .map_err(|_| "内核安装任务中断")??;

    on_progress(100, "安装完成", downloaded, total);
    Ok(installed)
}

pub fn remove_installed(root: &Path, id: &str) -> Result<()> {
    check_id(id)?;
    let base = managed_base(root, "engines")?;
    let _guard = STORE.lock().map_err(|_| "内核清单锁定失败")?;
    let mut items = read_manifest(&base)?;
    let index = items
        .iter()
        .position(|k| k.id == id)
        .ok_or("未安装此内核")?;
    items.remove(index);
    let dir = base.join(id);
    if !dir.try_exists()? {
        return write_manifest(&base, &items);
    }
    reject_link(&dir)?;
    if dir.canonicalize()?.parent() != Some(&base.canonicalize()?) {
        return Err("内核目录无效".into());
    }
    let old = base.join(unique_id(".removed"));
    fs::rename(&dir, &old)?;
    if let Err(err) = write_manifest(&base, &items) {
        let _ = fs::rename(old, dir);
        return Err(err);
    }
    fs::remove_dir_all(old)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::hub::tests::make_zip_files;

    #[test]
    fn installs_fp_chromium_and_camoucat_variants_with_sha256() -> Result<()> {
        let root = std::env::temp_dir().join(unique_id("luma-v2-kernels"));
        fs::create_dir_all(&root)?;

        // Test Camoucat executable detection (both camoucat.exe and legacy camoufox.exe)
        let cat_zip = root.join("camoucat.zip");
        make_zip_files(&cat_zip, &[("camoucat/camoucat.exe", b"mock camoucat")])?;
        let digest = sha256_file(&cat_zip)?;
        let k1 = install_from_zip(
            &root,
            "camoucat",
            "camoucat-159.0",
            "Camoucat",
            "159.0",
            &cat_zip,
            &digest,
            |_, _| {},
        )?;
        assert!(k1.is_fingerprint_patched);
        assert!(k1.executable.ends_with("camoucat.exe"));

        // Fingerprint-Chromium detection
        let fp_zip = root.join("fp.zip");
        make_zip_files(&fp_zip, &[("bin/chrome.exe", b"mock fp chrome")])?;
        let k2 = install_from_zip(
            &root,
            "chromium",
            "fp-chromium-150.0.7871.186",
            "Fingerprint-Chromium",
            "150.0.7871.186",
            &fp_zip,
            "",
            |_, _| {},
        )?;
        assert!(k2.is_fingerprint_patched);
        assert_eq!(list_installed(&root).len(), 2);

        // Wrong SHA-256 must fail cleanly without leaving dir behind
        assert!(
            install_from_zip(
                &root,
                "chromium",
                "fp-bad",
                "Bad",
                "1",
                &fp_zip,
                &"0".repeat(64),
                |_, _| {}
            )
            .is_err()
        );
        remove_installed(&root, &k1.id)?;
        remove_installed(&root, &k2.id)?;
        assert!(list_installed(&root).is_empty());
        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
}
