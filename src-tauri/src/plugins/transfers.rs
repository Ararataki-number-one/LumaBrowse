//! Unified Transfer Queue shared by Video Downloader (`source: "video"`) and
//! Cloud Drive / Direct HTTP Downloader (`source: "cloud"`).
//! 100% pure-Rust MIT streaming downloader with per-profile ProxyBridge isolation,
//! per-host Cookie scoping across redirects, HTTP Range resume, cancellation, and atomic persistence.
use crate::browser::win32_layout;
use crate::core::RecoverLock;
use crate::core::{model::now, state::AppState, vault::Result};
use crate::network::address::valid;
use crate::plugins::{
    build_cookie_header_for_url,
    cloud_drive::{filename_from_content_disposition, filename_from_url, sanitize_filename},
    media_engine::{self, MediaDownloadInput},
    registry::TransferRecord,
    start_profile_proxy_bridge,
};
use crate::sync::SyncEventEmitter;
use futures_util::StreamExt;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    future::Future,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

static TRANSFER_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectDownloadInput {
    pub url: String,
    pub title: Option<String>,
    pub file_name: Option<String>,
    pub profile_id: u32,
    #[serde(default)]
    pub sync_uuid: Option<String>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub save_dir: Option<String>,
}

struct TransferControl {
    cancel: Arc<AtomicBool>,
    child_pid: Arc<AtomicU32>,
}

#[derive(Default)]
pub struct TransferManager {
    active: Mutex<HashMap<String, TransferControl>>,
}

impl TransferManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn register_control(&self, id: &str) -> (Arc<AtomicBool>, Arc<AtomicU32>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let child_pid = Arc::new(AtomicU32::new(0));
        self.active.lock().or_recover().insert(
            id.to_owned(),
            TransferControl {
                cancel: cancel.clone(),
                child_pid: child_pid.clone(),
            },
        );
        (cancel, child_pid)
    }

    fn unregister_control(&self, id: &str) {
        self.active.lock().or_recover().remove(id);
    }

    pub fn cancel_control(&self, id: &str) -> bool {
        let guard = self.active.lock().or_recover();
        if let Some(ctrl) = guard.get(id) {
            ctrl.cancel.store(true, Ordering::Release);
            let pid = ctrl.child_pid.load(Ordering::Acquire);
            if pid > 0 {
                media_engine::kill_process_tree(pid);
            }
            return true;
        }
        false
    }

    pub fn cancel_all(&self) {
        let guard = self.active.lock().or_recover();
        for ctrl in guard.values() {
            ctrl.cancel.store(true, Ordering::Release);
            let pid = ctrl.child_pid.load(Ordering::Acquire);
            if pid > 0 {
                media_engine::kill_process_tree(pid);
            }
        }
    }
}

pub fn format_speed(bps: u64) -> String {
    if bps == 0 {
        return String::new();
    }
    if bps >= 1024 * 1024 {
        format!("{:.2} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{:.1} KB/s", bps as f64 / 1024.0)
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_eta(secs: u64) -> String {
    if secs >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            secs / 3600,
            (secs % 3600) / 60,
            secs % 60
        )
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

pub fn next_transfer_id(prefix: &str) -> String {
    let seq = TRANSFER_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now())
}

fn spawn_transfer_task<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(fut);
    } else {
        let _ = std::thread::Builder::new()
            .name("luma-transfer-rt".into())
            .spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(fut);
                }
            });
    }
}

