use super::database::{Storage, atomic_write};
use super::migration::import_v12_into_library;
use super::restore::RestorePlan;
use crate::accounts::PlatformAccount;
use crate::core::model::{Library, LiveSession, ProfileConfig, now};
use crate::core::vault;
use crate::core::vault::Result;
use serde_json::json;
use std::fs;

#[test]
fn restore_failure_and_restart_replay_before_images() -> Result<()> {
    for fail in 0..5 {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        for name in ["live", "restart"] {
            let root = base.join(name);
            let store = Storage::open(&root)?;
            let mut next = store.load_library()?;
            let old = next.profiles[0].config.name.clone();
            next.profiles[0].config.name = "after".into();
            let files = [
                "pending_cookies/1.dpapi",
                "workbench_state.json",
                "workbench_sync_state.json",
                "quota_pool.dpapi",
            ];
            for path in files {
                atomic_write(&root.join(path), b"before")?;
            }
            let plan = || RestorePlan {
                id: "test".into(),
                files: files
                    .iter()
                    .map(|p| (p.to_string(), b"after".to_vec()))
                    .collect(),
            };
            let status = store.commit_restore(&next, plan(), Some((fail, name == "restart")))?;
            assert_eq!(
                status,
                if name == "live" {
                    "RolledBack"
                } else {
                    "RetryRequired"
                }
            );
            drop(store);
            let store = Storage::open(&root)?;
            assert_eq!(store.load_library()?.profiles[0].config.name, old);
            assert_eq!(store.restore_status()?.unwrap()["status"], "RolledBack");
            for path in files {
                assert_eq!(fs::read(root.join(path))?, b"before");
            }
            assert_eq!(store.commit_restore(&next, plan(), None)?, "Committed");
            assert_eq!(store.load_library()?.profiles[0].config.name, "after");
        }
        let _ = fs::remove_dir_all(base);
    }
    Ok(())
}
#[test]
fn redb_dpapi_persistence_and_v12_migration() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("luma-v2-redb-{}", now()));
    let _ = fs::remove_dir_all(&dir);
    {
        let store = Storage::open(&dir)?;
        let mut lib = store.load_library()?;
        assert_eq!(lib.profiles.len(), 1);
        lib.save_profile(
            0,
            ProfileConfig {
                name: "加密测试窗口".into(),
                proxy: "socks5://alice:RedbSecret99@127.0.0.1:1080".into(),
                ..Default::default()
            },
            1,
        )?;
        lib.save_account(
            PlatformAccount {
                platform: "Amazon US".into(),
                username: "ops@test.dev".into(),
                password: "AccSecretPassword!".into(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                ..Default::default()
            },
            false,
            false,
        )?;
        lib.prefs.api_token = "ApiSecretTokenHex".into();
        store.save_library(&lib)?;
    }

    // Verify raw redb file on disk contains ZERO plaintext secrets!
    let raw_db = fs::read(dir.join("lumabrowse.redb"))?;
    for secret in [
        "RedbSecret99",
        "AccSecretPassword!",
        "JBSWY3DPEHPK3PXP",
        "ApiSecretTokenHex",
    ] {
        assert!(
            !raw_db.windows(secret.len()).any(|w| w == secret.as_bytes()),
            "secret leaked to redb disk: {secret}"
        );
    }
    // Verify public_snapshot.json also contains ZERO plaintext secrets!
    let snap = fs::read_to_string(dir.join("public_snapshot.json"))?;
    assert!(!snap.contains("RedbSecret99"));
    assert!(!snap.contains("AccSecretPassword!"));

    // Reopen and verify lossless DPAPI unprotect
    let store = Storage::open(&dir)?;
    let mut loaded = store.load_library()?;
    assert_eq!(
        loaded.profiles[1].config.proxy,
        "socks5://alice:RedbSecret99@127.0.0.1:1080"
    );
    assert_eq!(loaded.accounts[0].password, "AccSecretPassword!");
    assert_eq!(loaded.accounts[0].totp_secret, "JBSWY3DPEHPK3PXP");
    assert_eq!(loaded.prefs.api_token, "ApiSecretTokenHex");

    // Test v1.2 profiles.json migration
    let v12_path = dir.join("v12_profiles.json");
    let enc_proxy = vault::protect_proxy_if_secret("http://u:v12Pass@127.0.0.1:8888")?;
    let enc_pw = vault::protect_string("v12AccPass")?;
    let enc_totp = vault::protect_string("GEZDGNBVGY3TQOJQ")?;
    fs::write(
        &v12_path,
        json!({
            "version": 3,
            "groups": ["老项目"],
            "profiles": [
                {
                    "id": 7,
                    "name": "老版本窗口",
                    "runtime": "webview2",
                    "group": "老项目",
                    "proxy": enc_proxy,
                    "fingerprint": { "os": "macos", "os_version": "15.2", "browser_version": "150", "timezone": "Asia/Tokyo" }
                },
                {
                    "id": 8,
                    "name": "老 Camoufox",
                    "runtime": "camoufox"
                }
            ],
            "accounts": [
                {
                    "id": "a1",
                    "profile_id": 7,
                    "platform": "TikTok",
                    "username": "tt@test.dev",
                    "password": enc_pw,
                    "totp_secret": enc_totp
                }
            ]
        })
        .to_string(),
    )?;
    let report = import_v12_into_library(&mut loaded, &v12_path)?;
    assert_eq!(report.imported_profiles, 2);
    assert_eq!(report.migrated_webview2_count, 1);
    assert_eq!(report.imported_accounts, 1);
    assert_eq!(loaded.profiles[2].config.runtime, "chromium");
    assert_eq!(
        loaded.profiles[2].config.proxy,
        "http://u:v12Pass@127.0.0.1:8888"
    );
    assert_eq!(loaded.profiles[3].config.runtime, "camoucat");
    assert_eq!(loaded.accounts[1].profile_id, loaded.profiles[2].id);
    assert_eq!(loaded.accounts[1].password, "v12AccPass");

    // Test atomic live_session.json + redb persistence & cleanup
    let live = LiveSession {
        at: now(),
        windows: vec![crate::core::model::LiveWindow {
            id: 1,
            name: "Recovery Test".into(),
            tabs: vec!["http://127.0.0.1:5555/recover-a".into()],
            active: 0,
        }],
    };
    store.save_live_session(&live)?;
    assert!(dir.join("live_session.json").is_file());
    let loaded_live = store.load_live_session().expect("live session missing");
    assert_eq!(loaded_live.windows.len(), 1);
    assert_eq!(
        loaded_live.windows[0].tabs[0],
        "http://127.0.0.1:5555/recover-a"
    );
    store.clear_live_session()?;
    assert!(!dir.join("live_session.json").exists());
    assert!(store.load_live_session().is_none());

    // Test corrupt live_session.json auto-quarantine & zero-crash self-healing
    fs::write(dir.join("live_session.json"), "{truncated_json_corrupt...")?;
    let (healed, notice) = store.load_live_session_checked();
    assert!(healed.is_none());
    assert!(notice.is_some_and(|m| m.contains("live_session.corrupt.")));
    assert!(!dir.join("live_session.json").exists());
    let quarantined_count = fs::read_dir(&dir)?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("live_session.corrupt.")
        })
        .count();
    assert_eq!(quarantined_count, 1);

    // Single-transaction 500-profile batch save & reload performance check
    let mut bulk_lib = Library::empty();
    let ids = bulk_lib.save_profile(
        0,
        ProfileConfig {
            name: "压测批量窗".into(),
            group: "批量压测组".into(),
            ..Default::default()
        },
        500,
    )?;
    assert_eq!(ids.len(), 500);
    // Single-transaction 60-account batch save + DPAPI encryption & reload check
    let batch_accs: Vec<PlatformAccount> = (0..60)
        .map(|i| PlatformAccount {
            id: String::new(),
            profile_id: (i % 20) + 1,
            platform: if i % 2 == 0 {
                "Amazon JP".into()
            } else {
                "TikTok Shop".into()
            },
            url: "https://seller.example.test/login".into(),
            username: format!("batch-ops-{i}@luma.test"),
            password: format!("BatchSecretPass_{i}"),
            totp_secret: "JBSWY3DPEHPK3PXP".into(),
            note: format!("Batch note {i}"),
            updated: 0,
            updated_ms: 0,
        })
        .collect();
    let saved_accs = bulk_lib.batch_save_accounts(batch_accs)?;
    assert_eq!(saved_accs.len(), 60);
    store.save_library(&bulk_lib)?;
    let reloaded = store.load_library()?;
    assert_eq!(reloaded.profiles.len(), 500);
    assert_eq!(reloaded.accounts.len(), 60);
    assert_eq!(reloaded.accounts[59].password, "BatchSecretPass_59");
    let pub_snap = fs::read_to_string(dir.join("public_snapshot.json"))?;
    assert!(!pub_snap.contains("BatchSecretPass_"));
    let summaries = reloaded.project_summaries(&std::collections::HashSet::new());
    assert!(
        summaries
            .iter()
            .any(|s| s.name == "批量压测组" && s.count == 500)
    );

    drop(store);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn scale_1000_profiles_300_routes_120_accounts_redb_dpapi_integrity() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("luma-v213-scale1000-{}", now()));
    let _ = fs::remove_dir_all(&dir);
    let store = Storage::open(&dir)?;

    let mut lib = Library::empty();
    let batch1 = lib.save_profile(
        0,
        ProfileConfig {
            name: "千窗矩阵A".into(),
            group: "日本旗舰".into(),
            ..Default::default()
        },
        500,
    )?;
    let batch2 = lib.save_profile(
        0,
        ProfileConfig {
            name: "千窗矩阵B".into(),
            group: "美西投放".into(),
            ..Default::default()
        },
        500,
    )?;
    assert_eq!(batch1.len() + batch2.len(), 1000);

    let route_lines: String = (0..300)
        .map(|i| {
            format!(
                "socks5://user{i}:ScalePass!{i}@10.20.{}.{}:{}",
                i / 200,
                (i % 200) + 1,
                10000 + i
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let imported_routes = lib.batch_import_routes(&route_lines, "千窗代理池")?;
    assert_eq!(imported_routes, 300);

    // Bind first 300 profiles to authenticated routes
    for i in 0..300 {
        lib.profiles[i].config.proxy = lib.routes[i].address.clone();
    }

    let accs: Vec<PlatformAccount> = (0..120)
        .map(|i| PlatformAccount {
            id: String::new(),
            profile_id: (i as u32) + 1,
            platform: if i % 2 == 0 {
                "Amazon JP".into()
            } else {
                "TikTok Ads".into()
            },
            url: "https://seller.example.test/login".into(),
            username: format!("scale-ops-{i}@luma.test"),
            password: format!("AccScaleSecret#{i}"),
            totp_secret: "JBSWY3DPEHPK3PXP".into(),
            note: format!("千窗测试账号 {i}"),
            updated: 0,
            updated_ms: 0,
        })
        .collect();
    let saved_accs = lib.batch_save_accounts(accs)?;
    assert_eq!(saved_accs.len(), 120);

    if std::env::var_os("LUMA_PERF_RUST").is_some() {
        store.save_library(&lib)?;
        let mut before = Vec::new();
        let mut after = Vec::new();
        for _ in 0..30 {
            let start = std::time::Instant::now();
            let mut copy = lib.clone();
            copy.map_secrets(vault::protect_proxy_if_secret, vault::protect_string)?;
            let bytes = serde_json::to_vec(&copy)?;
            before.push(start.elapsed().as_micros());
            let start = std::time::Instant::now();
            let current = Storage::library_bytes(&lib)?;
            after.push(start.elapsed().as_micros());
            assert_eq!(current, bytes);
        }
        before.sort();
        after.sort();
        println!(
            "PERF projection_us legacy_p50={} current_p50={} legacy_p95={} current_p95={}",
            before[14], after[14], before[28], after[28]
        );
    }
    // First persist encrypts all secrets with Windows DPAPI; second persist hits RAM DPAPI cache
    store.save_library(&lib)?;
    store.save_library(&lib)?;

    let (redb_ok, checked, healthy, corrupted) = store.verify_redb_dpapi_health();
    assert!(redb_ok);
    assert_eq!(corrupted, 0);
    // 300 profile proxies + 300 routes + 120 passwords + 120 TOTP secrets = 840 ciphertexts
    assert_eq!(checked, 840);
    assert_eq!(healthy, 840);

    let reloaded = store.load_library()?;
    assert_eq!(reloaded.profiles.len(), 1000);
    assert_eq!(reloaded.routes.len(), 300);
    assert_eq!(reloaded.accounts.len(), 120);
    assert_eq!(reloaded.accounts[119].password, "AccScaleSecret#119");

    // Verify masked views & public snapshot leak zero plaintext secrets
    let p0_view = reloaded.profiles[0].view();
    assert!(p0_view.has_proxy_auth);
    assert!(!p0_view.proxy_display.contains("ScalePass!"));
    let pub_snap = fs::read_to_string(dir.join("public_snapshot.json"))?;
    assert!(!pub_snap.contains("ScalePass!"));
    assert!(!pub_snap.contains("AccScaleSecret#"));

    drop(store);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn redb_online_compaction_reclaims_disk_and_preserves_dpapi() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("luma-v214-compact-{}", now()));
    let _ = fs::remove_dir_all(&dir);
    let mut store = Storage::open(&dir)?;

    let mut lib = Library::empty();
    // Write 300 profiles across multiple transactions to grow redb pages
    lib.save_profile(
        0,
        ProfileConfig {
            name: "紧缩测试窗口".into(),
            group: "临时批量组".into(),
            note: "x".repeat(256),
            ..Default::default()
        },
        300,
    )?;
    lib.batch_import_routes("socks5://cu:CompactSecret!99@10.90.0.1:1080", "紧缩组")?;
    store.save_library(&lib)?;
    // Second write with slightly different payload creates freed B-tree pages in redb
    for p in &mut lib.profiles {
        p.config.note.push_str("-v2");
    }
    store.save_library(&lib)?;

    // Permanently delete 295 profiles, leaving 5 + 1 DPAPI route
    let to_del: Vec<u32> = lib.profiles.iter().skip(5).map(|p| p.id).collect();
    lib.delete_profiles(&to_del, true);
    store.save_library(&lib)?;
    // Extra save to commit freed transaction pages before compaction
    store.save_library(&lib)?;

    let (before, after, _compacted) = store.compact_database()?;
    assert!(
        before > 0 && after < before,
        "expected redb compaction to shrink file: before={before} after={after}"
    );

    let (redb_ok, checked, healthy, corrupted) = store.verify_redb_dpapi_health();
    assert!(redb_ok && checked >= 1 && healthy == checked && corrupted == 0);
    let reloaded = store.load_library()?;
    assert_eq!(reloaded.profiles.len(), 5);
    assert_eq!(reloaded.routes.len(), 1);
    assert!(reloaded.routes[0].address.contains("CompactSecret!99"));

    drop(store);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn restore_validates_entire_plan_before_writing() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let db = Storage::open(&root)?;
    let lib = db.load_library()?;
    for bad in [
        "../test",
        "pending_cookies/+1.dpapi",
        "pending_cookies/2.dpapi:bad",
        "workbench_state.json",
        "unknown.json",
    ] {
        let plan = RestorePlan {
            id: "invalid".into(),
            files: vec![
                ("workbench_state.json".into(), vec![]),
                (bad.into(), vec![]),
            ],
        };
        assert!(db.commit_restore(&lib, plan, None).is_err());
        assert!(db.restore_status()?.is_none());
        assert!(!root.join("workbench_state.json").exists());
    }
    drop(db);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn recovery_urls_encrypted_in_both_copies_and_legacy_readable() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let db = Storage::open(&root)?;
    db.load_library()?;
    let session = LiveSession {
        at: now(),
        windows: vec![crate::core::model::LiveWindow {
            id: 1,
            name: "test".into(),
            active: 0,
            tabs: vec!["https://example.org/?token=private-marker".into()],
        }],
    };
    db.save_live_session(&session)?;
    let path = root.join("live_session.json");
    assert!(!fs::read_to_string(&path)?.contains("private-marker"));
    let raw = db
        .db
        .begin_read()?
        .open_table(super::database::STATE_TABLE)?
        .get(super::database::KEY_LIVE_SESSION)?
        .ok_or("missing")?
        .value()
        .to_vec();
    assert!(!String::from_utf8(raw)?.contains("private-marker"));
    fs::remove_file(&path)?;
    assert_eq!(db.load_live_session().as_ref(), Some(&session));
    db.clear_live_session()?;
    fs::write(path, serde_json::to_vec(&session)?)?;
    assert_eq!(db.load_live_session(), Some(session));
    drop(db);
    fs::remove_dir_all(root)?;
    Ok(())
}
