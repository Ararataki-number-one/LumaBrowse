use super::types::CatalogKernel;
pub(super) use crate::core::validation::registry_text;
use crate::core::vault::Result;
use serde_json::Value;
use std::fs;

use std::path::Path;
use std::time::Duration;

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
        CatalogKernel {
            id: "servo-0.9.0".into(),
            family: "servo".into(),
            name: "Servo (Rust 原生并行渲染 + 46 项指纹内核)".into(),
            version: "0.9.0".into(),
            url: "https://github.com/servo/servo/releases/download/v0.9.0/servo-x86_64-windows-msvc.zip".into(),
            sha256: "138a9150ede0c7a0fd14c0fb2ba51742c02939d1a14600763a4fe58046722c57".into(),
            size_hint: "99 MiB".into(),
            notes: "Windows x64 · Linux Foundation 100% Rust 并行排版与 WebRender GPU 内核（已打通 46 项指纹 --userscripts 注入、原生 prefs.json 区域/地理/WebRTC/代理桥、无头模式、定时更新与受损自检维修）".into(),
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
    // SAFETY: RegGetValueW is restricted to a DWORD and receives an aligned
    // u32 together with its size in bytes and two terminated wide strings.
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
    if rc.is_err() || enabled_len != size_of::<u32>() as u32 || enabled == 0 {
        return None;
    }
    let mut buf = [0u16; 512];
    let mut buf_bytes: u32 = (buf.len() * 2) as u32;
    // SAFETY: The buffer remains live, the input size is in bytes and the
    // returned UTF-16 length is checked before slicing off the terminator.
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
    if rc2.is_err() {
        return None;
    }
    let raw = registry_text(&buf, buf_bytes)?.trim().to_owned();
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

pub(super) fn build_http_client(
    timeout_secs: u64,
    connect_secs: u64,
    local: bool,
) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(connect_secs))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            let target = attempt.url();
            let loopback = matches!(target.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
            if attempt.previous().len() > 5
                || !target.username().is_empty()
                || target.password().is_some()
                || loopback != local
                || !(target.scheme() == "https" || (local && target.scheme() == "http"))
            {
                return attempt.error("内核重定向地址无效");
            }
            attempt.follow()
        }))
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

pub(super) fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        if crate::extensions::hub::reject_link(&cur).is_err() {
            continue;
        }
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
    let mut resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    const MAX_CATALOG: usize = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > MAX_CATALOG {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let releases: Vec<Value> = serde_json::from_slice(&bytes).ok()?;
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
            if asset_match(&name.to_ascii_lowercase())
                && dl.starts_with("https://")
                && sha256.len() == 64
                && sha256.bytes().all(|b| b.is_ascii_hexdigit())
            {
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

    let (fp_rel, camou_rel, ug_rel, servo_rel) = tokio::join!(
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
        fetch_github_release(&client, "servo/servo", &[], |n| {
            n.ends_with(".zip")
                && n.contains("windows")
                && (n.contains("x86_64") || n.contains("x64"))
        }),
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
    if let Some((ver, url, size, sha)) = servo_rel {
        let same_ver = items[3].version == ver;
        items[3].id = format!("servo-{ver}");
        items[3].version = ver;
        items[3].url = url;
        if !sha.is_empty() {
            items[3].sha256 = sha;
        } else if !same_ver {
            items[3].sha256.clear();
        }
        if size > 0 {
            items[3].size_hint = format_size(size);
        }
        items[3].source = "github-live".into();
    }
    items
}