fn resolve_save_dir(state: &AppState, override_dir: Option<&str>) -> Result<PathBuf> {
    let raw = override_dir.map(str::trim).filter(|s| !s.is_empty());
    let dir = match raw {
        Some(p) => {
            if p.chars().any(char::is_control) {
                return Err("保存目录路径包含非法控制字符".into());
            }
            PathBuf::from(p)
        }
        None => state
            .workbench
            .read()
            .or_recover()
            .effective_download_dir(&state.data_dir),
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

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

fn emit_transfer(emitter: Option<&SyncEventEmitter>, rec: &TransferRecord) {
    if let Some(emit) = emitter
        && let Ok(val) = serde_json::to_value(rec)
    {
        emit("workbench-transfer-updated", val);
    }
}

fn upsert_and_emit(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    rec: TransferRecord,
    persist: bool,
) -> TransferRecord {
    {
        let mut wb = state.workbench.write().or_recover();
        wb.push_transfer_history(rec.clone());
    }
    if persist {
        let _ = state.persist_workbench();
    }
    emit_transfer(emitter, &rec);
    rec
}

fn update_transfer_state<F>(
    state: &AppState,
    id: &str,
    persist: bool,
    f: F,
) -> Option<TransferRecord>
where
    F: FnOnce(&mut TransferRecord),
{
    let updated = {
        let mut wb = state.workbench.write().or_recover();
        let rec = wb.transfer_history.iter_mut().find(|t| t.id == id)?;
        f(rec);
        rec.updated_at = now();
        rec.clone()
    };
    if persist {
        let _ = state.persist_workbench();
    }
    Some(updated)
}

fn update_transfer_in_place<F>(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: &str,
    persist: bool,
    f: F,
) -> Option<TransferRecord>
where
    F: FnOnce(&mut TransferRecord),
{
    let updated = update_transfer_state(state, id, persist, f)?;
    emit_transfer(emitter, &updated);
    if !updated.url.starts_with("iroh-blob://")
        && let Ok(peer) = updated.submitted_by.parse::<iroh::EndpointId>()
    {
        let events = state.sync.events.clone();
        if updated.status == "completed" {
            let store = state.sync.blob_tickets();
            let rec = updated.clone();
            spawn_transfer_task(async move {
                if let Ok(Ok(t)) = tokio::task::spawn_blocking(move || {
                    store.mint_ticket(&peer.to_string(), std::path::Path::new(&rec.output_path))
                })
                .await
                {
                    events.publish(Some(peer),"transfer","download_completed",serde_json::json!({
                        "taskId":rec.id,"title":crate::sync::rpc::public_label(&rec.title),
                        "fileName":t.file_name,"sizeBytes":t.size_bytes,"blobTicketId":t.ticket_id,
                        "sha256":t.sha256,"syncUuid":rec.sync_uuid,"autoPullBack":rec.auto_pull_back
                    }));
                }
            });
        } else {
            events.publish(Some(peer),"transfer","transfer_progress",serde_json::json!({"taskId":updated.id,"status":updated.status,"percent":updated.percent}));
        }
    }
    Some(updated)
}

/// Registers an externally-driven transfer (e.g. Iroh `/lumapocket/blob/1` AirDrop pull)
/// inside the unified Transfer Queue with cancellation control and live UI events.
pub fn register_external_transfer(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    rec: TransferRecord,
) -> (TransferRecord, Arc<AtomicBool>) {
    let (cancel, _) = state.transfers.register_control(&rec.id);
    let saved = upsert_and_emit(state, emitter, rec, true);
    (saved, cancel)
}

/// Updates an externally-driven transfer record and emits `workbench-transfer-updated`.
pub fn update_external_transfer<F>(
    state: &AppState,
    emitter: Option<&SyncEventEmitter>,
    id: &str,
    persist: bool,
    f: F,
) -> Option<TransferRecord>
where
    F: FnOnce(&mut TransferRecord),
{
    update_transfer_in_place(state, emitter, id, persist, f)
}

/// Releases cancellation tracking for a completed/failed/cancelled external transfer.
pub fn finish_external_transfer(state: &AppState, id: &str) {
    state.transfers.unregister_control(id);
}

pub fn list_transfers(state: &AppState) -> Vec<TransferRecord> {
    state.workbench.read().or_recover().transfer_history.clone()
}

pub fn enqueue_direct_download(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: DirectDownloadInput,
) -> Result<TransferRecord> {
    enqueue_direct_for_peer(emitter, state, input, None)
}
pub(crate) fn enqueue_direct_for_peer(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: DirectDownloadInput,
    peer: Option<(iroh::EndpointId, bool)>,
) -> Result<TransferRecord> {
    let url = input.url.trim().to_owned();
    if !valid(&url) {
        return Err("无效的直链下载地址（仅支持 http:// 或 https://）".into());
    }
    let referer = input.referer.unwrap_or_default().trim().to_owned();
    if !referer.is_empty() && !valid(&referer) {
        return Err("Referer 必须为合法的 http:// 或 https:// 地址".into());
    }
    let save_dir = resolve_save_dir(&state, input.save_dir.as_deref())?;
    let (profile_name, resolved_sync_uuid) = if input.profile_id == 0 {
        (
            "本机网络（系统代理）".to_owned(),
            input.sync_uuid.unwrap_or_default(),
        )
    } else {
        state
            .library
            .read()
            .or_recover()
            .get(input.profile_id)
            .map(|p| {
                let uuid = input
                    .sync_uuid
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| p.sync_uuid.clone());
                (p.config.name.clone(), uuid)
            })
            .map_err(|_| "所选隔离环境不存在")?
    };

    let custom_name = input
        .file_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sanitize_filename)
        .unwrap_or_default();
    let display_title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| (!custom_name.is_empty()).then(|| custom_name.clone()))
        .unwrap_or_else(|| filename_from_url(&url));

    let id = next_transfer_id("tr-cloud");
    let rec = TransferRecord {
        submitted_by: peer.map(|(id, _)| id.to_string()).unwrap_or_default(),
        auto_pull_back: peer.is_some_and(|(_, auto)| auto),
        id: id.clone(),
        source: "cloud".into(),
        title: display_title,
        url: url.clone(),
        profile_id: input.profile_id,
        profile_name,
        sync_uuid: resolved_sync_uuid,
        quality: "原生直链".into(),
        format_id: String::new(),
        subtitles: false,
        file_name: custom_name.clone(),
        referer: referer.clone(),
        save_dir: save_dir.display().to_string(),
        output_path: String::new(),
        status: "queued".into(),
        percent: 0.0,
        downloaded_bytes: 0,
        total_bytes: None,
        speed_bytes_per_sec: 0,
        speed_text: String::new(),
        eta_text: String::new(),
        error: String::new(),
        created_at: now(),
        updated_at: now(),
    };

    let saved = upsert_and_emit(&state, emitter.as_ref(), rec, true);
    spawn_direct_download_task(
        emitter,
        state,
        id,
        url,
        input.profile_id,
        save_dir,
        custom_name,
        referer,
        input.user_agent.unwrap_or_default(),
    );
    Ok(saved)
}

