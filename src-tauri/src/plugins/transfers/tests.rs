use super::{http::execute_direct_download, resume::Partial};
use crate::core::{
    context::AppState,
    model::{ProfileConfig, now},
};
use crate::plugins::registry::TransferRecord;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

fn test_state(tag: &str) -> (Arc<AppState>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("luma-tr-{tag}-{}", now()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let state = AppState::init(dir.clone(), dir.clone()).unwrap();
    (state, dir)
}

#[test]
fn remote_downloads_require_owner_scope_and_a_local_output() -> crate::core::Result<()> {
    let (state, root) = test_state("owned");
    let dir = root.join("saved");
    fs::create_dir_all(&dir)?;
    let file = dir.join("file.dat");
    fs::write(&file, b"test")?;
    let mut record = TransferRecord {
        source: "cloud".into(),
        url: "https://example.org/file".into(),
        save_dir: dir.display().to_string(),
        output_path: file.display().to_string(),
        downloaded_bytes: 4,
        total_bytes: Some(4),
        updated_at: now(),
        ..Default::default()
    };
    assert!(!record.owned_download("remote"));
    record.submitted_by = "remote".into();
    assert!(record.owned_download("remote"));
    assert!(!record.owned_download("other"));
    assert!(record.has_scoped_output());
    record.updated_at = 0;
    assert!(!record.has_scoped_output());
    record.updated_at = now();
    fs::write(&file, b"other bytes")?;
    assert!(!record.has_scoped_output());
    record.output_path = root.join("lumabrowse.redb").display().to_string();
    assert!(!record.has_scoped_output());
    record.url = "iroh-blob://remote/ticket".into();
    assert!(!record.owned_download("remote"));
    {
        let mut library = state.library.write().unwrap();
        let profile = &mut library.profiles[0];
        profile.sync_to_phone = true;
        record.profile_id = profile.id;
        record.sync_uuid = profile.sync_uuid.clone();
    }
    assert!(super::scope_enabled(&state, &record));
    state.library.write().unwrap().profiles[0].sync_to_phone = false;
    assert!(!super::scope_enabled(&state, &record));
    drop(state);
    fs::remove_dir_all(root)?;
    Ok(())
}

fn spawn_range_http_server(payload: Vec<u8>) -> (u16, Arc<AtomicBool>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let saw_range = Arc::new(AtomicBool::new(false));
    let saw_range_srv = saw_range.clone();

    thread::spawn(move || {
        for stream_res in listener.incoming().take(2) {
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
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nETag: \"fixture-v1\"\r\nConnection: close\r\n\r\n",
                    slice.len(),
                    start,
                    payload.len() - 1,
                    payload.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(slice);
            } else {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"fixture-v1\"\r\nConnection: close\r\n\r\n",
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
    let foreign = save_dir.join("resumed.bin.luma.part");
    fs::write(&foreign, b"foreign user content").unwrap();
    let partial = Partial::new(&save_dir, "t-resume", 0, &url);
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(reqwest::header::ETAG, "\"fixture-v1\"".parse().unwrap());
    partial
        .open(&headers, &url, Some(payload.len() as u64), 0, false)
        .unwrap()
        .write_all(&payload[..half])
        .unwrap();
    let part_path = partial.path.clone();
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
    assert_eq!(fs::read(&foreign).unwrap(), b"foreign user content");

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
            let head = "HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n";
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
        !Partial::new(&save_dir, "t-cancel", 0, &url).path.exists(),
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

    // Use reserved loopback port 1 (guaranteed never allocated as an ephemeral port by
    // concurrent tests) so parallel test runs can never accidentally reuse the port.
    let dead_port: u16 = 1;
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
