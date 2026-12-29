//! Stream direct HTTP responses with scoped cookies, redirects and range resumption.

use super::queue::{format_eta, format_speed, update_transfer_state};
use crate::core::{context::AppState, model::now, vault::Result};
use crate::network::address::valid;
use crate::plugins::{
    build_cookie_header_for_url,
    cloud_drive::{filename_from_content_disposition, filename_from_url, sanitize_filename},
    registry::TransferRecord,
    start_profile_proxy_bridge,
};
use futures_util::StreamExt;
use std::{
    fs::{self, OpenOptions},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

fn unique_output_path(dir: &Path, clean_name: &str) -> PathBuf {
    let candidate = dir.join(clean_name);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(clean_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = Path::new(clean_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for idx in 1..=999 {
        let numbered = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let p = dir.join(numbered);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{stem}-{}.{ext}", now()))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_direct_download<F>(
    state: &AppState,
    id: &str,
    url: &str,
    profile_id: u32,
    save_dir: &Path,
    custom_name: &str,
    referer: &str,
    user_agent: &str,
    cancel: Arc<AtomicBool>,
    mut on_emit: F,
) -> Result<(PathBuf, u64)>
where
    F: FnMut(&TransferRecord),
{
    if let Some(rec) = update_transfer_state(state, id, true, |r| {
        r.status = "running".into();
        r.error.clear();
    }) {
        on_emit(&rec);
    }

    let (bridge, _) = start_profile_proxy_bridge(state, profile_id)?;
    let proxy = reqwest::Proxy::all(bridge.local_url())?;
    let ua = if user_agent.trim().is_empty() {
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36"
    } else {
        user_agent.trim()
    };

    // Disable automatic redirects so we recompute host-scoped Cookie header on every redirect hop
    // (zero cookie leak to unrelated CDN/redirect domains!).
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .user_agent(ua)
        .build()?;

    let initial_name = if !custom_name.is_empty() {
        sanitize_filename(custom_name)
    } else {
        filename_from_url(url)
    };
    let initial_part_path = save_dir.join(format!("{initial_name}.luma.part"));
    let existing_offset = fs::metadata(&initial_part_path)
        .map(|m| m.len())
        .unwrap_or(0);

    // Follow up to 5 redirects with strict per-host Cookie scoping
    let mut current_url = url.to_owned();
    let mut response = None;
    for _hop in 0..=5 {
        if cancel.load(Ordering::Acquire) {
            let _ = fs::remove_file(&initial_part_path);
            return Err("CANCELLED".into());
        }
        let mut req = client.get(&current_url);
        if let Some(ck) = build_cookie_header_for_url(state, profile_id, &current_url) {
            req = req.header(reqwest::header::COOKIE, ck);
        }
        if !referer.is_empty() {
            req = req.header(reqwest::header::REFERER, referer);
        }
        if existing_offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={existing_offset}-"));
        }
        let resp = req.send().await?;
        let status = resp.status();
        if status.is_redirection() {
            let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Err(format!("重定向响应缺少 Location（HTTP {}）", status.as_u16()).into());
            };
            let base = Url::parse(&current_url)?;
            let next = base.join(loc)?;
            let next_str = next.as_str();
            if !valid(next_str) {
                return Err("重定向目标地址不受支持".into());
            }
            current_url = next_str.to_owned();
            continue;
        }
        response = Some(resp);
        break;
    }

    let resp = response.ok_or("直链重定向次数过多（超过 5 次）")?;
    let status = resp.status();
    if status.as_u16() == 416 && existing_offset > 0 {
        // Already downloaded completely or mismatched range; restart cleanly
        let _ = fs::remove_file(&initial_part_path);
        return Err("服务器返回 416 Range Not Satisfiable，已清理临时分片，请点击重试".into());
    }
    if !status.is_success() {
        return Err(format!("直链下载失败：HTTP {}", status.as_u16()).into());
    }

    let resolved_name = if !custom_name.is_empty() {
        sanitize_filename(custom_name)
    } else {
        resp.headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(filename_from_content_disposition)
            .unwrap_or_else(|| filename_from_url(resp.url().as_str()))
    };

    let part_path = save_dir.join(format!("{resolved_name}.luma.part"));
    if part_path != initial_part_path && initial_part_path.is_file() && existing_offset > 0 {
        let _ = fs::rename(&initial_part_path, &part_path);
    }

    let is_resumed = status.as_u16() == 206 && existing_offset > 0;
    let total_bytes = if is_resumed {
        resp.headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.rsplit_once('/'))
            .and_then(|(_, tot)| tot.trim().parse::<u64>().ok())
            .or_else(|| {
                resp.content_length()
                    .map(|rem| rem.saturating_add(existing_offset))
            })
    } else {
        resp.content_length()
    };

    let mut file = if is_resumed {
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&part_path)?;
        f.seek(SeekFrom::End(0))?;
        f
    } else {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part_path)?
    };

    let mut downloaded = if is_resumed { existing_offset } else { 0u64 };
    let mut session_bytes = 0u64;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    if let Some(rec) = update_transfer_state(state, id, false, |r| {
        if r.title.is_empty() || r.title == "download.bin" {
            r.title = resolved_name.clone();
        }
        r.file_name = resolved_name.clone();
        r.total_bytes = total_bytes;
        r.downloaded_bytes = downloaded;
        if let Some(tot) = total_bytes
            && tot > 0
        {
            r.percent = ((downloaded as f64 / tot as f64) * 100.0).min(99.9) as f32;
        }
    }) {
        on_emit(&rec);
    }

    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        if cancel.load(Ordering::Acquire) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            drop(bridge);
            return Err("CANCELLED".into());
        }
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                drop(bridge);
                return Err(format!("下载数据流中断：{e}").into());
            }
        };
        file.write_all(&chunk)?;
        let n = chunk.len() as u64;
        downloaded = downloaded.saturating_add(n);
        session_bytes = session_bytes.saturating_add(n);

        if last_emit.elapsed() >= Duration::from_millis(160) {
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let bps = (session_bytes as f64 / elapsed) as u64;
            let pct = total_bytes
                .filter(|&t| t > 0)
                .map(|t| ((downloaded as f64 / t as f64) * 100.0).min(99.9) as f32)
                .unwrap_or(0.0);
            let eta_text = total_bytes
                .filter(|&t| t > downloaded && bps > 0)
                .map(|t| format_eta((t - downloaded) / bps))
                .unwrap_or_default();
            let speed_text = format_speed(bps);
            if let Some(rec) = update_transfer_state(state, id, false, |r| {
                r.downloaded_bytes = downloaded;
                r.total_bytes = total_bytes;
                r.percent = pct;
                r.speed_bytes_per_sec = bps;
                r.speed_text = speed_text;
                r.eta_text = eta_text;
            }) {
                on_emit(&rec);
            }
            last_emit = Instant::now();
        }
    }

    if cancel.load(Ordering::Acquire) {
        drop(file);
        let _ = fs::remove_file(&part_path);
        drop(bridge);
        return Err("CANCELLED".into());
    }

    file.sync_all()?;
    drop(file);
    drop(bridge);

    let final_path = unique_output_path(save_dir, &resolved_name);
    fs::rename(&part_path, &final_path)?;
    Ok((final_path, downloaded))
}