#[allow(clippy::too_many_arguments)]
fn spawn_direct_download_task(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    id: String,
    url: String,
    profile_id: u32,
    save_dir: PathBuf,
    custom_name: String,
    referer: String,
    user_agent: String,
) {
    let (cancel, _) = state.transfers.register_control(&id);
    spawn_transfer_task(async move {
        let emitter_for_emit = emitter.clone();
        let res = execute_direct_download(
            &state,
            &id,
            &url,
            profile_id,
            &save_dir,
            &custom_name,
            &referer,
            &user_agent,
            cancel.clone(),
            |rec| emit_transfer(emitter_for_emit.as_ref(), rec),
        )
        .await;
        state.transfers.unregister_control(&id);

        match res {
            Ok((output_path, final_bytes)) => {
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "completed".into();
                    r.percent = 100.0;
                    r.downloaded_bytes = final_bytes;
                    r.total_bytes = Some(final_bytes);
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.output_path = output_path.display().to_string();
                    if r.file_name.is_empty()
                        && let Some(name) = output_path.file_name().and_then(|n| n.to_str())
                    {
                        r.file_name = name.to_owned();
                    }
                    r.error.clear();
                });
                state.log_activity_with_emitter(
                    emitter.as_ref(),
                    "success",
                    format!(
                        "网盘直链下载完成：{}",
                        output_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("文件")
                    ),
                    output_path.display().to_string(),
                );
            }
            Err(e) if e.to_string() == "CANCELLED" || cancel.load(Ordering::Acquire) => {
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "cancelled".into();
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.error = "已取消下载".into();
                });
            }
            Err(e) => {
                let msg = e.to_string();
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "failed".into();
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.error = msg.clone();
                });
                state.log_activity_with_emitter(emitter.as_ref(), "warn", "网盘直链下载失败", msg);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
