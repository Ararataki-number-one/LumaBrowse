#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! Live Windows LumaBrowse ↔ Android PocketChat Joint Acceptance RPC, Blob & `.lpenv` Bridge.
//!
//! Compact, self-contained CLI harness backed by the real production `AppState` + `SyncManager`
//! (Phase 1 + Phase 2 `/lumapocket/rpc/1`, `/lumapocket/proxy/1`, `/lumapocket/blob/1`,
//! `TrustGateHook`, and `age 0.13` `.lpenv`).
//!
//! Usage:
//!   # 1. Start live Iroh RPC + Proxy Tunnel + Blob Transfer bridge (prints one-line ready JSON to stdout):
//!   live_luma_rpc_bridge [--data-dir <path>] [--seed-demo] [--seed-workbench] [--proxy <url>]
//!                        [--serve-blob <file>] [--offer-file <file>]
//!                        [--auto-approve-pair] [--local-only]
//!
//!   # 2. Export standard age v1 `.lpenv` bundle and exit 0:
//!   live_luma_rpc_bridge [--data-dir <path>] [--seed-demo] [--proxy <url>]
//!                        --export-lpenv <out.lpenv> --passphrase <pwd> [--armored]
//!
//!   # 3. Decrypt, preview & import standard age v1 `.lpenv` bundle and exit 0:
//!   live_luma_rpc_bridge [--data-dir <path>]
//!                        --import-lpenv <in.lpenv> --passphrase <pwd>

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lumabrowse_lib::accounts::PlatformAccount;
use lumabrowse_lib::browser::cookies::{self, CookieItem};
use lumabrowse_lib::core::model::{BookmarkItem, now, now_ms};
use lumabrowse_lib::core::state::AppState;
use lumabrowse_lib::core::storage::atomic_write;
use lumabrowse_lib::sync::SyncEventEmitter;
use lumabrowse_lib::sync::blob::{compute_file_sha256, sanitize_received_filename};
use lumabrowse_lib::sync::node::{RpcRequest, SyncResult, client_rpc_call};
use lumabrowse_lib::sync::payload::{
    BUNDLE_SCHEMA_V2, LpenvBundle, PullModules, build_env_payload, commit_lpenv_bundle,
    decrypt_lpenv_bundle, encrypt_lpenv_bundle, preview_lpenv_bundle,
};
use lumabrowse_lib::sync::rpc::{apply_cookies_to_profile, harvest_profile_cookies_and_tabs};
use lumabrowse_lib::sync::workbench_sync::seed_demo_workbench;
use serde_json::{Value, json};

#[derive(Debug, Default)]
struct CliArgs {
    data_dir: Option<PathBuf>,
    seed_demo: bool,
    seed_workbench: bool,
    serve_blob: Option<PathBuf>,
    offer_file: Option<PathBuf>,
    proxy: Option<String>,
    auto_approve_pair: bool,
    local_only: bool,
    export_lpenv: Option<PathBuf>,
    import_lpenv: Option<PathBuf>,
    passphrase: Option<String>,
    armored: bool,
    mock_apollo: bool,
    phase5_demo: bool,
    mock_ai_port: Option<u16>,
    gateway_port: Option<u16>,
    show_help: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let args: Vec<String> = std::env::args().collect();
    let mut cfg = CliArgs::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                cfg.show_help = true;
                i += 1;
            }
            "--data-dir" => {
                let val = args.get(i + 1).ok_or("missing value for --data-dir")?;
                cfg.data_dir = Some(PathBuf::from(val));
                i += 2;
            }
            "--phase5-demo" => {
                cfg.phase5_demo = true;
                i += 1;
            }
            "--mock-ai-port" | "--gateway-port" => {
                let port = args
                    .get(i + 1)
                    .ok_or("missing port")?
                    .parse::<u16>()
                    .map_err(|_| "invalid port")?;
                if args[i] == "--mock-ai-port" {
                    cfg.mock_ai_port = Some(port)
                } else {
                    cfg.gateway_port = Some(port)
                }
                i += 2;
            }
            "--mock-apollo" => {
                cfg.mock_apollo = true;
                i += 1;
            }
            "--seed-demo" => {
                cfg.seed_demo = true;
                i += 1;
            }
            "--seed-workbench" => {
                cfg.seed_workbench = true;
                i += 1;
            }
            "--serve-blob" => {
                let val = args.get(i + 1).ok_or("missing value for --serve-blob")?;
                cfg.serve_blob = Some(PathBuf::from(val));
                i += 2;
            }
            "--offer-file" => {
                let val = args.get(i + 1).ok_or("missing value for --offer-file")?;
                cfg.offer_file = Some(PathBuf::from(val));
                i += 2;
            }
            "--proxy" => {
                let val = args.get(i + 1).ok_or("missing value for --proxy")?;
                cfg.proxy = Some(val.clone());
                i += 2;
            }
            "--auto-approve-pair" => {
                cfg.auto_approve_pair = true;
                i += 1;
            }
            "--local-only" => {
                cfg.local_only = true;
                i += 1;
            }
            "--export-lpenv" => {
                let val = args.get(i + 1).ok_or("missing value for --export-lpenv")?;
                cfg.export_lpenv = Some(PathBuf::from(val));
                i += 2;
            }
            "--import-lpenv" => {
                let val = args.get(i + 1).ok_or("missing value for --import-lpenv")?;
                cfg.import_lpenv = Some(PathBuf::from(val));
                i += 2;
            }
            "--passphrase" => {
                let val = args.get(i + 1).ok_or("missing value for --passphrase")?;
                cfg.passphrase = Some(val.clone());
                i += 2;
            }
            "--armored" => {
                cfg.armored = true;
                i += 1;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(cfg)
}

