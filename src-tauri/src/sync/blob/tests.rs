use super::files::{TransferKey, publish_part};
use super::protocol::read_bounded_json;
use super::{
    ALPN_BLOB, BlobPullRequest, BlobPullResponse, BlobService, BlobTicket, BlobTicketStore,
    compute_file_sha256, pull_blob_from_peer, pull_blob_task, sanitize_received_filename,
};
use crate::sync::node::{SyncResult, write_json_frame};
use std::{fs, sync::Arc, time::Duration};

use crate::sync::node::{CLOSE_CODE_UNTRUSTED, PairRequest, SyncNode, SyncNodeConfig, client_pair};
use iroh::endpoint::ConnectionError;

#[test]
fn same_second_rewrite_invalidates_cached_digest_and_ticket() -> SyncResult<()> {
    use std::time::UNIX_EPOCH;
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&root)?;
    let path = root.join("ticket.bin");
    let write = |data: &[u8], subsec: u64| -> SyncResult<()> {
        fs::write(&path, data)?;
        let time = UNIX_EPOCH + Duration::from_secs(1_740_000_000) + Duration::from_millis(subsec);
        fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(time)?;
        Ok(())
    };
    let store = BlobTicketStore::new();
    write(b"old", 100)?;
    let first = store.mint_ticket("local-test", &path)?;
    write(b"new", 700)?;
    let next = store.mint_ticket("local-test", &path)?;
    assert_ne!(first.sha256, next.sha256);
    assert_ne!(first.ticket_id, next.ticket_id);
    let flag = std::sync::atomic::AtomicBool::new(false);
    assert!(store.open_ticket_file(&first, &flag).is_err());
    drop(store.open_ticket_file(&next, &flag)?);
    let cancel = std::sync::atomic::AtomicBool::new(true);
    assert!(store.open_ticket_file(&next, &cancel).is_err());
    write(b"alt", 700)?;
    assert!(store.open_ticket_file(&next, &flag).is_err());
    let fresh = store.mint_ticket("local-test", &path)?;
    assert_ne!(fresh.sha256, next.sha256);
    let mut handle = store.open_ticket_file(&fresh, &flag)?;
    let mut payload = Vec::new();
    std::io::Read::read_to_end(&mut handle, &mut payload)?;
    assert_eq!(payload, b"alt");
    drop(handle);
    store.revoke_peer("local-test");
    assert!(
        store
            .validate_ticket(&next.ticket_id, "local-test")
            .is_err()
    );
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn long_transfer_paths_preserve_existing_files() -> SyncResult<()> {
    use std::os::windows::ffi::OsStrExt;
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let dir = root.join("a".repeat(110)).join("b".repeat(110));
    fs::create_dir_all(&dir)?;
    let part = dir.join(format!(".{}.luma.part", "1".repeat(64)));
    let existing = dir.join("report.bin");
    assert!(part.as_os_str().encode_wide().count() > 260);
    fs::write(&existing, b"keep")?;
    fs::write(&part, b"new")?;
    let published = publish_part(&part, &dir, "report.bin")?;
    assert_eq!(published, dir.join("report (1).bin"));
    assert_eq!(fs::read(published)?, b"new");
    assert_eq!(fs::read(existing)?, b"keep");
    assert!(!part.exists());
    fs::remove_dir_all(root)?;
    Ok(())
}

