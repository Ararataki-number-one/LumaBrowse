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
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub percent: u8,
    pub stage: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: u64,
    pub eta_seconds: Option<u64>,
}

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
    #[serde(default)]
    pub disk_size_bytes: u64,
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
            id: "fp-chromium-148.0.7778.215".into(),
            family: "chromium".into(),
            name: "Fingerprint-Chromium (默认推荐 · C++ 稳定指纹内核)".into(),
            version: "148.0.7778.215".into(),
            url: "https://github.com/adryfish/fingerprint-chromium/releases/download/148.0.7778.215/ungoogled-chromium_148.0.7778.215-1.1_windows_x64.zip".into(),
            sha256: "9ef3f471b7a6641b4224532522b29141ce3746e27d55788d88e2fd951f362579".into(),
            size_hint: "181 MiB".into(),
            notes: "Windows x64 · Chromium 148 C++ 底层全量指纹核（Canvas/WebGL/Audio/Fonts/Rects 全稳零崩溃，自动跳过 150.0.7871.186 上游回归版）".into(),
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

fn read_windows_system_proxy() -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::w;
    let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let mut enabled: u32 = 0;
    let mut enabled_len: u32 = size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyEnable"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut enabled as *mut u32).cast()),
            Some(&mut enabled_len),
        )
    };
    if rc.is_err() || enabled == 0 {
        return None;
    }
    let mut buf = [0u16; 512];
    let mut buf_bytes: u32 = (buf.len() * 2) as u32;
    let rc2 = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyServer"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut buf_bytes),
        )
    };
    if rc2.is_err() || buf_bytes < 2 {
        return None;
    }
    let slice = &buf[..(buf_bytes as usize / 2).saturating_sub(1)];
    let raw = String::from_utf16_lossy(slice).trim().to_owned();
    if raw.is_empty() {
        return None;
    }
    // Handle both "127.0.0.1:7897" and "http=127.0.0.1:7897;https=127.0.0.1:7897"
    let chosen = if raw.contains('=') {
        raw.split(';')
            .find_map(|part| {
                let (k, v) = part.split_once('=')?;
                (k.eq_ignore_ascii_case("https") || k.eq_ignore_ascii_case("http"))
                    .then(|| v.trim().to_owned())
            })
            .unwrap_or(raw)
    } else {
        raw
    };
    if chosen.contains("://") {
        Some(chosen)
    } else {
        Some(format!("http://{chosen}"))
    }
}

fn build_http_client(timeout_secs: u64, connect_secs: u64, local: bool) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(connect_secs))
        .user_agent("LumaBrowse/2.1");
    if timeout_secs > 0 {
        builder = builder.timeout(Duration::from_secs(timeout_secs));
    }
    if local {
        builder = builder.no_proxy();
    } else if std::env::var_os("HTTPS_PROXY").is_none()
        && std::env::var_os("HTTP_PROXY").is_none()
        && let Some(sys_proxy) = read_windows_system_proxy()
        && let Ok(proxy) = reqwest::Proxy::all(&sys_proxy)
    {
        builder = builder.proxy(proxy);
    }
    Ok(builder.build()?)
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