fn print_usage() {
    eprintln!(
        "Usage: live_luma_rpc_bridge [OPTIONS]\n\
         \n\
         Options:\n\
           --data-dir <path>           Isolated data directory (defaults to a fresh temp dir)\n\
           --phase5-demo               Seed a disposable loopback-only set of ten synced profiles\n\
           --mock-ai-port <port>       Local fixture service (no production accounts)\n\
           --gateway-port <port>       Local test gateway port\n\
           --mock-apollo               Simulate running Apollo for joint tests\n\
           --seed-demo                 Seed a synced profile with Cookie + Vault 2FA + Bookmarks\n\
           --seed-workbench            Seed a sample Bento sticky-note memo + cloud bookmark + web tool\n\
           --serve-blob <file_path>    Pre-validate a file and auto-mint a /lumapocket/blob/1 ticket on pair\n\
           --offer-file <file_path>    Auto-mint a blob ticket and send file.offer to peer upon pairing\n\
           --proxy <url>               Optional proxy URL attached to the seeded profile\n\
           --auto-approve-pair         Auto-approve valid pairing codes on /lumapocket/pair/1\n\
           --local-only                Bind 127.0.0.1:0 offline (default: false -> LAN + N0 relay)\n\
           --export-lpenv <out.lpenv>  Export synced profile(s) to standard age .lpenv and exit\n\
           --import-lpenv <in.lpenv>   Import standard age .lpenv, print JSON summary and exit\n\
           --passphrase <pwd>          Passphrase for --export-lpenv / --import-lpenv\n\
           --armored                   ASCII-armor output when exporting .lpenv\n\
           -h, --help                  Show this help"
    );
}