async fn execute_direct_download<F>(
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

pub fn enqueue_media_download(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: MediaDownloadInput,
) -> Result<TransferRecord> {
    enqueue_media_for_peer(emitter, state, input, None)
}
pub(crate) fn enqueue_media_for_peer(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    input: MediaDownloadInput,
    peer: Option<(iroh::EndpointId, bool)>,
) -> Result<TransferRecord> {
    let url = input.url.trim().to_owned();
    if !valid(&url) {
        return Err("无效的媒体下载链接（仅支持 http:// 或 https://）".into());
    }
    if media_engine::locate_yt_dlp(&state.data_dir).is_none() {
        return Err("尚未安装 yt-dlp 解析引擎，请先点击上方「一键安装 yt-dlp」".into());
    }
    let save_dir = resolve_save_dir(&state, input.save_dir.as_deref())?;
    let (profile_name, resolved_sync_uuid) = if input.profile_id == 0 {
        (
            "本机网络（系统代理）".to_owned(),
            input.sync_uuid.unwrap_or_default(),
        )
    } else {
        state
            .library
            .read()
            .or_recover()
            .get(input.profile_id)
            .map(|p| {
                let uuid = input
                    .sync_uuid
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| p.sync_uuid.clone());
                (p.config.name.clone(), uuid)
            })
            .map_err(|_| "所选隔离环境不存在")?
    };

    let format_id = if input.format_id.trim().is_empty() {
        "best".to_owned()
    } else {
        input.format_id.trim().to_owned()
    };
    let subtitles = input.subtitles.unwrap_or(format_id == "best_sub");
    let quality = input
        .quality_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match format_id.as_str() {
            "1080p" => "1080P MP4".into(),
            "720p" => "720P MP4".into(),
            "audio_mp3" => "仅音频 MP3".into(),
            "best_sub" => "最佳画质 + 字幕".into(),
            _ => "最佳画质".into(),
        });
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| url.clone());

    let id = next_transfer_id("tr-video");
    let rec = TransferRecord {
        submitted_by: peer.map(|(id, _)| id.to_string()).unwrap_or_default(),
        auto_pull_back: peer.is_some_and(|(_, auto)| auto),
        id: id.clone(),
        source: "video".into(),
        title,
        url: url.clone(),
        profile_id: input.profile_id,
        profile_name,
        sync_uuid: resolved_sync_uuid,
        quality,
        format_id: format_id.clone(),
        subtitles,
        file_name: String::new(),
        referer: String::new(),
        save_dir: save_dir.display().to_string(),
        output_path: String::new(),
        status: "queued".into(),
        percent: 0.0,
        downloaded_bytes: 0,
        total_bytes: None,
        speed_bytes_per_sec: 0,
        speed_text: String::new(),
        eta_text: String::new(),
        error: String::new(),
        created_at: now(),
        updated_at: now(),
    };
    let saved = upsert_and_emit(&state, emitter.as_ref(), rec, true);
    spawn_media_download_task(
        emitter,
        state,
        id,
        url,
        input.profile_id,
        format_id,
        subtitles,
        save_dir,
    );
    Ok(saved)
}

