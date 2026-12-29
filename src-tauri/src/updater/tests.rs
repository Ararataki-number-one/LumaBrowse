use super::archive::extract_update_zip_safe;
use super::download::download_and_verify_update;
use super::helper::APPLY_UPDATE_PS1;
use super::helper::verify_pending;
use super::integrity::sha256_file;
use super::manager::UpdaterManager;
use super::manifest::fetch_update_manifest;
use super::policy::validate_update_url;
use super::swap::apply_staged_files_atomic;
use super::swap::apply_staged_files_atomic_with_hook;
use super::types::FALLBACK_GITHUB_RELEASE_URL;
use super::types::PRIMARY_MANIFEST_URL;
use super::types::UpdateManifest;
use super::version::compare_semver;
use crate::core::vault::Result;
use serde_json::Value;
use sha2::Digest;
use sha2::Sha256;
use std::cmp::Ordering as CmpOrdering;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use std::io::{BufRead, BufReader as StdBufReader};
use std::net::TcpListener;
use zip::write::SimpleFileOptions;

fn temp_test_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "luma-updater-test-{prefix}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    let d = h.finalize();
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for b in d {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn build_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let cursor = std::io::Cursor::new(Vec::new());
    let mut zw = zip::ZipWriter::new(cursor);
    let opts = SimpleFileOptions::default();
    for (name, bytes) in entries {
        zw.start_file(*name, opts).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn build_valid_portable_zip(nested_dir: Option<&str>, tamper_exe_in_zip: bool) -> Vec<u8> {
    let exe_bytes = b"MZ-FAKE-LUMABROWSE-V330-BINARY-CONTENT";
    let ctl_bytes = b"MZ-FAKE-LUMACTL-V330-BINARY-CONTENT";
    let wv_bytes = b"MZ-FAKE-WEBVIEW2LOADER-V330-DLL";
    let lic_bytes = b"MIT License LumaBrowse";

    let sums = format!(
        "{}  LumaBrowse.exe\n{}  lumactl.exe\n{}  WebView2Loader.dll\n{}  LICENSE.txt\n",
        sha256_bytes(exe_bytes),
        sha256_bytes(ctl_bytes),
        sha256_bytes(wv_bytes),
        sha256_bytes(lic_bytes),
    );

    let actual_exe: &[u8] = if tamper_exe_in_zip {
        b"MZ-TAMPERED-EVIL-BINARY-PAYLOAD-999999"
    } else {
        exe_bytes
    };

    let prefix = nested_dir.map(|d| format!("{d}/")).unwrap_or_default();
    let p_exe = format!("{prefix}LumaBrowse.exe");
    let p_ctl = format!("{prefix}lumactl.exe");
    let p_wv = format!("{prefix}WebView2Loader.dll");
    let p_lic = format!("{prefix}LICENSE.txt");
    let p_sums = format!("{prefix}SHA256SUMS.txt");

    build_test_zip(&[
        (&p_exe, actual_exe),
        (&p_ctl, ctl_bytes),
        (&p_wv, wv_bytes),
        (&p_lic, lic_bytes),
        (&p_sums, sums.as_bytes()),
    ])
}

type MockRoute = (String, u16, Vec<(String, String)>, Vec<u8>);

fn spawn_mock_http_server(routes: Vec<MockRoute>) -> (u16, Arc<AtomicBool>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();

    std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    let mut reader = StdBufReader::new(stream.try_clone().unwrap());
                    let mut req_line = String::new();
                    let _ = reader.read_line(&mut req_line);
                    // Drain headers
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" || h == "\n" {
                            break;
                        }
                    }
                    let req_path = req_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    if let Some((_, status, headers, body)) =
                        routes.iter().find(|(p, _, _, _)| *p == req_path)
                    {
                        let mut head = format!(
                            "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n",
                            body.len()
                        );
                        for (k, v) in headers {
                            head.push_str(&format!("{k}: {v}\r\n"));
                        }
                        head.push_str("\r\n");
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(body);
                        let _ = stream.flush();
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found",
                        );
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    (port, stop)
}