fn seed_demo_profile(state: &AppState, proxy_url: Option<&str>) -> SyncResult<String> {
    let (profile_id, sync_uuid) = {
        let mut lib = state.library.write().map_err(|_| "library lock poisoned")?;
        let pid = lib.profiles[0].id;
        {
            let p = &mut lib.profiles[0];
            p.ensure_sync_uuid();
            p.config.name = "LumaPocket 联调主力环境".into();
            p.config.group = "跨境主力".into();
            p.config.note = "Windows ↔ Android 跨端实测环境".into();
            p.config.tags = vec!["JP".into(), "联调".into()];
            p.config.proxy = proxy_url.unwrap_or("").trim().to_owned();
            p.config.fingerprint.timezone = "Asia/Tokyo".into();
            p.sync_to_phone = true;
            p.set_bookmarks(vec![
                BookmarkItem {
                    title: "Seller Portal".into(),
                    url: "https://seller.example.com/dashboard".into(),
                },
                BookmarkItem {
                    title: "Example Check".into(),
                    url: "https://example.com/status".into(),
                },
            ])?;
            p.last_tabs = vec!["https://seller.example.com/dashboard".into()];
            p.bump_sync_revision();
        }
        let sync_uuid = lib.profiles[0].sync_uuid.clone();

        let ts_sec = now();
        let ts_ms = now_ms();
        lib.save_account(
            PlatformAccount {
                id: "vault-demo-interop-1".into(),
                profile_id: pid,
                platform: "Example Seller".into(),
                url: "https://seller.example.com/".into(),
                username: "ops@example.com".into(),
                password: "InteropDemoPass!2026".into(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                note: "LumaPocket Sync v2.0 联调 2FA 凭证".into(),
                updated: ts_sec,
                updated_ms: ts_ms,
            },
            false,
            false,
        )?;
        (pid, sync_uuid)
    };

    cookies::stage_pending(
        &state.data_dir,
        profile_id,
        &[CookieItem {
            name: "lp_session_id".into(),
            value: "win_demo_cookie_v320".into(),
            domain: ".example.com".into(),
            path: "/".into(),
            expires: Some((now() as f64) + 86_400.0),
            http_only: true,
            secure: true,
            same_site: "lax".into(),
        }],
    )?;

    state.persist()?;
    Ok(sync_uuid)
}

fn find_primary_sync_uuid(state: &AppState) -> Option<String> {
    let lib = state.library.read().ok()?;
    lib.profiles
        .iter()
        .find(|p| !p.archived && p.trashed == 0 && p.sync_to_phone)
        .or_else(|| lib.profiles.iter().find(|p| !p.archived && p.trashed == 0))
        .map(|p| p.sync_uuid.clone())
}

fn run_export_lpenv(
    state: &AppState,
    out_path: &Path,
    passphrase: Option<&str>,
    armored: bool,
) -> SyncResult<()> {
    let profile_ids: Vec<u32> = {
        let lib = state.library.read().map_err(|_| "library lock poisoned")?;
        let synced: Vec<u32> = lib
            .profiles
            .iter()
            .filter(|p| !p.archived && p.trashed == 0 && p.sync_to_phone)
            .map(|p| p.id)
            .collect();
        if synced.is_empty() {
            lib.profiles
                .iter()
                .filter(|p| !p.archived && p.trashed == 0)
                .map(|p| p.id)
                .collect()
        } else {
            synced
        }
    };

    if profile_ids.is_empty() {
        return Err("no active profiles available to export".into());
    }

    let mut envs = Vec::with_capacity(profile_ids.len());
    let mut total_cookies = 0usize;
    let mut total_vault = 0usize;
    let mut sync_uuids = Vec::with_capacity(profile_ids.len());

    for pid in profile_ids {
        let (_, cookie_items, tabs) = harvest_profile_cookies_and_tabs(state, pid);
        let lib = state.library.read().map_err(|_| "library lock poisoned")?;
        let profile = lib.get(pid)?;
        let payload = build_env_payload(&lib, profile, &cookie_items, &tabs, PullModules::all());
        total_cookies += payload.cookies.len();
        total_vault += payload.vault.len();
        sync_uuids.push(payload.sync_uuid.clone());
        envs.push(payload);
    }

    let bundle = LpenvBundle {
        ai_quota_pool: None,
        vault: vec![],
        workbench: None,
        schema: BUNDLE_SCHEMA_V2.to_owned(),
        exported_at_ms: now_ms(),
        environments: envs,
    };
    let encrypted = encrypt_lpenv_bundle(&bundle, passphrase, None, armored)?;
    atomic_write(out_path, &encrypted)?;

    let summary = json!({
        "ok": true,
        "mode": "export-lpenv",
        "outputPath": out_path.to_string_lossy(),
        "schema": BUNDLE_SCHEMA_V2,
        "environmentCount": bundle.environments.len(),
        "totalCookies": total_cookies,
        "totalVaultEntries": total_vault,
        "bytesWritten": encrypted.len(),
        "armored": armored,
        "syncUuids": sync_uuids,
    });
    println!("{summary}");
    io::stdout().flush()?;
    Ok(())
}

fn run_import_lpenv(state: &AppState, in_path: &Path, passphrase: Option<&str>) -> SyncResult<()> {
    let raw = std::fs::read(in_path)?;
    let bundle = decrypt_lpenv_bundle(&raw, passphrase, None)?;
    let preview = {
        let lib = state.library.read().map_err(|_| "library lock poisoned")?;
        preview_lpenv_bundle(&lib, &bundle)
    };
    let selected_uuids: Vec<String> = bundle
        .environments
        .iter()
        .map(|e| e.sync_uuid.clone())
        .collect();

    let (report, cookies_per_profile) = {
        let mut lib = state.library.write().map_err(|_| "library lock poisoned")?;
        commit_lpenv_bundle(&mut lib, &bundle, &selected_uuids)?
    };
    for (pid, cookie_items) in cookies_per_profile {
        apply_cookies_to_profile(state, pid, &cookie_items)?;
    }
    state.persist()?;

    let env_summaries: Vec<Value> = bundle
        .environments
        .iter()
        .map(|e| {
            json!({
                "syncUuid": e.sync_uuid,
                "name": e.identity.name,
                "cookieCount": e.cookies.len(),
                "vaultCount": e.vault.len(),
                "bookmarksCount": e.bookmarks.len(),
            })
        })
        .collect();

    let summary = json!({
        "ok": true,
        "mode": "import-lpenv",
        "inputPath": in_path.to_string_lossy(),
        "schema": bundle.schema,
        "previewCount": preview.total_environments,
        "environmentCount": bundle.environments.len(),
        "createdProfiles": report.created_profiles,
        "updatedProfiles": report.updated_profiles,
        "cookiesStaged": report.cookies_staged,
        "vault": report.vault,
        "environments": env_summaries,
    });
    println!("{summary}");
    io::stdout().flush()?;
    Ok(())
}

fn spawn_stdin_shutdown_watcher(
    state: Arc<AppState>,
    auto_approve: bool,
    rt_handle: tokio::runtime::Handle,
) -> tokio::sync::oneshot::Receiver<()> {
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    std::thread::Builder::new()
        .name("bridge-stdin-watcher".into())
        .spawn(move || {
            let stdin = io::stdin();
            let mut lock = stdin.lock();
            let mut line = String::new();
            loop {
                line.clear();
                match lock.read_line(&mut line) {
                    Ok(0) => break, // EOF (parent closed stdin)
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.eq_ignore_ascii_case("quit")
                            || trimmed.eq_ignore_ascii_case("exit")
                        {
                            break;
                        }
                        if matches!(trimmed, "diagnostics" | "reset") {
                            let output = rt_handle
                                .block_on(lumabrowse_lib::sync::diagnostics::run(
                                    &state,
                                    None,
                                    trimmed == "reset",
                                ))
                                .unwrap_or_else(|_| json!({"nodeRunning":false}));
                            eprintln!("[live_luma_rpc_bridge] {trimmed} {output}");
                            continue;
                        }
                        if !auto_approve {
                            if let Some(req_id) = trimmed.strip_prefix("approve ") {
                                let _ = state.sync.respond_pair_request(req_id.trim(), true);
                            } else if let Some(req_id) = trimmed.strip_prefix("reject ") {
                                let _ = state.sync.respond_pair_request(req_id.trim(), false);
                            }
                        }
                        if let Some(rest) = trimmed.strip_prefix("mint-blob ") {
                            let mut parts = rest.trim().splitn(2, ' ');
                            if let (Some(peer_id), Some(file_p)) = (parts.next(), parts.next()) {
                                match state
                                    .sync
                                    .blob_tickets()
                                    .mint_ticket(peer_id.trim(), Path::new(file_p.trim()))
                                {
                                    Ok(t) => eprintln!(
                                        "[live_luma_rpc_bridge] blob-ticket {}",
                                        json!({
                                            "ticketId": t.ticket_id,
                                            "peerNodeId": t.allowed_peer_node_id,
                                            "fileName": t.file_name,
                                            "sizeBytes": t.size_bytes,
                                            "sha256": t.sha256,
                                            "mime": t.mime,
                                        })
                                    ),
                                    Err(e) => {
                                        eprintln!("[live_luma_rpc_bridge] mint-blob error: {e}")
                                    }
                                }
                            }
                        } else if let Some(rest) = trimmed.strip_prefix("offer ") {
                            let mut parts = rest.trim().splitn(3, ' ');
                            if let (Some(peer_id), Some(file_p)) = (parts.next(), parts.next()) {
                                let scope = parts.next().unwrap_or("workbench").trim().to_owned();
                                let peer_id = peer_id.trim().to_owned();
                                let file_path = PathBuf::from(file_p.trim());
                                let st = state.clone();
                                rt_handle.spawn(async move {
                                    if let Err(e) =
                                        send_file_offer_helper(&st, &peer_id, &file_path, &scope)
                                            .await
                                    {
                                        eprintln!("[live_luma_rpc_bridge] offer error: {e}");
                                    }
                                });
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(());
        })
        .ok();
    rx
}

async fn send_file_offer_helper(
    state: &AppState,
    peer_node_id: &str,
    file_path: &Path,
    target_scope: &str,
) -> SyncResult<()> {
    let Some(node) = state.sync.current_node() else {
        return Err("sync node not running".into());
    };
    let peer_addr = state.sync.resolve_peer_addr(peer_node_id).await?;
    let ticket = state
        .sync
        .blob_tickets()
        .mint_ticket(&peer_addr.id.to_string(), file_path)?;
    let req = RpcRequest {
        id: format!("bridge-offer-{}", uuid::Uuid::new_v4()),
        method: "file.offer".to_owned(),
        params: json!({
            "ticketId": ticket.ticket_id,
            "fileName": ticket.file_name,
            "sizeBytes": ticket.size_bytes,
            "sha256": ticket.sha256,
            "mime": ticket.mime,
            "targetScope": target_scope,
        }),
    };
    let resp = tokio::time::timeout(
        Duration::from_secs(20),
        client_rpc_call(node.endpoint(), peer_addr, &req),
    )
    .await
    .map_err(|_| "file.offer timed out")??;
    eprintln!(
        "[live_luma_rpc_bridge] file-offer-sent {}",
        json!({
            "peerNodeId": peer_node_id,
            "ticketId": ticket.ticket_id,
            "fileName": ticket.file_name,
            "sizeBytes": ticket.size_bytes,
            "sha256": ticket.sha256,
            "ok": resp.ok,
            "result": resp.result,
            "error": resp.error,
        })
    );
    Ok(())
}

#[tokio::main]
async fn main() -> SyncResult<()> {
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error: {msg}");
            print_usage();
            std::process::exit(2);
        }
    };
    if cfg.show_help {
        print_usage();
        return Ok(());
    }

    let owns_temp_dir = cfg.data_dir.is_none();
    let data_dir = cfg.data_dir.unwrap_or_else(|| {
        std::env::temp_dir().join(format!("luma-live-bridge-{}", uuid::Uuid::new_v4()))
    });
    if cfg.phase5_demo
        && (!cfg.local_only
            || !cfg.seed_demo
            || (data_dir.exists() && std::fs::read_dir(&data_dir)?.next().is_some())
            || cfg.proxy.as_deref().is_some_and(|raw| {
                !url::Url::parse(raw).is_ok_and(|u| u.host_str() == Some("127.0.0.1"))
            }))
    {
        return Err("phase5-demo requires --local-only --seed-demo, a fresh directory and optional loopback proxy".into());
    }
    std::fs::create_dir_all(&data_dir)?;

    let app_dir = data_dir.clone();
    let state = AppState::init(data_dir.clone(), app_dir)?;
    if cfg.seed_demo || cfg.local_only {
        state
            .workbench
            .write()
            .map_err(|_| "fixture lock poisoned")?
            .download_dir = state
            .data_dir
            .join("downloads")
            .to_string_lossy()
            .to_string();
    }
    if let Some(port) = cfg.mock_ai_port {
        use lumabrowse_lib::sync::ai_quota::command;
        if !cfg.seed_demo || state.data_dir.join("quota_pool.dpapi").exists() {
            return Err("use --seed-demo and a new disposable data directory".into());
        }
        for (priority, name) in [(1, "primary"), (2, "secondary")] {
            command(state.clone(),json!({"action":"add","mode":"api_key","provider":"openai_compatible","name":format!("QA {priority}"),"baseUrl":format!("http://127.0.0.1:{port}/v1"),"apiKey":format!("qa-upstream-{name}"),"priority":priority,"modelFilter":if cfg.phase5_demo{if priority==1{"gpt-,o3-"}else{"gpt-,deepseek-"}}else{""}}),true).await?;
        }
        command(state.clone(),json!({"action":"gateway","enabled":true,"independent":true,"port":cfg.gateway_port.unwrap_or(17892),"token":"qa-local-bridge-token-350-test-only"}),true).await?;
    }
    if cfg.mock_apollo {
        state
            .sync
            .companions
            .mock_apollo
            .lock()
            .map_err(|_| "fixture lock poisoned")?
            .replace(Default::default());
    }

    let seeded_uuid = if cfg.seed_demo {
        Some(seed_demo_profile(&state, cfg.proxy.as_deref())?)
    } else {
        find_primary_sync_uuid(&state)
    };

    if cfg.phase5_demo {
        let mut lib = state.library.write().map_err(|_| "fixture lock poisoned")?;
        lib.prefs.check_proxy_before_open = false;
        lib.prefs.show_startup_dashboard = false;
        let mut first = lib.profiles[0].config.clone();
        first.name = "东京店铺 01".into();
        first.proxy = cfg
            .proxy
            .clone()
            .unwrap_or_else(|| "http://127.0.0.1:9".into());
        first.home = "https://example.com/".into();
        first.pages.clear();
        lib.profiles[0].config = first.clone();
        lib.profiles[0].last_tabs.clear();
        for i in 2..=11 {
            let (group, city) = match i {
                8 | 9 => ("日本仓", "大阪"),
                10 => ("欧洲仓", "巴黎"),
                11 => ("跨境主力", "本机"),
                _ => ("跨境主力", "东京"),
            };
            let mut cfg = first.clone();
            cfg.name = format!("{city}店铺 {i:02}");
            cfg.group = group.into();
            cfg.proxy = "http://127.0.0.1:9".into();
            let id = lib.save_profile(0, cfg, 1)?[0];
            lib.get_mut(id)?.sync_to_phone = i <= 10;
        }
        drop(lib);
        state.persist()?;
    }
    if cfg.seed_workbench {
        seed_demo_workbench(&state)?;
    }

    let serve_blob_info = if let Some(ref p) = cfg.serve_blob {
        let (sz, sha) = compute_file_sha256(p)?;
        let fname = sanitize_received_filename(
            p.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("shared-file.bin"),
        );
        Some(json!({
            "filePath": p.to_string_lossy(),
            "fileName": fname,
            "sizeBytes": sz,
            "sha256": sha,
        }))
    } else {
        None
    };

    if let Some(ref p) = cfg.offer_file {
        // Pre-validate --offer-file before printing ready JSON
        let _ = compute_file_sha256(p)?;
    }

    // Offline .lpenv export mode
    if let Some(ref out_path) = cfg.export_lpenv {
        let res = run_export_lpenv(&state, out_path, cfg.passphrase.as_deref(), cfg.armored);
        if owns_temp_dir {
            let _ = std::fs::remove_dir_all(&data_dir);
        }
        return res;
    }

    // Offline .lpenv import mode
    if let Some(ref in_path) = cfg.import_lpenv {
        let res = run_import_lpenv(&state, in_path, cfg.passphrase.as_deref());
        if owns_temp_dir {
            let _ = std::fs::remove_dir_all(&data_dir);
        }
        return res;
    }

    // Live Iroh QUIC RPC + Proxy Tunnel + Blob Transfer bridge mode
    let state_for_emit = state.clone();
    let auto_approve = cfg.auto_approve_pair;
    let serve_blob_for_pair = cfg.serve_blob.clone();
    let offer_file_for_pair = cfg.offer_file.clone();
    let rt_handle = tokio::runtime::Handle::current();
    let rt_for_emit = rt_handle.clone();
    let emitter: SyncEventEmitter = Arc::new(move |event: &str, payload: Value| {
        if event == "sync-pair-request" {
            let req_id = payload
                .get("requestId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let peer_node_id = payload
                .get("nodeId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let dev_name = payload
                .get("deviceName")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            if auto_approve && !req_id.is_empty() {
                match state_for_emit.sync.respond_pair_request(&req_id, true) {
                    Ok(_) => {
                        eprintln!(
                            "[live_luma_rpc_bridge] auto-approved valid pair request id={req_id} device={dev_name}"
                        );
                        if let Some(ref blob_path) = serve_blob_for_pair
                            && !peer_node_id.is_empty()
                        {
                            match state_for_emit
                                .sync
                                .blob_tickets()
                                .mint_ticket(&peer_node_id, blob_path)
                            {
                                Ok(t) => eprintln!(
                                    "[live_luma_rpc_bridge] blob-ticket {}",
                                    json!({
                                        "ticketId": t.ticket_id,
                                        "peerNodeId": t.allowed_peer_node_id,
                                        "fileName": t.file_name,
                                        "sizeBytes": t.size_bytes,
                                        "sha256": t.sha256,
                                        "mime": t.mime,
                                    })
                                ),
                                Err(e) => eprintln!(
                                    "[live_luma_rpc_bridge] failed to mint --serve-blob ticket: {e}"
                                ),
                            }
                        }
                        if let Some(ref offer_path) = offer_file_for_pair
                            && !peer_node_id.is_empty()
                        {
                            let st = state_for_emit.clone();
                            let pid = peer_node_id.clone();
                            let path_clone = offer_path.clone();
                            rt_for_emit.spawn(async move {
                                tokio::time::sleep(Duration::from_millis(300)).await;
                                if let Err(e) =
                                    send_file_offer_helper(&st, &pid, &path_clone, "workbench")
                                        .await
                                {
                                    eprintln!(
                                        "[live_luma_rpc_bridge] failed to send --offer-file: {e}"
                                    );
                                }
                            });
                        }
                    }
                    Err(e) => eprintln!(
                        "[live_luma_rpc_bridge] failed to auto-approve pair request id={req_id}: {e}"
                    ),
                }
            } else {
                eprintln!(
                    "[live_luma_rpc_bridge] pending pair request id={req_id} device={dev_name} (send 'approve {req_id}' or 'reject {req_id}')"
                );
            }
        } else {
            if event == "sync-peer-event" || event == "sync-pc-control-event" {
                static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                eprintln!("[live_luma_rpc_bridge] event={event} seq={seq} payload={payload}");
            } else {
                eprintln!("[live_luma_rpc_bridge] event={event}");
            }
        }
    });

    let node = state
        .sync
        .ensure_started(state.clone(), Some(emitter), Some(cfg.local_only))
        .await?;

    // When public N0 relay mode is enabled, wait briefly for home relay + direct addrs to settle
    if !cfg.local_only {
        let _ = tokio::time::timeout(Duration::from_secs(5), node.endpoint().online()).await;
    }

    let session = node.start_pairing_session()?;
    let addr = node.local_endpoint_addr();
    let relay_url = addr.relay_urls().next().map(ToString::to_string);
    let addrs: Vec<String> = addr.ip_addrs().map(ToString::to_string).collect();

    let ready = json!({
        "ready": true,
        "phase2": true,
        "gatewayPort":cfg.mock_ai_port.map(|_|cfg.gateway_port.unwrap_or(17892)),
        "nodeId": node.node_id().to_string(),
        "pairUri": session.uri,
        "code": session.code,
        "relayUrl": relay_url,
        "addrs": addrs,
        "syncUuid": seeded_uuid,
        "seededWorkbench": cfg.seed_workbench,
        "serveBlob": serve_blob_info,
        "dataDir": data_dir.to_string_lossy(),
        "localOnly": cfg.local_only,
        "autoApprovePair": cfg.auto_approve_pair,
    });
    println!("{ready}");
    io::stdout().flush()?;

    let stdin_rx = spawn_stdin_shutdown_watcher(state.clone(), cfg.auto_approve_pair, rt_handle);

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            eprintln!("[live_luma_rpc_bridge] ctrl-c received, shutting down...");
        }
        _ = stdin_rx => {
            eprintln!("[live_luma_rpc_bridge] stdin closed, shutting down...");
        }
    }

    if cfg.phase5_demo {
        state.close_all_profiles(None);
    }
    state.sync.ai.stop();
    state.sync.stop().await;
    drop(node);
    drop(state);
    if owns_temp_dir {
        let _ = std::fs::remove_dir_all(&data_dir);
    }
    Ok(())
}
