//! Stream direct HTTP responses with scoped cookies, redirects and range resumption.

use super::queue::{format_eta, format_speed, update_transfer_state};
use super::resume::{Partial, expected_length};
use crate::core::{context::AppState, vault::Result};
use crate::network::address::valid;
use crate::plugins::transfer_control::cancelled;
use crate::plugins::{
    build_cookie_header_for_url,
    cloud_drive::{filename_from_content_disposition, filename_from_url, sanitize_filename},
    registry::TransferRecord,
    start_profile_proxy_bridge,
};
use futures_util::StreamExt;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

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

    let partial = Partial::new(save_dir, id, profile_id, url);
    let offset = partial.offset()?;
    let existing_offset = if partial.can_resume(offset)? {
        offset
    } else {
        0
    };

    // Follow up to 5 redirects with strict per-host Cookie scoping
    let mut current_url = url.to_owned();
    let mut response = None;
    for _hop in 0..=5 {
        if cancel.load(Ordering::Acquire) {
            partial.discard();
            return Err("CANCELLED".into());
        }
        let mut req = client
            .get(&current_url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity");
        if let Some(ck) = build_cookie_header_for_url(state, profile_id, &current_url) {
            req = req.header(reqwest::header::COOKIE, ck);
        }
        if !referer.is_empty() {
            req = req.header(reqwest::header::REFERER, referer);
        }
        if existing_offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={existing_offset}-"));
        }
        let resp = tokio::select! {
            biased;
            _ = cancelled(&cancel) => { partial.discard(); return Err("CANCELLED".into()); }
            response = tokio::time::timeout(Duration::from_secs(45),req.send()) =>
                response.map_err(|_|"等待下载响应超时")?.map_err(|e| e.without_url())?,
        };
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
        partial.discard();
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

    let is_resumed = status.as_u16() == 206;
    let total_bytes = expected_length(
        status.as_u16(),
        resp.headers(),
        existing_offset,
        resp.content_length(),
    )?;
    let mut file = partial.open(
        resp.headers(),
        resp.url().as_str(),
        total_bytes,
        existing_offset,
        is_resumed,
    )?;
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
    loop {
        let next = tokio::select! {
            biased;
            _ = cancelled(&cancel) => {
                drop(file);
                partial.discard();
                return Err("CANCELLED".into());
            }
            chunk=tokio::time::timeout(Duration::from_secs(45),stream.next()) => chunk.map_err(|_|"下载数据流长时间无响应")?,
        };
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|e| format!("下载数据流中断：{}", e.without_url()))?;
        let n = chunk.len() as u64;
        downloaded = downloaded.checked_add(n).ok_or("下载文件长度无效")?;
        if total_bytes.is_some_and(|total| downloaded > total) {
            drop(file);
            partial.discard();
            return Err("下载内容超过声明长度".into());
        }
        file.write_all(&chunk)?;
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
        partial.discard();
        drop(bridge);
        return Err("CANCELLED".into());
    }

    if total_bytes.is_some_and(|len| len != downloaded) {
        return Err("下载内容不完整，已保留独立分片".into());
    }
    file.sync_all()?;
    drop(file);
    drop(bridge);

    if cancel.load(Ordering::Acquire) {
        partial.discard();
        return Err("CANCELLED".into());
    }
    let final_path = crate::sync::blob::publish_part(&partial.path, save_dir, &resolved_name)?;
    partial.clear_validator();
    Ok((final_path, downloaded))
}
