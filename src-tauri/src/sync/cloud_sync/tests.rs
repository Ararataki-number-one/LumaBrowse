use super::{
    backup::{CLOUD_TOO_LARGE, cloud_json, pack},
    config::save,
    manifest::{SCHEMA, SNAP, Snapshot, valid_generation},
    progress::APPLYING,
    schedule::auto_upload,
    signing::{canonical, hmac, sha, signature},
};
use crate::core::context::AppState;
use crate::sync::{
    payload::{BUNDLE_SCHEMA_V2, CloudWorkbenchBundle, LpenvBundle, decrypt_lpenv_bundle},
    runtime::BackupProgress,
};
use reqwest::Method;
use serde_json::json;
use std::{fs, sync::atomic::Ordering::SeqCst};

#[test]
fn generation_and_digest_validation() {
    for g in ["1234567890-1234567a", "1798365000000-a1b2c3d4"] {
        assert!(valid_generation(g));
    }
    for g in [
        "../1234567890-aaaaaaaa",
        "1234567890-1234567A",
        "1234567890-1234567/",
        "1234-12345678",
    ] {
        assert!(!valid_generation(g));
    }
    let mut m = json!({"sha256":"a".repeat(64),"sizeBytes":1});
    assert_eq!(Snapshot::parse(&m, false).unwrap().path, SNAP);
    m["schema"] = json!(SCHEMA);
    m["generation"] = json!("1234567890-00000000");
    m["snapshotPath"] = json!("snapshots/../escape");
    assert!(Snapshot::parse(&m, false).is_err());
}
#[test]
fn pull_preserves_pending_generation_and_upload_captures_only_its_start() {
    let mut p = BackupProgress::default();
    p.confirmed(None, "pull".into());
    assert!(!p.due(20000, true));
    p.changed(100);
    p.confirmed(None, "pull2".into());
    assert!(p.due(101, true));
    assert!(!p.due(15099, false));
    assert!(p.due(15100, false));
    let captured = p.local_generation;
    p.changed(100);
    p.confirmed(Some(captured), "upload".into());
    assert!(p.due(101, true));
    p.confirmed(Some(p.local_generation), "upload2".into());
    assert!(!p.due(20000, true));
}
#[tokio::test]
async fn auto_upload_off_by_default_debounced_and_no_restore_echo() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let a = AppState::init(root.join("state"), root.clone()).unwrap();
    let auto = &a.sync.auto_cloud;
    assert!(!auto.enabled.load(SeqCst));
    let cfg = |endpoint: &str| {
        serde_json::from_value(json!({"provider":"webdav","enabled":true,"autoSyncEnabled":true,"endpoint":endpoint,"passphrase":"unit-test-phrase"})).unwrap()
    };
    assert!(save(&a, cfg("http://127.0.0.1:18888")).await.is_err());
    save(&a, cfg("https://example.invalid")).await.unwrap();
    a.library
        .write()
        .unwrap()
        .deleted_accounts
        .insert("test".into(), 123);
    a.persist().unwrap();
    let at = auto.pending();
    assert!(at > 0);
    assert!(!auto_upload(a.clone(), false).await);
    assert_eq!(auto.pending(), at);
    auto.update(|p| p.confirmed(Some(p.local_generation), "r".into()));
    a.persist().unwrap();
    assert_eq!(auto.pending(), 0);
    APPLYING.set(true);
    a.library
        .write()
        .unwrap()
        .deleted_accounts
        .insert("restored".into(), 321);
    a.persist().unwrap();
    APPLYING.set(false);
    assert_eq!(auto.pending(), 0);
    drop(a);
    let _ = fs::remove_dir_all(root);
}
#[test]
fn cloud_json_limit_counts_uncompressed_utf8_bytes() {
    let mut bundle = LpenvBundle {
        ai_quota_pool: None,
        vault: Vec::new(),
        schema: BUNDLE_SCHEMA_V2.into(),
        exported_at_ms: 1,
        environments: vec![],
        workbench: Some(CloudWorkbenchBundle {
            memos: vec![crate::sync::SyncedMemo {
                content: "界".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    };
    let limit = 32 * 1024 * 1024;
    let padding = limit - cloud_json(&bundle).unwrap().len();
    bundle.workbench.as_mut().unwrap().memos[0]
        .content
        .push_str(&"x".repeat(padding));
    assert_eq!(cloud_json(&bundle).unwrap().len(), limit);
    bundle.workbench.as_mut().unwrap().memos[0]
        .content
        .push('x');
    assert_eq!(cloud_json(&bundle).unwrap_err(), CLOUD_TOO_LARGE);
}
#[test]
fn rfc4231_case1() {
    assert_eq!(
        hmac(&[0x0b; 20], b"Hi There")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
}
#[test]
fn aws_s3_get_object() {
    let stamp = "20130524T000000Z";
    let canonical = canonical(
        &Method::GET,
        &"https://examplebucket.s3.amazonaws.com/test.txt"
            .parse()
            .unwrap(),
        &sha(""),
        stamp,
    )
    .replace("\nx-amz-content-", "\nrange:bytes=0-9\nx-amz-content-")
    .replace("host;", "host;range;");
    assert_eq!(
        sha(&canonical),
        "7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972"
    );
    assert_eq!(
        signature(
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "us-east-1",
            stamp,
            &canonical
        ),
        "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
    );
}

#[tokio::test]
async fn opt_in_pool_nested_age_and_safe_disabled_restore() -> super::super::node::SyncResult<()> {
    use crate::sync::ai_quota::{merge_pool, open_pool, seed_for_tests};
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let a = AppState::init(root.join("a"), root.clone())?;
    let b = AppState::init(root.join("b"), root.clone())?;
    let secret = "only-a-test-credential";
    let gateway = "independent-test-local-token";
    let pass = "unit-test-strong-pass";
    seed_for_tests(&a, secret, gateway)?;
    let old = pack(&a, pass, false)?.0;
    let bundle = decrypt_lpenv_bundle(&old, Some(pass), None)?;
    assert!(
        bundle.ai_quota_pool.is_none()
            && !serde_json::to_value(bundle)?
                .as_object()
                .unwrap()
                .contains_key("aiQuotaPool")
    );
    let data = pack(&a, pass, true)?.0;
    let bundle = decrypt_lpenv_bundle(&data, Some(pass), None)?;
    let sealed = bundle.ai_quota_pool.unwrap();
    assert_eq!(sealed.as_object().unwrap().len(), 2);
    assert_eq!(sealed["format"], "age-v1");
    assert!(!sealed.to_string().contains(secret));
    let entries = open_pool(&sealed, pass)?;
    assert!(!serde_json::to_string(&entries)?.contains(gateway));
    assert_eq!(entries[0]["apiKey"], secret);
    assert_eq!(merge_pool(&b, entries.clone())?, 1);
    assert_eq!(merge_pool(&b, entries)?, 0);
    let view = b.sync.ai.view(&b, false);
    assert!(!view.to_string().contains(secret));
    assert_eq!(view["accounts"][0]["enabled"], false);
    assert_eq!(view["accounts"][0]["modelFilter"], "gpt-");
    assert!(open_pool(&sealed, "wrong").is_err());
    a.sync.ai.stop();
    drop((a, b));
    let _ = fs::remove_dir_all(root);
    Ok(())
}