#[tokio::test]
async fn completed_download_rechecks_owner_scope_and_original_content() -> SyncResult<()> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root)?;
    let path = root.join("remote.dat");
    fs::write(&path, b"first")?;
    let timestamp = fs::metadata(&path)?.modified()?;
    let store = BlobTicketStore::new();
    let enabled = Arc::new(AtomicBool::new(true));
    let current = enabled.clone();
    // History restored without a runtime completion cannot authorize a file.
    assert!(store.download_ticket("task", "peer", &path).is_err());
    store
        .bind_download(
            "task",
            "peer",
            &path,
            5,
            Arc::new(move || current.load(Ordering::Acquire)),
        )
        .await?;
    assert!(store.download_ticket("task", "other", &path).is_err());
    assert!(store.download_ticket("other", "peer", &path).is_err());
    let t = store.download_ticket("task", "peer", &path)?;
    let ordinary = store.mint_ticket("peer", &path)?;
    assert_ne!(ordinary.ticket_id, t.ticket_id);
    let cancel = AtomicBool::new(false);
    drop(store.open_ticket_file(&t, &cancel)?);
    enabled.store(false, Ordering::Release);
    assert!(store.validate_ticket(&t.ticket_id, "peer").is_err());
    assert!(store.download_ticket("task", "peer", &path).is_err());
    enabled.store(true, Ordering::Release);
    fs::write(&path, b"changed")?;
    assert!(store.download_ticket("task", "peer", &path).is_err());
    fs::write(&path, b"wrong")?;
    fs::File::options()
        .write(true)
        .open(&path)?
        .set_modified(timestamp)?;
    let renewed = store.download_ticket("task", "peer", &path)?;
    assert_eq!(renewed.sha256, t.sha256);
    assert!(store.open_ticket_file(&renewed, &cancel).is_err());
    store.revoke_peer("peer");
    assert!(store.download_ticket("task", "peer", &path).is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn sanitize_filename_blocks_traversal_and_windows_reserved_names() {
    assert_eq!(sanitize_received_filename("../../evil.exe"), "evil.exe");
    assert_eq!(
        sanitize_received_filename(r"..\..\Windows\System32\calc.exe"),
        "calc.exe"
    );
    assert_eq!(sanitize_received_filename(".."), "shared-file.bin");
    assert_eq!(sanitize_received_filename("../.."), "shared-file.bin");
    assert_eq!(sanitize_received_filename("."), "shared-file.bin");
    assert_eq!(sanitize_received_filename("   "), "shared-file.bin");
    for reserved in [
        "CON", "con.txt", "NUL", "nul.bin", "PRN", "prn.pdf", "AUX", "COM1", "com1.exe",
        "LPT9.log", "CONIN$",
    ] {
        assert_eq!(
            sanitize_received_filename(reserved),
            "shared-file.bin",
            "reserved Windows device name `{reserved}` must fall back cleanly"
        );
    }
    assert_eq!(
        sanitize_received_filename("季度报告:2026*final?.pdf"),
        "季度报告_2026_final_.pdf"
    );
}

#[tokio::test]
async fn two_node_blob_alpn_trust_gate_ticket_validation_full_and_resumed_transfer()
-> SyncResult<()> {
    let base_dir = std::env::temp_dir().join(format!(
        "lumabrowse-blob-alpn-test-{}",
        uuid::Uuid::new_v4()
    ));
    let sync_a = base_dir.join("sync-a");
    let sync_b = base_dir.join("sync-b");
    let sync_c = base_dir.join("sync-c");
    let src_dir = base_dir.join("src");
    let dst_dir = base_dir.join("dst");
    fs::create_dir_all(&src_dir)?;
    fs::create_dir_all(&dst_dir)?;

    // Create a 300 KiB deterministic payload (> 4 chunks)
    let payload: Vec<u8> = (0..(300 * 1024usize))
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 3)) & 0xff) as u8)
        .collect();
    let src_file = src_dir.join("demo-video.mp4");
    fs::write(&src_file, &payload)?;
    let (_, expected_sha) = compute_file_sha256(&src_file)?;

    let store = Arc::new(BlobTicketStore::new());
    let blob_svc = BlobService::new(store.clone());

    let mut cfg_a = SyncNodeConfig::loopback(sync_a.clone(), "Host-Blob");
    cfg_a.pair_confirm = Some(Arc::new(|_| Box::pin(async { true })));
    cfg_a.blob_handler = Some(Arc::new(move |remote_id, conn| {
        let svc = blob_svc.clone();
        Box::pin(async move { svc.handle_connection(remote_id, conn).await })
    }));
    let node_a = SyncNode::start(cfg_a).await?;
    let node_b = SyncNode::start(SyncNodeConfig::loopback(sync_b.clone(), "Peer-B")).await?;
    let node_c = SyncNode::start(SyncNodeConfig::loopback(sync_c.clone(), "Peer-C")).await?;
    let host_addr = node_a.local_endpoint_addr();

    // 1. Untrusted peer B on /lumapocket/blob/1 MUST be rejected with QUIC close 403!
    let untrusted_res = tokio::time::timeout(
        Duration::from_secs(10),
        node_b.endpoint().connect(host_addr.clone(), ALPN_BLOB),
    )
    .await
    .expect("connect should not hang");
    match untrusted_res {
        Err(_) => {}
        Ok(conn) => {
            if let Ok((mut send, mut recv)) = conn.open_bi().await {
                let _ = write_json_frame(
                    &mut send,
                    &BlobPullRequest {
                        ticket_id: "fake".into(),
                        offset: 0,
                    },
                )
                .await;
                let _ = send.finish();
                assert!(
                    read_bounded_json::<BlobPullResponse>(&mut recv)
                        .await
                        .is_err()
                );
            }
            let reason = tokio::time::timeout(Duration::from_secs(5), conn.closed())
                .await
                .expect("rejected blob connection must close promptly");
            match reason {
                ConnectionError::ApplicationClosed(close) => {
                    assert_eq!(
                        close.error_code.into_inner(),
                        u64::from(CLOSE_CODE_UNTRUSTED)
                    );
                }
                other => panic!("expected ApplicationClosed(403), got {other:?}"),
            }
        }
    }

    // Pair B -> A and C -> A
    for (peer, name) in [(&node_b, "Phone-B"), (&node_c, "Phone-C")] {
        let sess = node_a.start_pairing_session()?;
        let pr = client_pair(
            peer.endpoint(),
            host_addr.clone(),
            &PairRequest {
                code: sess.code,
                name: name.into(),
                platform: "android".into(),
                relay_url: None,
                addrs: Vec::new(),
            },
        )
        .await?;
        assert!(pr.ok);
    }

    // 2. Wrong ticketId rejected
    let wrong_res = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr.clone(),
        "non-existent-ticket-id",
        &dst_dir,
        "bad.mp4",
        None,
        None,
        |_| {},
    )
    .await;
    assert!(wrong_res.is_err());
    assert!(
        wrong_res
            .unwrap_err()
            .to_string()
            .contains("ticket_not_found")
    );

    // 3. Expired ticketId rejected
    let expired_ticket_id = uuid::Uuid::new_v4().to_string();
    store.insert_raw_ticket_for_test(BlobTicket {
        ticket_id: expired_ticket_id.clone(),
        allowed_peer_node_id: node_b.node_id().to_string(),
        file_path: fs::canonicalize(&src_file)?,
        file_name: "demo-video.mp4".into(),
        size_bytes: payload.len() as u64,
        sha256: expected_sha.clone(),
        mime: "video/mp4".into(),
        created_at_sec: 1,
        expires_at_sec: 2, // definitely expired
    });
    let exp_res = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr.clone(),
        &expired_ticket_id,
        &dst_dir,
        "expired.mp4",
        None,
        None,
        |_| {},
    )
    .await;
    assert!(exp_res.is_err());
    assert!(exp_res.unwrap_err().to_string().contains("ticket_expired"));

    // 4. Ticket bound to Peer B MUST be rejected when requested by Peer C!
    let ticket_for_b = store.mint_ticket(&node_b.node_id().to_string(), &src_file)?;
    let wrong_peer_res = pull_blob_from_peer(
        node_c.endpoint(),
        host_addr.clone(),
        &ticket_for_b.ticket_id,
        &dst_dir,
        "stolen.mp4",
        None,
        None,
        |_| {},
    )
    .await;
    assert!(wrong_peer_res.is_err());
    assert!(
        wrong_peer_res
            .unwrap_err()
            .to_string()
            .contains("peer_mismatch")
    );

    // 5. Full stream from offset 0 -> byte-for-byte & SHA-256 verified!
    let full_res = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr.clone(),
        &ticket_for_b.ticket_id,
        &dst_dir,
        "demo-video.mp4",
        Some(&expected_sha),
        None,
        |_| {},
    )
    .await?;
    assert_eq!(full_res.resumed_from_offset, 0);
    assert_eq!(full_res.size_bytes as usize, payload.len());
    assert_eq!(full_res.sha256, expected_sha);
    assert_eq!(fs::read(&full_res.saved_path)?, payload);

    // 6. Resumed transfer from offset > 0 (pre-populate first 100 KiB in .luma.part)!
    let resume_offset = 100 * 1024usize;
    let part_resume = TransferKey::new(
        host_addr.id,
        "resumed-video.mp4",
        Some(&expected_sha),
        &ticket_for_b.ticket_id,
    )
    .part(&dst_dir);
    fs::write(&part_resume, &payload[..resume_offset])?;
    let resume_res = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr.clone(),
        &ticket_for_b.ticket_id,
        &dst_dir,
        "resumed-video.mp4",
        Some(&expected_sha),
        None,
        |_| {},
    )
    .await?;
    assert_eq!(resume_res.resumed_from_offset as usize, resume_offset);
    assert_eq!(resume_res.size_bytes as usize, payload.len());
    assert_eq!(resume_res.sha256, expected_sha);
    assert_eq!(fs::read(&resume_res.saved_path)?, payload);
    assert!(!part_resume.exists());

    // 7. Oversized stale .luma.part automatically resets offset to 0 and succeeds!
    let oversized_part = TransferKey::new(
        host_addr.id,
        "reset-video.mp4",
        Some(&expected_sha),
        &ticket_for_b.ticket_id,
    )
    .part(&dst_dir);
    fs::write(&oversized_part, vec![0xEEu8; payload.len() + 4096])?;
    let reset_res = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr.clone(),
        &ticket_for_b.ticket_id,
        &dst_dir,
        "reset-video.mp4",
        Some(&expected_sha),
        None,
        |_| {},
    )
    .await?;
    assert_eq!(reset_res.resumed_from_offset, 0);
    assert_eq!(reset_res.sha256, expected_sha);
    assert_eq!(fs::read(&reset_res.saved_path)?, payload);

    // 8. Auto-dedup filename `(1)` when destination already exists!
    let dedup_res = pull_blob_from_peer(
        node_b.endpoint(),
        host_addr.clone(),
        &ticket_for_b.ticket_id,
        &dst_dir,
        "demo-video.mp4",
        Some(&expected_sha),
        None,
        |_| {},
    )
    .await?;
    assert_eq!(dedup_res.file_name, "demo-video (1).mp4");
    assert_eq!(fs::read(&dedup_res.saved_path)?, payload);

    let second = base_dir.join("second.bin");
    fs::write(&second, b"distinct")?;
    let other = store.mint_ticket(&node_b.node_id().to_string(), &second)?;
    let mismatch = pull_blob_task(
        node_b.endpoint(),
        host_addr.clone(),
        &other.ticket_id,
        &dst_dir,
        "invalid-size.bin",
        Some(&other.sha256),
        Some(other.size_bytes + 1),
        None,
        "different-size",
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(mismatch.to_string().contains("sizeBytes"));
    assert!(!dst_dir.join("invalid-size.bin").exists());
    let (a, b) = tokio::try_join!(
        pull_blob_task(
            node_b.endpoint(),
            host_addr.clone(),
            &ticket_for_b.ticket_id,
            &dst_dir,
            "same.bin",
            Some(&expected_sha),
            Some(payload.len() as u64),
            None,
            "a",
            |_| {}
        ),
        pull_blob_task(
            node_b.endpoint(),
            host_addr.clone(),
            &other.ticket_id,
            &dst_dir,
            "same.bin",
            Some(&other.sha256),
            Some(other.size_bytes),
            None,
            "b",
            |_| {}
        )
    )?;
    assert_ne!(a.saved_path, b.saved_path);
    assert_eq!(fs::read(a.saved_path)?, payload);
    assert_eq!(fs::read(b.saved_path)?, b"distinct");
    node_c.shutdown().await;
    node_b.shutdown().await;
    node_a.shutdown().await;
    let _ = fs::remove_dir_all(&base_dir);
    Ok(())
}
