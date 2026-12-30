use super::{
    archive::extract_update_zip_safe,
    download::download_and_verify_update,
    manager::UpdaterManager,
    swap::{apply_staged_files_atomic, is_dir_writable},
    types::UpdateManifest,
};
use crate::core::Result;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn fixture(port: u16) -> UpdateManifest {
    UpdateManifest {
        version: "90.0.1".into(),
        tag: "v90.0.1".into(),
        notes: String::new(),
        published_at: String::new(),
        download_url: format!("http://127.0.0.1:{port}/portable.zip"),
        size_bytes: 64,
        sha256: "a".repeat(64),
    }
}

#[test]
fn same_version_changed_digest_invalidates_pending_install() {
    let manager = UpdaterManager::new();
    let mut state = manager.inner.lock().unwrap();
    let mut manifest = fixture(12042);
    state.available_update = Some(manifest.clone());
    state.staged_path = Some("only-in-memory".into());
    state.staged_version = Some(manifest.version.clone());
    state.staged_digest = Some("b".repeat(64));
    state.install_on_exit = true;
    state.accept_manifest(manifest.clone(), true);
    assert_eq!(state.download_state, "ready");
    manifest.sha256 = "d".repeat(64);
    state.accept_manifest(manifest, true);
    assert_eq!(state.download_state, "idle");
    assert!(!state.install_on_exit);
    assert!(state.staged_path.is_none() && state.staged_digest.is_none());
}

#[tokio::test]
async fn stalled_update_cancels_without_waiting_for_another_chunk() -> Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        let mut data = [0; 4096];
        socket.read_exact(&mut data[..1]).await?;
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 64\r\nConnection: close\r\n\r\nX")
            .await?;
        tokio::time::sleep(Duration::from_millis(180)).await;
        stop.store(true, Ordering::Release);
        // Leave the HTTP response deliberately incomplete until the client cancels.
        loop {
            if socket.read(&mut data).await? == 0 {
                break;
            }
        }
        Ok::<(), std::io::Error>(())
    });
    let result = tokio::time::timeout(
        Duration::from_secs(8),
        download_and_verify_update(&root, &fixture(port), true, cancel, |_| {}),
    )
    .await;
    server.abort();
    let _ = server.await;
    let err = result?.expect_err("stream unexpectedly completed");
    assert_eq!(err.to_string(), "CANCELLED");
    assert_eq!(fs::read_dir(root.join("updates/staging"))?.count(), 0);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn probe_and_extractor_leave_existing_paths_untouched() -> Result<()> {
    use std::io::Write;
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root)?;
    let marker = root.join(format!(".luma-write-probe-{}.tmp", std::process::id()));
    fs::write(&marker, b"preserve")?;
    assert!(is_dir_writable(&root));
    assert_eq!(fs::read(&marker)?, b"preserve");
    let stage = root.join("stage");
    fs::create_dir(&stage)?;
    let original = stage.join("original");
    fs::write(&original, b"unchanged")?;
    let path = root.join("fixture.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create_new(&path)?);
    writer.start_file("ordinary", zip::write::SimpleFileOptions::default())?;
    writer.write_all(b"data")?;
    drop(writer.finish()?);
    assert!(extract_update_zip_safe(&path, &stage).is_err());
    assert_eq!(fs::read(&original)?, b"unchanged");
    let install = root.join("install");
    fs::create_dir(&install)?;
    assert!(apply_staged_files_atomic(&install, &stage).is_err());
    assert_eq!(fs::read_dir(install)?.count(), 0);
    fs::remove_dir_all(root)?;
    Ok(())
}