async fn fetch_github_release(
    client: &reqwest::Client,
    repo: &str,
    skip_tags: &[&str],
    asset_match: impl Fn(&str) -> bool,
) -> Option<(String, String, u64, String)> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=8");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let releases: Vec<Value> = resp.json().await.ok()?;
    for json in releases {
        if json["draft"].as_bool() == Some(true) {
            continue;
        }
        let Some(tag_raw) = json["tag_name"].as_str() else {
            continue;
        };
        let tag = tag_raw.trim_start_matches('v').to_owned();
        if skip_tags.iter().any(|s| *s == tag) {
            continue;
        }
        let Some(assets) = json["assets"].as_array() else {
            continue;
        };
        for asset in assets {
            let Some(name) = asset["name"].as_str() else {
                continue;
            };
            let Some(dl) = asset["browser_download_url"].as_str() else {
                continue;
            };
            let size = asset["size"].as_u64().unwrap_or(0);
            let sha256 = asset["digest"]
                .as_str()
                .and_then(|s| s.strip_prefix("sha256:"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if asset_match(&name.to_ascii_lowercase()) && dl.starts_with("https://") {
                return Some((tag, dl.to_owned(), size, sha256));
            }
        }
    }
    None
}

/// Fetches live latest releases from upstream GitHub repos with graceful fallback to built-in verified entries.
pub async fn fetch_catalog_live() -> Vec<CatalogKernel> {
    let mut items = builtin_catalog();
    let Ok(client) = build_http_client(12, 6, false) else {
        return items;
    };

    // Skip upstream `150.0.7871.186` which has a known Canvas getImageData/readPixels renderer crash regression.
    const FP_SKIP: &[&str] = &["150.0.7871.186"];

    let (fp_rel, camou_rel, ug_rel) = tokio::join!(
        fetch_github_release(&client, "adryfish/fingerprint-chromium", FP_SKIP, |n| {
            n.ends_with(".zip") && n.contains("windows") && (n.contains("x64") || n.contains("64"))
        }),
        fetch_github_release(&client, "daijro/camoucat", &[], |n| {
            n.ends_with(".zip") && n.contains("win") && n.contains("x86_64")
        }),
        fetch_github_release(
            &client,
            "ungoogled-software/ungoogled-chromium-windows",
            &[],
            |n| n.ends_with(".zip") && n.contains("windows_x64")
        ),
    );

    if let Some((ver, url, size, sha)) = fp_rel {
        items[0].id = format!("fp-chromium-{ver}");
        items[0].version = ver;
        items[0].url = url;
        if !sha.is_empty() {
            items[0].sha256 = sha;
        }
        if size > 0 {
            items[0].size_hint = format_size(size);
        }
        items[0].source = "github-live".into();
    }
    if let Some((ver, url, size, sha)) = camou_rel {
        items[1].id = format!("camoucat-{ver}");
        items[1].version = ver;
        items[1].url = url;
        if !sha.is_empty() {
            items[1].sha256 = sha;
        }
        if size > 0 {
            items[1].size_hint = format_size(size);
        }
        items[1].source = "github-live".into();
    }
    if let Some((ver, url, size, sha)) = ug_rel {
        items[2].id = format!("ungoogled-chromium-{ver}");
        items[2].version = ver;
        items[2].url = url;
        if !sha.is_empty() {
            items[2].sha256 = sha;
        }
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
        .map(|mut item| {
            if item.disk_size_bytes == 0 {
                item.disk_size_bytes = dir_size_bytes(&base.join(&item.id));
            }
            item
        })
        .collect()
}

/// Lists kernels from `root` plus any shared managed pool (`LUMA_KERNELS_DIR` or `%LOCALAPPDATA%\LumaBrowse-v2`)
/// so isolated test/profile workspaces can reuse the installed Fingerprint-Chromium without re-downloading 185 MiB.
pub fn list_installed_with_shared(root: &Path) -> Vec<InstalledKernel> {
    let mut items = list_installed(root);
    let mut extra_roots = Vec::new();
    if let Some(custom) = std::env::var_os("LUMA_KERNELS_DIR").filter(|v| !v.is_empty()) {
        extra_roots.push(PathBuf::from(custom));
    } else if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        extra_roots.push(PathBuf::from(local).join("LumaBrowse-v2"));
    }
    let root_canon = root.canonicalize().ok();
    for extra in extra_roots {
        if root_canon.is_some() && extra.canonicalize().ok() == root_canon {
            continue;
        }
        for k in list_installed(&extra) {
            if !items.iter().any(|existing| existing.id == k.id) {
                items.push(k);
            }
        }
    }
    items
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
    let disk_size_bytes = dir_size_bytes(&stage.0);
    let item = InstalledKernel {
        id: id.into(),
        is_fingerprint_patched: is_fingerprint_patched_id(id, &name, &family),
        family,
        name,
        version,
        executable: path.to_str().ok_or("内核路径无效")?.into(),
        sha256,
        installed_at: now(),
        disk_size_bytes,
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

/// Async streaming download via pure-Rust `reqwest` with real-time speed/ETA and instant cancellation.
pub async fn install_from_url_async<F>(
    root: &Path,
    item: &CatalogKernel,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<InstalledKernel>
where
    F: FnMut(DownloadProgress) + Send,
{
    check_id(&item.id)?;
    let family = normalize_runtime(&item.family);
    expected_executables(&family)?;
    let parsed = url::Url::parse(&item.url)?;
    let local = matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && local) {
        return Err("内核下载需要 HTTPS 地址".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err("下载已取消".into());
    }

    on_progress(DownloadProgress {
        percent: 2,
        stage: "连接下载源",
        downloaded_bytes: 0,
        total_bytes: None,
        speed_bytes_per_sec: 0,
        eta_seconds: None,
    });
    let client = build_http_client(0, 20, local)?;
    let resp = tokio::select! {
        r = client.get(parsed).send() => r?.error_for_status()?,
        _ = wait_cancelled(&cancel) => return Err("下载已取消".into()),
    };
    let total = resp.content_length();

    let base = managed_base(root, "engines")?;
    let temp = Staging::new(&base)?;
    let part_path = temp.0.join("package.zip.part");
    let zip_path = temp.0.join("package.zip");
    let mut out = File::create_new(&part_path)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_pct = 2u8;
    let started = Instant::now();
    let mut last_emit = Instant::now();

    loop {
        let next_chunk = tokio::select! {
            c = stream.next() => c,
            _ = wait_cancelled(&cancel) => {
                drop(out);
                let _ = fs::remove_file(&part_path);
                return Err("下载已取消".into());
            }
        };
        let Some(chunk) = next_chunk else {
            break;
        };
        if cancel.load(Ordering::Acquire) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err("下载已取消".into());
        }
        let bytes = chunk?;
        out.write_all(&bytes)?;
        downloaded += bytes.len() as u64;

        let pct = match total {
            Some(t) if t > 0 => (5 + ((downloaded.saturating_mul(48)) / t).min(48)) as u8,
            _ => 25,
        };
        if pct > last_pct || last_emit.elapsed() >= Duration::from_millis(220) {
            last_pct = last_pct.max(pct);
            last_emit = Instant::now();
            let elapsed_secs = started.elapsed().as_secs_f64().max(0.05);
            let speed = (downloaded as f64 / elapsed_secs) as u64;
            let eta = total.and_then(|t| t.saturating_sub(downloaded).checked_div(speed));
            on_progress(DownloadProgress {
                percent: last_pct,
                stage: "正在下载内核",
                downloaded_bytes: downloaded,
                total_bytes: total,
                speed_bytes_per_sec: speed,
                eta_seconds: eta,
            });
        }
    }
    out.flush()?;
    drop(out);
    if cancel.load(Ordering::Acquire) {
        let _ = fs::remove_file(&part_path);
        return Err("下载已取消".into());
    }
    fs::rename(&part_path, &zip_path)?;

    let root_owned = root.to_path_buf();
    let item_owned = item.clone();
    let zip_owned = zip_path.clone();
    on_progress(DownloadProgress {
        percent: 55,
        stage: "校验与解压",
        downloaded_bytes: downloaded,
        total_bytes: total,
        speed_bytes_per_sec: 0,
        eta_seconds: None,
    });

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

    // `temp` Staging drops here, removing package.zip immediately
    on_progress(DownloadProgress {
        percent: 100,
        stage: "安装完成",
        downloaded_bytes: downloaded,
        total_bytes: total,
        speed_bytes_per_sec: 0,
        eta_seconds: Some(0),
    });
    Ok(installed)
}

async fn wait_cancelled(flag: &AtomicBool) {
    while !flag.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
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

    #[tokio::test]
    async fn cancels_streaming_download_and_cleans_part_files() -> Result<()> {
        use tokio::io::AsyncWriteExt;
        use tokio::net::TcpListener;

        let root = std::env::temp_dir().join(unique_id("luma-v2-dl-cancel"));
        fs::create_dir_all(&root)?;

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let srv = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 512];
                let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req_buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    10 * 1024 * 1024
                );
                let _ = sock.write_all(header.as_bytes()).await;
                let chunk = vec![0x42u8; 32 * 1024];
                for _ in 0..40 {
                    if sock.write_all(&chunk).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
            }
        });

        let item = CatalogKernel {
            id: "fp-chromium-cancel-test".into(),
            family: "chromium".into(),
            name: "Cancel Test".into(),
            version: "148.0".into(),
            url: format!("http://127.0.0.1:{port}/slow.zip"),
            sha256: String::new(),
            size_hint: "10 MiB".into(),
            notes: String::new(),
            recommended: false,
            source: "test".into(),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_trigger = cancel.clone();
        let saw_progress = Arc::new(AtomicBool::new(false));
        let saw_progress_cb = saw_progress.clone();
        let res = install_from_url_async(&root, &item, cancel, move |prog| {
            if prog.downloaded_bytes > 0 {
                saw_progress_cb.store(true, Ordering::Release);
                cancel_trigger.store(true, Ordering::Release);
            }
        })
        .await;
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("取消"));
        assert!(saw_progress.load(Ordering::Acquire));

        // Verify zero staging/.part remnants left inside engines/
        let engines_dir = root.join("engines");
        let leftovers: Vec<_> = fs::read_dir(&engines_dir)?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".staging"))
            .collect();
        assert!(leftovers.is_empty(), "leftover staging dirs: {leftovers:?}");
        srv.abort();
        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
}