#[allow(clippy::too_many_arguments)]
fn spawn_media_download_task(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    id: String,
    url: String,
    profile_id: u32,
    format_id: String,
    subtitles: bool,
    save_dir: PathBuf,
) {
    let (cancel, child_pid) = state.transfers.register_control(&id);
    spawn_transfer_task(async move {
        update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
            r.status = "running".into();
            r.error.clear();
        });

        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let state_ref = state.clone();
        let emitter_ref = emitter.clone();
        let id_ref = id.clone();

        let res = media_engine::run_yt_dlp_download(
            &state,
            &url,
            profile_id,
            &format_id,
            subtitles,
            &save_dir,
            cancel.clone(),
            child_pid,
            |sample| {
                if last_emit.elapsed() < Duration::from_millis(160) {
                    return;
                }
                last_emit = Instant::now();
                update_transfer_in_place(&state_ref, emitter_ref.as_ref(), &id_ref, false, |r| {
                    if let Some(p) = sample.percent {
                        r.percent = p;
                    }
                    if let Some(dl) = sample.downloaded_bytes {
                        r.downloaded_bytes = dl;
                    }
                    if let Some(tot) = sample.total_bytes {
                        r.total_bytes = Some(tot);
                    }
                    if !sample.speed_text.is_empty() {
                        r.speed_text = sample.speed_text;
                    }
                    if !sample.eta_text.is_empty() {
                        r.eta_text = sample.eta_text;
                    }
                });
            },
        )
        .await;

        state.transfers.unregister_control(&id);
        match res {
            Ok(out_path) => {
                let final_size = (!out_path.is_empty())
                    .then(|| fs::metadata(&out_path).ok().map(|m| m.len()))
                    .flatten();
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "completed".into();
                    r.percent = 100.0;
                    if let Some(sz) = final_size {
                        r.downloaded_bytes = sz;
                        r.total_bytes = Some(sz);
                    }
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    if !out_path.is_empty() {
                        r.output_path = out_path.clone();
                        if r.file_name.is_empty()
                            && let Some(name) =
                                Path::new(&out_path).file_name().and_then(|n| n.to_str())
                        {
                            r.file_name = name.to_owned();
                        }
                    }
                    r.error.clear();
                });
                state.log_activity_with_emitter(
                    emitter.as_ref(),
                    "success",
                    "视频下载任务已完成",
                    out_path,
                );
            }
            Err(e) if e.to_string() == "CANCELLED" || cancel.load(Ordering::Acquire) => {
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "cancelled".into();
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.error = "已取消下载".into();
                });
            }
            Err(e) => {
                let msg = e.to_string();
                update_transfer_in_place(&state, emitter.as_ref(), &id, true, |r| {
                    r.status = "failed".into();
                    r.speed_bytes_per_sec = 0;
                    r.speed_text.clear();
                    r.eta_text.clear();
                    r.error = msg.clone();
                });
                state.log_activity_with_emitter(emitter.as_ref(), "warn", "视频下载任务失败", msg);
            }
        }
    });
}

pub fn cancel_transfer(emitter: Option<&SyncEventEmitter>, state: &AppState, id: &str) -> bool {
    let cancelled = state.transfers.cancel_control(id);
    if cancelled {
        let _ = update_transfer_in_place(state, emitter, id, true, |r| {
            r.status = "cancelled".into();
            r.speed_bytes_per_sec = 0;
            r.speed_text.clear();
            r.eta_text.clear();
            r.error = "已取消下载".into();
        });
    }
    cancelled
}

pub fn retry_transfer(
    emitter: Option<SyncEventEmitter>,
    state: Arc<AppState>,
    id: &str,
) -> Result<TransferRecord> {
    let existing = state
        .workbench
        .read()
        .or_recover()
        .transfer_history
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .ok_or("找不到指定的传输任务")?;
    if matches!(existing.status.as_str(), "running" | "queued") {
        return Ok(existing);
    }

    let save_dir = resolve_save_dir(&state, Some(&existing.save_dir))?;
    let reset = update_transfer_in_place(&state, emitter.as_ref(), id, true, |r| {
        r.status = "queued".into();
        r.percent = 0.0;
        r.speed_bytes_per_sec = 0;
        r.speed_text.clear();
        r.eta_text.clear();
        r.error.clear();
    })
    .ok_or("找不到指定的传输任务")?;

    if existing.source == "cloud" {
        spawn_direct_download_task(
            emitter,
            state,
            existing.id,
            existing.url,
            existing.profile_id,
            save_dir,
            existing.file_name,
            existing.referer,
            String::new(),
        );
    } else {
        spawn_media_download_task(
            emitter,
            state,
            existing.id,
            existing.url,
            existing.profile_id,
            if existing.format_id.is_empty() {
                "best".into()
            } else {
                existing.format_id
            },
            existing.subtitles,
            save_dir,
        );
    }
    Ok(reset)
}

