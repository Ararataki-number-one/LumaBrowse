use lumabrowse_lib::{
    core::state::AppState,
    sync::{
        cloud_sync::{self, Action, CloudInput},
        node::SyncResult,
        workbench_sync::seed_demo_workbench,
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
fn sha(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
async fn roundtrip(provider: &'static str) -> SyncResult<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let a = AppState::init(root.join("desktop"), root.clone())?;
    let b = AppState::init(root.join("restore"), root.clone())?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let objects = Arc::new(Mutex::new(HashMap::<String, Vec<u8>>::new()));
    let store = objects.clone();
    let faults = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fault = faults.clone();
    let server = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut bytes = Vec::new();
            let mut buf = [0; 8192];
            let end = loop {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    return;
                }
                bytes.extend_from_slice(&buf[..n]);
                if let Some(i) = bytes.windows(4).position(|p| p == b"\r\n\r\n") {
                    break i + 4;
                }
            };
            let header = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let mut fields = header.split_whitespace();
            let method = fields.next().unwrap();
            let path = fields.next().unwrap();
            let len = header
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap();
            let mut data = bytes.split_off(end);
            let n = data.len();
            data.resize(len, 0);
            sock.read_exact(&mut data[n..]).await.unwrap();
            if provider == "s3" {
                assert!(path.starts_with("/test-bucket/lumapocket-sync/"));
                assert!(
                    header.contains("authorization: aws4-hmac-sha256 credential=demo/")
                        && header.contains("/auto/s3/aws4_request")
                        && header.contains("signature=")
                );
                assert!(header.contains(&format!("x-amz-content-sha256: {}", sha(&data))));
            } else {
                assert!(path.starts_with("/lumapocket-sync/"));
                assert!(header.contains("authorization: basic "));
            }
            let key = path.split_once("/lumapocket-sync/").unwrap().1.to_string();
            let mode = fault.load(std::sync::atomic::Ordering::SeqCst);
            let (code, response, etag) = {
                let mut map = store.lock().unwrap();
                let prev = map.get(&key).map(|b| sha(b));
                match method {
                    "put" if mode == 2 && key.starts_with("manifests/") => (503, vec![], None),
                    "put" if mode == 3 && key == "manifest.json" => (412, vec![], None),
                    "put" => {
                        let matches = match prev {
                            Some(ref hash) => header.contains(&format!("if-match: \"{hash}\"")),
                            None => header.contains("if-none-match: *"),
                        };
                        if !matches {
                            (412, vec![], None)
                        } else {
                            let drop_ack = (mode == 1 && key.starts_with("snapshots/"))
                                || (mode == 4 && key == "manifest.json");
                            map.insert(key, data);
                            if drop_ack {
                                continue;
                            }
                            (200, vec![], None)
                        }
                    }
                    "get" => match map.get(&key) {
                        Some(b) => (200, b.clone(), prev),
                        None => (404, vec![], None),
                    },
                    "mkcol" | "propfind" | "head" => (200, vec![], None),
                    _ => panic!("unexpected method"),
                }
            };
            let etag = etag
                .map(|hash| format!("ETag: \"{hash}\"\r\n"))
                .unwrap_or_default();
            sock.write_all(
                format!(
                    "HTTP/1.1 {code} fixture\r\n{etag}Connection: close\r\nContent-Length: {}\r\n\r\n",
                    response.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
            sock.write_all(&response).await.unwrap();
        }
    });
    let input = || -> CloudInput {
        serde_json::from_value(json!({"enabled":true,"provider":provider,"endpoint":format!("http://{addr}"),"bucket":"test-bucket","accessKeyId":"demo","username":"cloud","password":"OnlyDAV-password","secretAccessKey":"OnlyS3-secret","passphrase":"Only-age-phrase"})).unwrap()
    };
    for s in [&a, &b] {
        let view = cloud_sync::save(s, input()).await?;
        let raw = fs::read_to_string(s.data_dir.join("cloud_sync_config.json"))?;
        assert_eq!(raw.matches("dpapi:v1:").count(), 3);
        for secret in ["OnlyDAV-password", "OnlyS3-secret", "Only-age-phrase"] {
            assert!(!raw.contains(secret) && !view.to_string().contains(secret))
        }
        assert!(!view.to_string().contains("dpapi:"));
        cloud_sync::save(s, serde_json::from_value(view)?).await?;
    }
    let key = {
        let mut l = a.library.write().unwrap();
        let p = &mut l.profiles[0];
        p.config.name = "Private Profile".into();
        p.sync_to_phone = true;
        p.sync_uuid.clone()
    };
    let fp = {
        let mut l = b.library.write().unwrap();
        l.profiles[0].sync_uuid = key;
        l.profiles[0].config.fingerprint.timezone = "Europe/Paris".into();
        serde_json::to_vec(&l.profiles[0].config.fingerprint)?
    };
    {
        let mut l = a.library.write().unwrap();
        l.deleted_accounts.insert("tombstone".into(), 888888);
        let stats = lumabrowse_lib::sync::payload::merge_vault_entries(
            &mut l,
            &[lumabrowse_lib::sync::payload::SyncedVaultEntry {
                id: "global".into(),
                title: "Cloud".into(),
                username: "global-only".into(),
                password: "global-test-only".into(),
                url: "https://example.com/".into(),
                updated_at_ms: 999999,
                ..Default::default()
            }],
            None,
        );
        assert_eq!(stats.added, 1);
    }
    seed_demo_workbench(&a)?;
    cloud_sync::run(a.clone(), Action::Test).await?;
    cloud_sync::run(a.clone(), Action::Push).await?;
    {
        let blobs = objects.lock().unwrap();
        let m: Value = serde_json::from_slice(&blobs["manifest.json"])?;
        let snap = &blobs[m["snapshotPath"].as_str().unwrap()];
        assert!(snap.starts_with(b"age-encryption.org/v1"));
        assert_eq!(m["snapshotSha256"], sha(snap));
        assert_eq!(m["sizeBytes"], snap.len());
        assert_eq!(m["schema"], "lumapocket.cloud.v2");
        assert_eq!(m["sha256"], sha(snap));
        assert_eq!(
            blobs[m["manifestPath"].as_str().unwrap()],
            blobs["manifest.json"]
        );
        for s in ["Private Profile", "Only", "http", "password"] {
            assert!(!m.to_string().contains(s))
        }
    }
    let preview = cloud_sync::run(b.clone(), Action::Preview).await?;
    assert_eq!(preview["vaultCount"], 2);
    assert_eq!(preview["vault"]["added"], 1);
    assert!(b.library.read().unwrap().accounts.is_empty());
    assert_eq!(preview["profiles"]["updateCount"], 1);
    assert_eq!(preview["changes"]["memosMerged"], 1);
    assert_eq!(preview["workbench"]["cloudBookmarks"], 1);
    assert_eq!(preview["workbench"]["webTools"], 1);
    assert_ne!(
        b.library.read().unwrap().profiles[0].config.name,
        "Private Profile"
    );
    let id = preview["profiles"]["environments"][0]["syncUuid"]
        .as_str()
        .unwrap()
        .to_owned();
    // A metadata read failure during planning must leave both the library
    // and the preview ticket untouched. Retry without a second preview.
    let broken = b.data_dir.join("workbench_sync_state.json");
    fs::write(&broken, b"{")?;
    assert!(
        cloud_sync::run(b.clone(), Action::Restore(vec![id.clone()], true))
            .await
            .is_err()
    );
    assert!(b.library.read().unwrap().accounts.is_empty());
    assert_eq!(fs::read(&broken)?, b"{");
    fs::remove_file(broken)?;
    let commit = cloud_sync::run(b.clone(), Action::Restore(vec![id], true)).await?;
    assert_eq!(commit["vault"]["added"], 1);
    {
        let l = b.library.read().unwrap();
        let global = l.accounts.iter().find(|a| a.id == "global").unwrap();
        assert_eq!(global.profile_id, 0);
        assert_eq!(global.password, "global-test-only");
        assert_eq!(l.deleted_accounts.get("tombstone"), Some(&888888));
    }
    assert_eq!(commit["profiles"]["updatedProfiles"], 1);
    assert_eq!(commit["workbench"]["memosMerged"], 1);
    assert_eq!(
        serde_json::to_vec(&b.library.read().unwrap().profiles[0].config.fingerprint)?,
        fp
    );
    assert_eq!(commit["status"], "Committed");
    let first = objects.lock().unwrap()["manifest.json"].clone();
    let original: Value = serde_json::from_slice(&first)?;
    let path = original["snapshotPath"].as_str().unwrap();
    for mode in 1..=3 {
        faults.store(mode, std::sync::atomic::Ordering::SeqCst);
        assert!(cloud_sync::run(a.clone(), Action::Push).await.is_err());
        let map = objects.lock().unwrap();
        assert_eq!(map["manifest.json"], first);
        assert_eq!(sha(&map[path]), original["sha256"]);
    }
    // Only the uncommitted generations from the three failed PUT sequences
    // are candidates for a store-side orphan sweep.
    let orphans: Vec<_> = objects
        .lock()
        .unwrap()
        .keys()
        .filter(|key| key.starts_with("snapshots/") && key.as_str() != path)
        .cloned()
        .collect();
    assert!(orphans.len() >= 2);
    faults.store(4, std::sync::atomic::Ordering::SeqCst);
    cloud_sync::run(a.clone(), Action::Push).await?;
    faults.store(0, std::sync::atomic::Ordering::SeqCst);
    let (left, right) = tokio::join!(
        cloud_sync::run(a.clone(), Action::Push),
        cloud_sync::run(b.clone(), Action::Push)
    );
    assert!(left.is_ok() || right.is_ok());
    {
        let mut map = objects.lock().unwrap();
        let current: Value = serde_json::from_slice(&map["manifest.json"])?;
        let prior = current["previousSnapshotPath"].as_str().unwrap();
        assert_eq!(sha(&map[prior]), current["previousSha256"]);
        assert_eq!(sha(&map[path]), original["sha256"]);
        // Interrupt cleanup after just one orphan. Walk the current
        // manifest and two predecessors, including their archived copies.
        assert!(map.remove(&orphans[0]).is_some());
        assert!(map.contains_key(&orphans[1]));
        let mut generation = current.clone();
        for depth in 0..3 {
            let archive = &map[generation["manifestPath"].as_str().unwrap()];
            assert_eq!(serde_json::from_slice::<Value>(archive)?, generation);
            let body = &map[generation["snapshotPath"].as_str().unwrap()];
            assert_eq!(sha(body), generation["sha256"]);
            assert_eq!(
                body.len(),
                generation["sizeBytes"].as_u64().unwrap() as usize
            );
            if depth < 2 {
                let prev = generation["previousGeneration"].as_str().unwrap();
                generation = serde_json::from_slice(&map[&format!("manifests/{prev}.json")])?;
            }
        }
        // Even a corrupt current generation must allow explicit recovery.
        map.get_mut(current["snapshotPath"].as_str().unwrap())
            .unwrap()[0] ^= 1;
    }
    assert_eq!(
        cloud_sync::run(b.clone(), Action::Preview).await?["fallback"],
        true
    );
    {
        let mut map = objects.lock().unwrap();
        let legacy = map[path].clone();
        map.insert("vault-snapshot.lpenv".into(), legacy);
        map.insert("manifest.json".into(),serde_json::to_vec(&json!({"schema":"lumapocket.cloud.v1","snapshotSha256":original["sha256"],"sizeBytes":original["sizeBytes"],"format":"age-v1"}))?);
    }
    assert_eq!(
        cloud_sync::run(b.clone(), Action::Preview).await?["fallback"],
        false
    );
    objects
        .lock()
        .unwrap()
        .get_mut("vault-snapshot.lpenv")
        .unwrap()[0] ^= 1;
    assert!(
        cloud_sync::run(b.clone(), Action::Preview)
            .await
            .unwrap_err()
            .contains("SHA-256")
    );
    server.abort();
    drop((a, b));
    let _ = fs::remove_dir_all(root);
    Ok(())
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn webdav_dpapi_age_restore() -> SyncResult<()> {
    roundtrip("webdav").await
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s3_signed_age_restore() -> SyncResult<()> {
    roundtrip("s3").await
}
