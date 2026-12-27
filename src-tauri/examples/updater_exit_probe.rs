#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! End-to-end exit update in a disposable copy. Never executes a downloaded binary.
use lumabrowse_lib::updater::UpdaterManager;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
use std::{
    fs,
    io::{Cursor, Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use zip::write::SimpleFileOptions;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const NAMES: [&str; 3] = ["LumaBrowse.exe", "lumactl.exe", "WebView2Loader.dll"];
fn package() -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut checks = String::new();
    for name in NAMES {
        let bytes = format!("fixture-new-{name}");
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(bytes.as_bytes())?;
        checks += &format!("{:x}  {name}\n", Sha256::digest(bytes.as_bytes()))
    }
    zip.start_file("SHA256SUMS.txt", SimpleFileOptions::default())?;
    zip.write_all(checks.as_bytes())?;
    Ok(zip.finish()?.into_inner())
}
async fn worker() -> Result<()> {
    let dir = std::env::current_dir()?;
    if !dir.starts_with(std::env::temp_dir())
        || !dir
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("luma-updater-exit-"))
        || !dir.join("fixture").exists()
    {
        return Err("not an isolated fixture".into());
    }
    let manager = UpdaterManager::new();
    let data = dir.join("data");
    let install = dir.join("portable");
    manager.check_now().await?;
    let staged = manager.download_and_stage(&data, None).await?;
    assert!(!manager.install_pending(&data, &install, false)?);
    manager.set_install_on_exit(true);
    fs::write(staged.join("extra.bin"), b"unexpected")?;
    assert!(manager.install_pending(&data, &install, false).is_err());
    fs::remove_file(staged.join("extra.bin"))?;
    let manifest = staged.join("SHA256SUMS.txt");
    let original = fs::read(&manifest)?;
    let mut changed = original.clone();
    changed.push(b'\n');
    fs::write(&manifest, &changed)?;
    assert!(manager.install_pending(&data, &install, false).is_err());
    fs::write(&manifest, original)?;
    assert!(manager.install_pending(&data, &install, false)?);
    assert!(!manager.install_pending(&data, &install, false)?);
    Ok(())
}
fn verify(rollback: bool) -> Result<()> {
    let dir = std::env::temp_dir().join(format!("luma-updater-exit-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir)?;
    let install = dir.join("portable");
    fs::create_dir(&install)?;
    fs::write(dir.join("fixture"), b"fixture")?;
    for name in NAMES {
        fs::write(install.join(name), format!("fixture-old-{name}"))?;
    }
    fs::write(install.join("private-notes.old"), b"untouched")?;
    let held = if rollback {
        Some(
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(install.join("WebView2Loader.dll"))?,
        )
    } else {
        None
    };
    let http = TcpListener::bind(("127.0.0.1", 0))?;
    let base = format!("http://{}", http.local_addr()?);
    let zip = package()?;
    let manifest = serde_json::to_vec(
        &json!({"version":"99.0.0","tag":"v99.0.0","publishedAt":"2026-01-01T00:00:00Z","notes":"fixture","downloadUrl":format!("{base}/test.zip"),"sha256":format!("{:x}",Sha256::digest(&zip)),"sizeBytes":zip.len()}),
    )?;
    let server = thread::spawn(move || -> Result<()> {
        for data in [manifest, zip] {
            let (mut stream, _) = http.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut buf = [0; 4096];
            let _n = stream.read(&mut buf)?;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                data.len()
            )?;
            stream.write_all(&data)?;
        }
        Ok(())
    });
    let status = Command::new(std::env::current_exe()?)
        .arg("--worker")
        .current_dir(&dir)
        .env("LUMA_TEST_BACKGROUND", "1")
        .env(
            "LUMA_TEST_UPDATE_MANIFEST_URL",
            format!("{base}/latest.json"),
        )
        .stdin(Stdio::null())
        .creation_flags(0x08000000)
        .status()?;
    if !status.success() {
        return Err("worker failed".into());
    }
    server.join().map_err(|_| "server failed")??;
    let deadline = Instant::now() + Duration::from_secs(40);
    let updates = dir.join("data/updates");
    let marker = updates.join("last-install-status.txt");
    let receipt = loop {
        if let Ok(text) = fs::read_to_string(&marker)
            && !text.is_empty()
        {
            break text;
        }
        if Instant::now() >= deadline {
            return Err("swap helper timed out".into());
        }
        thread::sleep(Duration::from_millis(100));
    };
    drop(held);
    assert_eq!(
        receipt.trim(),
        if rollback { "rolled_back" } else { "installed" }
    );
    let label = if rollback { "old" } else { "new" };
    for name in NAMES {
        assert_eq!(
            fs::read_to_string(install.join(name))?,
            format!("fixture-{label}-{name}")
        )
    }
    assert_eq!(fs::read(install.join("private-notes.old"))?, b"untouched");
    // Rollback is recorded before the helper's finally block removes its temporary files.
    let cleanup_deadline = Instant::now() + Duration::from_secs(5);
    while fs::read_dir(&install)?
        .flatten()
        .any(|e| e.path().extension().is_some_and(|s| s == "part"))
    {
        if Instant::now() >= cleanup_deadline {
            return Err("temporary files not cleaned after rollback".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    // The hidden helper may still hold its current directory for several milliseconds after its receipt.
    for _ in 0..50 {
        match fs::remove_dir_all(&dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if matches!(e.raw_os_error(), Some(32 | 145 | 5)) => {
                thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e.into()),
        }
    }
    fs::remove_dir_all(&dir)?;
    Ok(())
}
#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--worker") {
        return worker().await;
    }
    verify(false)?;
    verify(true)?;
    println!(
        "{}",
        json!({"verifiedDownload":true,"exitSwap":true,"rollback":true,"relaunch":false,"unrelatedOldPreserved":true,"extraRejected":true,"changedManifestRejected":true})
    );
    Ok(())
}