pub fn remove_transfer(state: &AppState, id: &str) -> bool {
    state.transfers.cancel_control(id);
    let removed = {
        let mut wb = state.workbench.write().or_recover();
        let before = wb.transfer_history.len();
        wb.transfer_history.retain(|t| t.id != id);
        wb.transfer_history.len() != before
    };
    if removed {
        let _ = state.persist_workbench();
    }
    removed
}

pub fn clear_finished_transfers(state: &AppState) -> usize {
    let removed = {
        let mut wb = state.workbench.write().or_recover();
        let before = wb.transfer_history.len();
        wb.transfer_history
            .retain(|t| matches!(t.status.as_str(), "running" | "queued"));
        before - wb.transfer_history.len()
    };
    if removed > 0 {
        let _ = state.persist_workbench();
    }
    removed
}

pub fn open_transfer_location(state: &AppState, id: &str) -> Result<()> {
    if win32_layout::background_test_mode() {
        return Ok(());
    }
    let rec = state
        .workbench
        .read()
        .or_recover()
        .transfer_history
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .ok_or("找不到指定的传输任务")?;
    let out = Path::new(&rec.output_path);
    if !rec.output_path.is_empty() && out.is_file() {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", out.display()))
            .spawn()?;
        return Ok(());
    }
    let dir = Path::new(&rec.save_dir);
    if !rec.save_dir.is_empty() && dir.is_dir() {
        std::process::Command::new("explorer.exe")
            .arg(dir)
            .spawn()?;
        return Ok(());
    }
    Err("下载目录或目标文件不存在".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::ProfileConfig;
    use std::io::Read;
    use std::net::TcpListener;
    use std::thread;

    fn test_state(tag: &str) -> (Arc<AppState>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("luma-tr-{tag}-{}", now()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let state = AppState::init(dir.clone(), dir.clone()).unwrap();
        (state, dir)
    }

    fn spawn_range_http_server(payload: Vec<u8>) -> (u16, Arc<AtomicBool>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let saw_range = Arc::new(AtomicBool::new(false));
        let saw_range_srv = saw_range.clone();

        thread::spawn(move || {
            for stream_res in listener.incoming().take(4) {
                let Ok(mut stream) = stream_res else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let mut range_start: Option<usize> = None;
                for line in req.lines() {
                    if let Some(v) = line
                        .strip_prefix("range:")
                        .or_else(|| line.strip_prefix("Range:"))
                    {
                        let v = v.trim();
                        if let Some(rest) = v.strip_prefix("bytes=")
                            && let Some((start_s, _)) = rest.split_once('-')
                            && let Ok(s) = start_s.trim().parse::<usize>()
                        {
                            range_start = Some(s);
                            saw_range_srv.store(true, Ordering::SeqCst);
                        }
                    }
                }
                if let Some(start) = range_start
                    && start < payload.len()
                {
                    let slice = &payload[start..];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        slice.len(),
                        start,
                        payload.len() - 1,
                        payload.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(slice);
                } else {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&payload);
                }
                let _ = stream.flush();
            }
        });
        (port, saw_range)
    }

    #[tokio::test]
    async fn direct_download_normal_and_range_resume_byte_exact() {
        let (state, dir) = test_state("normal-range");
        let save_dir = dir.join("dl");
        fs::create_dir_all(&save_dir).unwrap();

        let payload: Vec<u8> = (0..131_072usize).map(|i| (i % 251) as u8).collect();
        let (port, saw_range) = spawn_range_http_server(payload.clone());

        // 1. Normal full download
        let cancel1 = Arc::new(AtomicBool::new(false));
        let url = format!("http://127.0.0.1:{port}/bundle.bin");
        let (out1, bytes1) = execute_direct_download(
            &state,
            "t-norm",
            &url,
            0,
            &save_dir,
            "bundle.bin",
            "",
            "",
            cancel1,
            |_| {},
        )
        .await
        .expect("normal download should succeed");
        assert_eq!(bytes1 as usize, payload.len());
        assert_eq!(fs::read(&out1).unwrap(), payload);

        // 2. HTTP Range resume with pre-existing .luma.part holding first half
        let half = payload.len() / 2;
        let part_path = save_dir.join("resumed.bin.luma.part");
        fs::write(&part_path, &payload[..half]).unwrap();
        let cancel2 = Arc::new(AtomicBool::new(false));
        let (out2, bytes2) = execute_direct_download(
            &state,
            "t-resume",
            &url,
            0,
            &save_dir,
            "resumed.bin",
            "",
            "",
            cancel2,
            |_| {},
        )
        .await
        .expect("range resume download should succeed");
        assert!(
            saw_range.load(Ordering::SeqCst),
            "must send HTTP Range header"
        );
        assert_eq!(bytes2 as usize, payload.len());
        assert_eq!(fs::read(&out2).unwrap(), payload);
        assert!(!part_path.exists(), ".luma.part must be renamed cleanly");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn direct_download_cancel_removes_part_file() {
        let (state, dir) = test_state("cancel");
        let save_dir = dir.join("dl");
        fs::create_dir_all(&save_dir).unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let head =
                    "HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(head.as_bytes());
                let chunk = vec![0xABu8; 8192];
                for _ in 0..64 {
                    if stream.write_all(&chunk).is_err() {
                        break;
                    }
                    let _ = stream.flush();
                    thread::sleep(Duration::from_millis(30));
                }
            }
        });

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            cancel_trigger.store(true, Ordering::Release);
        });

        let url = format!("http://127.0.0.1:{port}/slow.bin");
        let res = execute_direct_download(
            &state,
            "t-cancel",
            &url,
            0,
            &save_dir,
            "slow.bin",
            "",
            "",
            cancel,
            |_| {},
        )
        .await;
        assert!(res.is_err());
        assert_eq!(res.unwrap_err().to_string(), "CANCELLED");
        assert!(
            !save_dir.join("slow.bin.luma.part").exists(),
            "cancelled download MUST delete .luma.part"
        );
        assert!(!save_dir.join("slow.bin").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn bound_proxy_strict_isolation_never_falls_back_to_system_or_direct() {
        let (state, dir) = test_state("proxy-iso");
        let save_dir = dir.join("dl");
        fs::create_dir_all(&save_dir).unwrap();

        // Bind a dead port as explicit proxy on a new profile
        let dead_port = {
            let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            l.local_addr().unwrap().port()
        };
        let target_payload = b"DIRECT_SERVER_SHOULD_NOT_BE_REACHED".to_vec();
        let (target_port, _) = spawn_range_http_server(target_payload);

        let profile_id = {
            let mut lib = state.library.write().unwrap();
            let ids = lib
                .save_profile(
                    0,
                    ProfileConfig {
                        name: "死代理隔离测试".into(),
                        proxy: format!("http://127.0.0.1:{dead_port}"),
                        ..Default::default()
                    },
                    1,
                )
                .unwrap();
            ids[0]
        };

        let url = format!("http://127.0.0.1:{target_port}/secret.bin");
        let res = execute_direct_download(
            &state,
            "t-dead-proxy",
            &url,
            profile_id,
            &save_dir,
            "secret.bin",
            "",
            "",
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .await;
        assert!(
            res.is_err(),
            "profile with dead bound proxy MUST fail and NEVER fall back to direct/system proxy"
        );
        assert!(!save_dir.join("secret.bin").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