#[test]
fn semver_comparison_handles_numeric_v_prefix_and_prerelease() {
    assert_eq!(compare_semver("3.2.0", "3.1.0"), CmpOrdering::Greater);
    assert_eq!(compare_semver("3.10.0", "3.2.0"), CmpOrdering::Greater);
    assert_eq!(compare_semver("v3.2.0", "3.2.0"), CmpOrdering::Equal);
    assert_eq!(compare_semver("V3.2.0", "v3.2.0"), CmpOrdering::Equal);
    assert_eq!(
        compare_semver("3.3.0-preview", "3.2.0"),
        CmpOrdering::Greater
    );
    assert_eq!(
        compare_semver("3.3.0", "3.3.0-preview"),
        CmpOrdering::Greater
    );
    assert_eq!(
        compare_semver("3.3.0-beta.2", "3.3.0-beta.10"),
        CmpOrdering::Less
    );
    assert_eq!(compare_semver("3.1.9", "3.2.0"), CmpOrdering::Less);
}

#[test]
fn url_whitelist_allows_official_https_and_blocks_spoofed_or_http() {
    // Allowed official production URLs
    assert!(validate_update_url(PRIMARY_MANIFEST_URL, false).is_ok());
    assert!(validate_update_url(FALLBACK_GITHUB_RELEASE_URL, false).is_ok());
    assert!(
        validate_update_url(
            "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.2.0/LumaBrowse-v3.2.0-Windows-x64.zip",
            false
        )
        .is_ok()
    );
    assert!(
        validate_update_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123",
            false
        )
        .is_ok()
    );
    assert!(
        validate_update_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/456",
            false
        )
        .is_ok()
    );

    // Blocked in production
    assert!(
        validate_update_url(
            "http://github.com/Ararataki-number-one/LumaBrowse/releases/latest",
            false
        )
        .is_err()
    );
    assert!(validate_update_url("http://127.0.0.1:8080/latest.json", false).is_err());
    assert!(
        validate_update_url(
            "https://github.com/evil/repo/releases/download/v1/x.zip",
            false
        )
        .is_err()
    );
    assert!(
        validate_update_url(
            "https://raw.githubusercontent.com/evil/LumaBrowse/main/latest.json",
            false
        )
        .is_err()
    );
    assert!(validate_update_url("https://evil.com/LumaBrowse.zip", false).is_err());
    assert!(
        validate_update_url(
            "https://github.com.evil.com/Ararataki-number-one/LumaBrowse/a.zip",
            false
        )
        .is_err()
    );
    assert!(
        validate_update_url(
            "https://github.com/Ararataki-number-one/LumaBrowse/../../evil/repo/a.zip",
            false
        )
        .is_err()
    );

    // Loopback test mode ONLY permits http://127.0.0.1:<port>
    assert!(validate_update_url("http://127.0.0.1:18888/latest.json", true).is_ok());
    assert!(validate_update_url("http://evil.com/latest.json", true).is_err());
}

