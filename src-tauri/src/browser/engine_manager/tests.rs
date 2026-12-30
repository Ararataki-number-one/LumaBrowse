use super::catalog::builtin_catalog;
use super::download::install_from_url_async;
use super::health::{
    inspect_kernels_health, is_valid_pe_executable, repair_kernel_storage, version_is_newer,
};
use super::install::{install_from_zip, install_from_zip_inner};
use super::store::{list_installed, remove_installed, sha256_file};
use super::types::CatalogKernel;
use crate::core::vault::Result;
use crate::extensions::hub::tests::make_zip_files;
use crate::extensions::hub::unique_id;
use std::collections::BTreeMap;
use std::fs;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[test]
fn registry_proxy_requires_valid_terminated_utf16() {
    use super::catalog::registry_text;
    let data = [b'a' as u16, b'b' as u16, 0, 0];
    assert_eq!(registry_text(&data, 6).as_deref(), Some("ab"));
    for size in [0, 1, 4, 5, 8, 10, u32::MAX] {
        assert!(registry_text(&data, size).is_none());
    }
    assert!(registry_text(&[0xd800, 0], 4).is_none());
}

#[test]
fn corrupt_manifest_or_cancel_preserves_installed_kernel() -> Result<()> {
    let root = std::env::temp_dir().join(unique_id("kernel-keep"));
    let installed = root.join("engines/kernel-test");
    fs::create_dir_all(&installed)?;
    let executable = installed.join("chrome.exe");
    fs::write(&executable, b"MZ-original")?;
    let zip = root.join("new.zip");
    make_zip_files(&zip, &[("chrome.exe", b"MZ-new")])?;
    let manifest = root.join("engines/manifest.json");
    for cancel in [true, false] {
        fs::write(&manifest, if cancel { "[]" } else { "{" })?;
        let token = AtomicBool::new(false);
        let update = install_from_zip_inner(
            &root,
            "chromium",
            "kernel-test",
            "Candidate",
            "2.0",
            &zip,
            "",
            true,
            &token,
            |pct, _| {
                if cancel && pct == 92 {
                    token.store(true, Ordering::Release);
                }
            },
        );
        let message = update
            .expect_err("replacement must fail before touching the old directory")
            .to_string();
        if cancel {
            assert!(token.load(Ordering::Acquire));
            assert!(message.contains("取消"));
        } else {
            assert!(
                message.contains("EOF") || message.contains("line 1"),
                "{message}"
            );
        }
        assert_eq!(fs::read(&executable)?, b"MZ-original");
        assert_eq!(fs::read_dir(root.join("engines"))?.count(), 2);
    }
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn installs_fp_chromium_and_camoucat_variants_with_sha256() -> Result<()> {
    let root = std::env::temp_dir().join(unique_id("luma-v2-kernels"));
    fs::create_dir_all(&root)?;

    // Test Camoucat executable detection (both camoucat.exe and legacy camoufox.exe)
    let cat_zip = root.join("camoucat.zip");
    make_zip_files(&cat_zip, &[("camoucat/camoucat.exe", b"mock camoucat")])?;
    let digest = sha256_file(&cat_zip)?;
    let k1 = install_from_zip(
        &root,
        "camoucat",
        "camoucat-159.0",
        "Camoucat",
        "159.0",
        &cat_zip,
        &digest,
        |_, _| {},
    )?;
    assert!(k1.is_fingerprint_patched);
    assert!(k1.executable.ends_with("camoucat.exe"));

    // Fingerprint-Chromium detection
    let fp_zip = root.join("fp.zip");
    make_zip_files(&fp_zip, &[("bin/chrome.exe", b"mock fp chrome")])?;
    let k2 = install_from_zip(
        &root,
        "chromium",
        "fp-chromium-150.0.7871.186",
        "Fingerprint-Chromium",
        "150.0.7871.186",
        &fp_zip,
        "",
        |_, _| {},
    )?;
    assert!(k2.is_fingerprint_patched);
    assert_eq!(list_installed(&root).len(), 2);

    // Servo (Rust native rendering engine) executable detection
    let servo_zip = root.join("servo.zip");
    make_zip_files(&servo_zip, &[("servo/servoshell.exe", b"mock servo rust")])?;
    let servo_sha = sha256_file(&servo_zip)?;
    let k3 = install_from_zip(
        &root,
        "servo",
        "servo-0.9.0",
        "Servo (Rust)",
        "0.9.0",
        &servo_zip,
        &servo_sha,
        |_, _| {},
    )?;
    assert_eq!(k3.family, "servo");
    assert!(!k3.is_fingerprint_patched);
    assert!(k3.executable.ends_with("servoshell.exe"));
    assert_eq!(list_installed(&root).len(), 3);

    // Wrong SHA-256 must fail cleanly without leaving dir behind
    assert!(
        install_from_zip(
            &root,
            "chromium",
            "fp-bad",
            "Bad",
            "1",
            &fp_zip,
            &"0".repeat(64),
            |_, _| {}
        )
        .is_err()
    );
    remove_installed(&root, &k1.id)?;
    remove_installed(&root, &k2.id)?;
    remove_installed(&root, &k3.id)?;
    assert!(list_installed(&root).is_empty());
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn repair_preserves_rollback_folders_and_fails_closed_on_corrupt_catalog() -> Result<()> {
    let root = std::env::temp_dir().join(unique_id("kernel-repair-keep"));
    fs::create_dir_all(&root)?;
    let zip = root.join("kernel.zip");
    make_zip_files(&zip, &[("bin/chrome.exe", b"MZ-live")])?;
    let installed = install_from_zip(
        &root,
        "chromium",
        "kernel-test",
        "Test",
        "2.0",
        &zip,
        "",
        |_, _| {},
    )?;
    let mut active = BTreeMap::from([("chromium".into(), installed.id.clone())]);
    let base = root.join("engines");
    let backup = base.join(".removed-prior");
    let orphan = base.join(".staging-leftover");
    fs::create_dir(&backup)?;
    fs::create_dir(&orphan)?;
    fs::write(backup.join("chrome.exe"), b"MZ-original")?;
    let manifest = base.join("manifest.json");
    let bytes = fs::read(&manifest)?;
    fs::write(&manifest, b"{")?;
    assert!(repair_kernel_storage(&root, &mut active, false).is_err());
    assert_eq!(active.get("chromium"), Some(&installed.id));
    assert_eq!(fs::read(&installed.executable)?, b"MZ-live");
    assert!(orphan.is_dir());
    fs::write(&manifest, bytes)?;
    let cleaned = repair_kernel_storage(&root, &mut active, false)?;
    assert_eq!(cleaned.removed_orphan_entries, 1);
    assert!(!orphan.exists());
    assert_eq!(fs::read(backup.join("chrome.exe"))?, b"MZ-original");
    assert_eq!(active.get("chromium"), Some(&installed.id));
    fs::remove_dir_all(root)?;
    Ok(())
}

#[tokio::test]
async fn cancels_streaming_download_and_cleans_part_files() -> Result<()> {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    let root = std::env::temp_dir().join(unique_id("luma-v2-dl-cancel"));
    fs::create_dir_all(&root)?;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let srv = tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req_buf = [0u8; 512];
            let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req_buf).await;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                10 * 1024 * 1024
            );
            let _ = sock.write_all(header.as_bytes()).await;
            let chunk = vec![0x42u8; 32 * 1024];
            for _ in 0..40 {
                if sock.write_all(&chunk).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
        }
    });

    let item = CatalogKernel {
        id: "fp-chromium-cancel-test".into(),
        family: "chromium".into(),
        name: "Cancel Test".into(),
        version: "148.0".into(),
        url: format!("http://127.0.0.1:{port}/slow.zip"),
        sha256: String::new(),
        size_hint: "10 MiB".into(),
        notes: String::new(),
        recommended: false,
        source: "test".into(),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_trigger = cancel.clone();
    let saw_progress = Arc::new(AtomicBool::new(false));
    let saw_progress_cb = saw_progress.clone();
    let res = install_from_url_async(&root, &item, cancel, move |prog| {
        if prog.downloaded_bytes > 0 {
            saw_progress_cb.store(true, Ordering::Release);
            cancel_trigger.store(true, Ordering::Release);
        }
    })
    .await;
    assert!(res.is_err());
    assert!(res.unwrap_err().to_string().contains("取消"));
    assert!(saw_progress.load(Ordering::Acquire));

    // Verify zero staging/.part remnants left inside engines/
    let engines_dir = root.join("engines");
    let leftovers: Vec<_> = fs::read_dir(&engines_dir)?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".staging"))
        .collect();
    assert!(leftovers.is_empty(), "leftover staging dirs: {leftovers:?}");
    srv.abort();
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn health_inspection_and_storage_repair_catch_corrupt_servo_and_orphans() -> Result<()> {
    let root = std::env::temp_dir().join(unique_id("luma-v2-kernel-health"));
    fs::create_dir_all(&root)?;

    // Install a valid MZ PE Servo 0.9.0 kernel
    let servo_zip = root.join("servo.zip");
    make_zip_files(&servo_zip, &[("servo/servoshell.exe", b"MZ-servo-0.9.0")])?;
    let installed = install_from_zip(
        &root,
        "servo",
        "servo-0.9.0-unit-test",
        "Servo (Rust)",
        "0.9.0",
        &servo_zip,
        "",
        |_, _| {},
    )?;

    let mut active = BTreeMap::new();
    active.insert("servo".into(), installed.id.clone());

    // Newer catalog version 0.10.0 should report update_available
    let mut catalog = builtin_catalog();
    if let Some(s) = catalog.iter_mut().find(|c| c.family == "servo") {
        s.id = "servo-0.10.0".into();
        s.version = "0.10.0".into();
    }
    let report_ok = inspect_kernels_health(&root, &active, &catalog);
    assert_eq!(report_ok.total_installed, 1);
    assert_eq!(report_ok.healthy_count, 1);
    assert_eq!(report_ok.broken_count, 0);
    assert_eq!(report_ok.updates_available, 1);
    assert!(report_ok.items[0].update_available);
    assert_eq!(report_ok.items[0].latest_version.as_deref(), Some("0.10.0"));

    // Corrupt servoshell.exe to 0 bytes + leave an orphan .staging directory
    fs::write(&installed.executable, b"")?;
    let orphan_dir = root.join("engines").join(".staging-abandoned-test");
    fs::create_dir_all(&orphan_dir)?;
    fs::write(orphan_dir.join("package.zip.part"), vec![0xAAu8; 4096])?;

    let report_broken = inspect_kernels_health(&root, &active, &catalog);
    assert_eq!(report_broken.healthy_count, 0);
    assert_eq!(report_broken.broken_count, 1);
    assert_eq!(report_broken.orphan_temp_count, 1);
    assert!(report_broken.orphan_temp_bytes >= 4096);
    assert!(
        report_broken
            .broken_active_families
            .contains(&"servo".to_owned())
    );
    assert!(!report_broken.items[0].healthy);
    assert!(
        report_broken.items[0]
            .issues
            .iter()
            .any(|s| s.contains("为空"))
    );

    // Atomic in-place repair via replace_existing restores health without losing ID
    let repaired = install_from_zip_inner(
        &root,
        "servo",
        "servo-0.9.0-unit-test",
        "Servo (Rust)",
        "0.9.0",
        &servo_zip,
        "",
        true,
        &AtomicBool::new(false),
        |_, _| {},
    )?;
    assert!(is_valid_pe_executable(Path::new(&repaired.executable)));

    // Corrupt again, then run repair_kernel_storage to prune broken entry + clean orphan + fix active map
    fs::write(&repaired.executable, b"NOT-A-PE")?;
    let fix = repair_kernel_storage(&root, &mut active, false)?;
    assert_eq!(fix.removed_orphan_entries, 1);
    assert_eq!(fix.pruned_manifest_entries, 1);
    assert!(fix.cleared_active_families.contains(&"servo".to_owned()));
    assert_ne!(
        active.get("servo").map(String::as_str),
        Some("servo-0.9.0-unit-test")
    );
    assert_eq!(fix.remaining_installed, 0);
    assert!(!orphan_dir.exists());

    assert!(version_is_newer("0.10.0", "0.9.0"));
    assert!(!version_is_newer("0.9.0", "0.9.0"));
    assert!(!version_is_newer("0.8.9", "0.9.0"));
    assert!(version_is_newer("151.0.8000.1", "148.0.7778.215"));
    let _ = fs::remove_dir_all(&root);
    Ok(())
}