#[tokio::test]
async fn updater_does_not_starve_reactor() -> Result<()> {
    let large = std::env::var_os("LUMA_PERF_RUST").is_some();
    let mut exe = vec![
        0u8;
        if large {
            100 * 1024 * 1024
        } else {
            1024 * 1024
        }
    ];
    getrandom::fill(&mut exe).map_err(|_| "fixture")?;
    let sums = format!(
        "{}  LumaBrowse.exe\n{}  lumactl.exe\n{}  WebView2Loader.dll\n",
        sha256_bytes(&exe),
        sha256_bytes(b"ctl"),
        sha256_bytes(b"dll")
    );
    let zip = build_test_zip(&[
        ("LumaBrowse.exe", &exe),
        ("lumactl.exe", b"ctl"),
        ("WebView2Loader.dll", b"dll"),
        ("SHA256SUMS.txt", sums.as_bytes()),
    ]);
    drop(exe);
    let hash = sha256_bytes(&zip);
    let len = zip.len() as u64;
    let (port, stop) = spawn_mock_http_server(vec![("/test.zip".into(), 200, vec![], zip)]);
    let root = temp_test_dir("reactor");
    let manifest = UpdateManifest {
        version: "9.1.2".into(),
        tag: "v9.1.2".into(),
        published_at: String::new(),
        notes: String::new(),
        download_url: format!("http://127.0.0.1:{port}/test.zip"),
        sha256: hash,
        size_bytes: len,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let work = download_and_verify_update(&root, &manifest, true, cancel.clone(), |_| {});
    tokio::pin!(work);
    let mut timer = tokio::time::interval(Duration::from_millis(10));
    let mut delays = vec![];
    loop {
        tokio::select! {res=&mut work=>{res?;break},t=timer.tick()=>delays.push(t.elapsed().as_micros())}
    }
    delays.sort_unstable();
    if delays.len() >= 100 {
        let p99 = delays[(delays.len() * 99).div_ceil(100) - 1];
        println!(
            "PERF updater_bytes={len} samples={} delay_p99_us={p99}",
            delays.len()
        );
        assert!(p99 <= 25000)
    }
    cancel.store(true, Ordering::Release);
    assert!(
        download_and_verify_update(&root, &manifest, true, cancel, |_| {})
            .await
            .is_err()
    );
    assert_eq!(fs::read_dir(root.join("updates/staging"))?.count(), 0);
    stop.store(true, Ordering::Release);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}
#[tokio::test]
async fn loopback_manifest_download_redirect_and_dual_verification_pass() {
    let zip_bytes = build_valid_portable_zip(Some("LumaBrowse-v3.3.0-Windows-x64"), false);
    let zip_sha = sha256_bytes(&zip_bytes);
    let manifest_placeholder = Arc::new(Mutex::new(Vec::new()));

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let manifest = UpdateManifest {
        version: "3.3.0".into(),
        tag: "v3.3.0".into(),
        published_at: "2026-12-26T00:00:00Z".into(),
        notes: "Test release notes".into(),
        download_url: format!("http://127.0.0.1:{port}/download-redirect"),
        sha256: zip_sha,
        size_bytes: zip_bytes.len() as u64,
    };
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    *manifest_placeholder.lock().unwrap() = manifest_bytes.clone();

    // Bind concrete port using spawn_mock_http_server and update URL to real port
    let (real_port, stop) = {
        let zip_clone = zip_bytes.clone();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let p = listener.local_addr().unwrap().port();
        let m = UpdateManifest {
            download_url: format!("http://127.0.0.1:{p}/download-redirect"),
            ..manifest.clone()
        };
        let m_bytes = serde_json::to_vec(&m).unwrap();
        drop(listener);
        // Reuse helper (re-bind ephemeral; use relative redirect to avoid port race!)
        let _ = m_bytes;
        spawn_mock_http_server(vec![
            (
                "/download-redirect".into(),
                302,
                vec![(
                    "Location".into(),
                    "/assets/LumaBrowse-v3.3.0-Windows-x64.zip".into(),
                )],
                Vec::new(),
            ),
            (
                "/assets/LumaBrowse-v3.3.0-Windows-x64.zip".into(),
                200,
                vec![("Content-Type".into(), "application/zip".into())],
                zip_clone,
            ),
        ])
    };

    // Also test manifest fetch directly against a second server with exact real_port download_url
    let final_manifest = UpdateManifest {
        download_url: format!("http://127.0.0.1:{real_port}/download-redirect"),
        ..manifest
    };
    let (m_port, m_stop) = spawn_mock_http_server(vec![(
        "/latest.json".into(),
        200,
        vec![("Content-Type".into(), "application/json".into())],
        serde_json::to_vec(&final_manifest).unwrap(),
    )]);

    let fetched = fetch_update_manifest(Some(&format!("http://127.0.0.1:{m_port}/latest.json")))
        .await
        .expect("manifest fetch must succeed");
    assert_eq!(fetched.version, "3.3.0");

    let data_dir = temp_test_dir("valid");
    let cancel = Arc::new(AtomicBool::new(false));
    let mut stages = Vec::new();
    let staged_root = download_and_verify_update(&data_dir, &fetched, true, cancel, |p| {
        stages.push(p.stage);
    })
    .await
    .expect("dual-verified download & extraction must succeed");

    assert!(staged_root.join("LumaBrowse.exe").is_file());
    assert!(staged_root.join("lumactl.exe").is_file());
    assert!(staged_root.join("WebView2Loader.dll").is_file());
    assert!(stages.iter().any(|s| s == "verifying"));

    stop.store(true, Ordering::Relaxed);
    m_stop.store(true, Ordering::Relaxed);
    let _ = fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn tampered_zip_sha256_is_rejected_and_temp_files_deleted() {
    let zip_bytes = build_valid_portable_zip(None, false);
    let (port, stop) =
        spawn_mock_http_server(vec![("/pkg.zip".into(), 200, vec![], zip_bytes.clone())]);
    let manifest = UpdateManifest {
        version: "3.3.1".into(),
        tag: "v3.3.1".into(),
        published_at: String::new(),
        notes: String::new(),
        download_url: format!("http://127.0.0.1:{port}/pkg.zip"),
        sha256: "0".repeat(64),
        size_bytes: zip_bytes.len() as u64,
    };
    let data_dir = temp_test_dir("bad-zip-sha");
    let res = download_and_verify_update(
        &data_dir,
        &manifest,
        true,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .await;
    assert!(res.is_err(), "tampered ZIP SHA-256 must be rejected");
    let staging = data_dir.join("updates").join("staging");
    assert!(!staging.join("3.3.1.zip").exists());
    assert!(!staging.join("3.3.1.zip.part").exists());
    assert!(!staging.join("extracted-3.3.1").exists());
    stop.store(true, Ordering::Relaxed);
    let _ = fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn zipslip_archive_is_rejected_and_staging_wiped() {
    let evil_zip = build_test_zip(&[("../../evil.txt", b"pwned")]);
    let evil_sha = sha256_bytes(&evil_zip);
    let (port, stop) =
        spawn_mock_http_server(vec![("/evil.zip".into(), 200, vec![], evil_zip.clone())]);
    let manifest = UpdateManifest {
        version: "3.3.2".into(),
        tag: "v3.3.2".into(),
        published_at: String::new(),
        notes: String::new(),
        download_url: format!("http://127.0.0.1:{port}/evil.zip"),
        sha256: evil_sha,
        size_bytes: evil_zip.len() as u64,
    };
    let data_dir = temp_test_dir("zipslip");
    let res = download_and_verify_update(
        &data_dir,
        &manifest,
        true,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .await;
    assert!(res.is_err(), "ZipSlip archive must be rejected");
    assert!(!data_dir.join("evil.txt").exists());
    assert!(!data_dir.join("updates").join("evil.txt").exists());
    assert!(
        !data_dir
            .join("updates")
            .join("staging")
            .join("extracted-3.3.2")
            .exists()
    );
    stop.store(true, Ordering::Relaxed);
    let _ = fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn tampered_internal_binary_mismatching_sha256sums_is_rejected() {
    let tampered_zip = build_valid_portable_zip(Some("LumaBrowse-v3.3.3-Windows-x64"), true);
    let outer_sha = sha256_bytes(&tampered_zip);
    let (port, stop) = spawn_mock_http_server(vec![(
        "/tampered.zip".into(),
        200,
        vec![],
        tampered_zip.clone(),
    )]);
    let manifest = UpdateManifest {
        version: "3.3.3".into(),
        tag: "v3.3.3".into(),
        published_at: String::new(),
        notes: String::new(),
        download_url: format!("http://127.0.0.1:{port}/tampered.zip"),
        sha256: outer_sha,
        size_bytes: tampered_zip.len() as u64,
    };
    let data_dir = temp_test_dir("bad-inner");
    let res = download_and_verify_update(
        &data_dir,
        &manifest,
        true,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .await;
    assert!(
        res.is_err(),
        "tampered internal LumaBrowse.exe mismatching SHA256SUMS.txt must be rejected"
    );
    assert!(
        !data_dir
            .join("updates")
            .join("staging")
            .join("extracted-3.3.3")
            .exists()
    );
    stop.store(true, Ordering::Relaxed);
    let _ = fs::remove_dir_all(&data_dir);
}

#[test]
fn helper_verifies_rollback_and_retains_locked_backup() -> Result<()> {
    use std::os::windows::process::CommandExt;
    for locked in [false, true] {
        let root = temp_test_dir("helper-lock");
        let install = root.join("install");
        let stage = root.join("stage");
        fs::create_dir_all(&install)?;
        fs::create_dir_all(&stage)?;
        fs::write(install.join("sample"), b"old")?;
        fs::write(stage.join("sample"), b"new")?;
        let sums = stage.join("SHA256SUMS.txt");
        fs::write(&sums, format!("{}  sample\n", sha256_bytes(b"new")))?;
        let script = root.join("apply.ps1");
        let hook = if locked {
            r#"$held=[IO.File]::Open((Join-Path $installRoot 'sample'),'Open','Read','Read'); throw 'simulated failure'"#
        } else {
            "throw 'simulated failure'"
        };
        fs::write(
            &script,
            APPLY_UPDATE_PS1.replace("Save-Transaction 'installed'", hook),
        )?;
        let output = std::process::Command::new("powershell.exe")
            .env_remove("PSModulePath")
            .creation_flags(0x08000000)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script)
            .args(["-ParentPid", "2147483647", "-InstallDir"])
            .arg(&install)
            .arg("-StagedDir")
            .arg(stage)
            .args([
                "-OldVersion",
                "1",
                "-ExpectedManifest",
                &sha256_file(&sums)?,
                "-Relaunch",
                "0",
            ])
            .output()?;
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected = if locked {
            "recovery_required"
        } else {
            "rolled_back"
        };
        assert_eq!(
            fs::read_to_string(root.join("last-install-status.txt"))?,
            expected
        );
        let j: Value = serde_json::from_slice(&fs::read(root.join("install-transaction.json"))?)?;
        assert_eq!(j["status"], expected);
        assert_eq!(
            fs::read(install.join(if locked { "sample.old" } else { "sample" }))?,
            b"old"
        );
        let _ = fs::remove_dir_all(root);
    }
    Ok(())
}
#[test]
fn atomic_swap_succeeds_with_cleanup_and_rolls_back_byte_for_byte_on_error() {
    let root = temp_test_dir("atomic-swap");
    let install_dir = root.join("install");
    let staged_dir = root.join("staged");
    fs::create_dir_all(&install_dir).unwrap();
    fs::create_dir_all(&staged_dir).unwrap();

    let old_exe = b"OLD-V320-LUMABROWSE-EXE";
    let old_ctl = b"OLD-V320-LUMACTL-EXE";
    let old_wv = b"OLD-V320-WEBVIEW2-DLL";
    fs::write(install_dir.join("LumaBrowse.exe"), old_exe).unwrap();
    fs::write(install_dir.join("lumactl.exe"), old_ctl).unwrap();
    fs::write(install_dir.join("WebView2Loader.dll"), old_wv).unwrap();

    let new_exe = b"NEW-V330-LUMABROWSE-EXE-UPGRADED";
    let new_ctl = b"NEW-V330-LUMACTL-EXE-UPGRADED";
    let new_wv = b"NEW-V330-WEBVIEW2-DLL-UPGRADED";
    fs::write(staged_dir.join("LumaBrowse.exe"), new_exe).unwrap();
    fs::write(staged_dir.join("lumactl.exe"), new_ctl).unwrap();
    fs::write(staged_dir.join("WebView2Loader.dll"), new_wv).unwrap();
    let sums = format!(
        "{}  LumaBrowse.exe\n{}  lumactl.exe\n{}  WebView2Loader.dll\n",
        sha256_bytes(new_exe),
        sha256_bytes(new_ctl),
        sha256_bytes(new_wv),
    );
    fs::write(staged_dir.join("SHA256SUMS.txt"), sums).unwrap();

    // 1. Mid-swap error on the 2nd file MUST rollback every single original binary byte-for-byte!
    let mut count = 0usize;
    let fail_res = apply_staged_files_atomic_with_hook(&install_dir, &staged_dir, |_| {
        count += 1;
        if count == 2 {
            return Err("simulated mid-swap disk IO error".into());
        }
        Ok(())
    });
    assert!(fail_res.is_err());
    assert_eq!(
        fs::read(install_dir.join("LumaBrowse.exe")).unwrap(),
        old_exe
    );
    assert_eq!(fs::read(install_dir.join("lumactl.exe")).unwrap(), old_ctl);
    assert_eq!(
        fs::read(install_dir.join("WebView2Loader.dll")).unwrap(),
        old_wv
    );
    assert!(!install_dir.join("LumaBrowse.exe.old").exists());

    // 2. Clean swap succeeds + creates backups removed individually by their owner
    let backups = apply_staged_files_atomic(&install_dir, &staged_dir).expect("atomic swap");
    assert_eq!(backups.len(), 3);
    assert_eq!(
        fs::read(install_dir.join("LumaBrowse.exe")).unwrap(),
        new_exe
    );
    assert_eq!(fs::read(install_dir.join("lumactl.exe")).unwrap(), new_ctl);
    assert_eq!(
        fs::read(install_dir.join("WebView2Loader.dll")).unwrap(),
        new_wv
    );
    assert!(install_dir.join("LumaBrowse.exe.old").is_file());

    for file in backups {
        fs::remove_file(file).unwrap()
    }
    assert!(!install_dir.join("LumaBrowse.exe.old").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn optional_exit_queue_rejects_changed_manifest_and_unlisted_files() {
    let root = temp_test_dir("exit-guard");
    let zip = root.join("fixture.zip");
    fs::write(&zip, build_valid_portable_zip(None, false)).unwrap();
    let staged = root.join("staged");
    extract_update_zip_safe(&zip, &staged).unwrap();
    let manager = UpdaterManager::new();
    assert!(!manager.install_pending(&root, &root, false).unwrap());
    let sum = staged.join("SHA256SUMS.txt");
    let expected = sha256_file(&sum).unwrap();
    verify_pending(&staged, &expected).unwrap();
    fs::write(staged.join("unlisted.ini"), b"unexpected").unwrap();
    assert!(verify_pending(&staged, &expected).is_err());
    fs::remove_file(staged.join("unlisted.ini")).unwrap();
    let original = fs::read_to_string(&sum).unwrap();
    fs::write(&sum, format!("{original}\n")).unwrap();
    assert!(verify_pending(&staged, &expected).is_err());
    manager.set_install_on_exit(true);
    assert!(!manager.install_pending(&root, &root, false).unwrap());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn installer_metadata_keeps_portable_update_contract() {
    let manifest = serde_json::json!({
        "version":"3.6.4","tag":"v3.6.4",
        "downloadUrl":"https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.4/LumaBrowse-v3.6.4-Windows-x64.zip",
        "sha256":"a".repeat(64),"sizeBytes":1234,
        "installerUrl":"https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.4/LumaBrowse-v3.6.4-Windows-x64-Setup.exe",
        "installerSha256":"b".repeat(64),"installerSizeBytes":4321
    });
    let decoded =
        super::manifest::validate_manifest(serde_json::from_value(manifest).unwrap(), false)
            .unwrap();
    assert!(decoded.download_url.ends_with(".zip"));
    assert_eq!(decoded.sha256, "a".repeat(64));
    assert_eq!(decoded.size_bytes, 1234);
}

#[test]
fn updater_requires_canonical_release_origin() {
    for suffix in [
        "/a/../b",
        "/a%2fb",
        "/%2e%2e/releases",
        "/a%5cb",
        "/a%252fb",
    ] {
        assert!(
            validate_update_url(
                &format!("https://github.com/Ararataki-number-one/LumaBrowse{suffix}"),
                false
            )
            .is_err()
        );
    }
    assert!(
        validate_update_url(
            "https://github.com:8080/Ararataki-number-one/LumaBrowse/releases",
            false
        )
        .is_err()
    );
}

#[test]
fn updater_defers_exit_install_during_download() {
    let manager = UpdaterManager::new();
    let _download = manager.download_lock.try_acquire().unwrap();
    let root = temp_test_dir("busy");
    manager.set_install_on_exit(true);
    assert!(!manager.install_pending(&root, &root, false).unwrap());
    assert!(manager.install_pending(&root, &root, true).is_err());
    assert!(manager.inner.try_lock().unwrap().install_on_exit);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn archive_rejects_aliased_components_before_extraction() {
    let root = temp_test_dir("aliases");
    let path = root.join("fixture.zip");
    for rel in ["root/./file", "root//file", "root/file."] {
        fs::write(&path, build_test_zip(&[(rel, b"data")])).unwrap();
        assert!(extract_update_zip_safe(&path, &root.join("out")).is_err());
        assert!(!root.join("out").exists());
    }
    fs::remove_dir_all(root).unwrap();
}
