//! Storage safety and activity export regression tests.

use super::{
    activities::{activity_json, csv_escape, redact_log_field},
    cache::prune_caches_at,
    storage::analyze_storage_at,
};
use crate::core::{
    integrity::inspect_library_integrity,
    model::{ActivityEntry, ProfileConfig},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
};

#[test]
fn borrowed_activity_export_preserves_the_log_contract() {
    let entries = [ActivityEntry {
        id: 9,
        at: 1200,
        level: "info".into(),
        message: "通知".into(),
        detail: "one,\"two\"".into(),
    }];
    let json = activity_json(&entries, 1234).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap(),
        serde_json::json!({
            "format": "LumaBrowse/activity-log-v1", "sanitized": true, "exportedAt": 1234,
            "count": 1, "entries": entries,
        })
    );
    assert!(matches!(csv_escape("info"), std::borrow::Cow::Borrowed(_)));
    assert_eq!(csv_escape("one,\"two\""), "\"one,\"\"two\"\"\"");
}

#[test]
fn prune_caches_preserves_cookies_and_local_storage() {
    let dir = std::env::temp_dir().join(format!("luma-v29-cache-prune-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    // Profile 1 (stopped): has login state + large cache
    let p1 = dir.join("sessions").join("1");
    fs::create_dir_all(p1.join("Default").join("Cache").join("Cache_Data")).unwrap();
    fs::create_dir_all(p1.join("Default").join("Code Cache")).unwrap();
    fs::create_dir_all(p1.join("Default").join("Local Storage").join("leveldb")).unwrap();
    fs::create_dir_all(p1.join("GrShaderCache")).unwrap();
    fs::write(
        p1.join("Default").join("Cookies"),
        b"SQLiteCookieSessionToken",
    )
    .unwrap();
    fs::write(
        p1.join("Default")
            .join("Local Storage")
            .join("leveldb")
            .join("000003.log"),
        b"auth_token=KEEP_ME",
    )
    .unwrap();
    fs::write(p1.join("Default").join("Bookmarks"), b"{\"roots\":{}}").unwrap();
    fs::write(p1.join("Default").join("Preferences"), b"{\"ok\":true}").unwrap();
    fs::write(
        p1.join("Default")
            .join("Cache")
            .join("Cache_Data")
            .join("f_001"),
        vec![0xAA; 128 * 1024],
    )
    .unwrap();
    fs::write(
        p1.join("Default").join("Code Cache").join("js_1"),
        vec![0xBB; 64 * 1024],
    )
    .unwrap();
    fs::write(
        p1.join("GrShaderCache").join("shader.bin"),
        vec![0xCC; 32 * 1024],
    )
    .unwrap();

    // Profile 2 (running): must be skipped completely
    let p2 = dir.join("sessions").join("2");
    fs::create_dir_all(p2.join("Default").join("Cache").join("Cache_Data")).unwrap();
    fs::write(
        p2.join("Default")
            .join("Cache")
            .join("Cache_Data")
            .join("live.bin"),
        vec![0xDD; 50 * 1024],
    )
    .unwrap();

    let mut meta = HashMap::new();
    meta.insert(1, ("亚马逊主店".to_owned(), false));
    meta.insert(2, ("运行中广告户".to_owned(), false));
    let mut running = HashSet::new();
    running.insert(2);

    let before = analyze_storage_at(&dir, &meta, &running);
    assert_eq!(before.prunable_cache_bytes, 224 * 1024);
    assert_eq!(before.running_cache_bytes, 50 * 1024);
    assert_eq!(before.top_profiles.len(), 2);
    assert_eq!(before.top_profiles[0].profile_id, 1);

    let pruned = prune_caches_at(&dir, None, &running);
    assert_eq!(pruned.cleaned_profiles, 1);
    assert_eq!(pruned.skipped_running, 1);
    assert_eq!(pruned.freed_bytes, 224 * 1024);

    // Login state 100% preserved, caches removed, running profile untouched
    assert!(p1.join("Default").join("Cookies").is_file());
    assert!(
        p1.join("Default")
            .join("Local Storage")
            .join("leveldb")
            .join("000003.log")
            .is_file()
    );
    assert!(p1.join("Default").join("Bookmarks").is_file());
    assert!(p1.join("Default").join("Preferences").is_file());
    assert!(!p1.join("Default").join("Cache").join("Cache_Data").exists());
    assert!(!p1.join("Default").join("Code Cache").exists());
    assert!(!p1.join("GrShaderCache").exists());
    assert!(
        p2.join("Default")
            .join("Cache")
            .join("Cache_Data")
            .join("live.bin")
            .is_file()
    );

    let after = analyze_storage_at(&dir, &meta, &running);
    assert_eq!(after.prunable_cache_bytes, 0);
    assert_eq!(after.running_cache_bytes, 50 * 1024);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn integrity_check_and_log_redaction() {
    let dir = std::env::temp_dir().join(format!("luma-v211-integrity-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sessions").join("9999")).unwrap();
    fs::write(
        dir.join("sessions").join("9999").join("junk.bin"),
        vec![1u8; 4096],
    )
    .unwrap();

    let mut lib = crate::core::model::Library::empty();
    let ids = lib
        .save_profile(
            0,
            ProfileConfig {
                name: "体检测试窗".into(),
                note: "第一行备注\n第二行交接".into(),
                extension_ids: vec!["ext-missing".into()],
                ..Default::default()
            },
            1,
        )
        .unwrap();
    assert_eq!(
        lib.get(ids[0]).unwrap().config.note,
        "第一行备注\n第二行交接"
    );
    lib.extensions.push(crate::extensions::hub::ExtensionEntry {
        id: "ext-missing".into(),
        name: "丢失目录扩展".into(),
        version: "1.0".into(),
        description: String::new(),
        path: dir.join("does_not_exist").display().to_string(),
        group: String::new(),
        source: "folder".into(),
        added: 1,
    });

    let library = crate::core::transaction::Staged::new(lib);
    let rep = inspect_library_integrity(&library, &dir, true, 2, 2, 0);
    assert!(!rep.healthy);
    assert_eq!(rep.missing_extensions_count, 1);
    assert_eq!(rep.dangling_refs_count, 1);
    assert_eq!(rep.orphan_session_dirs_count, 1);
    assert_eq!(rep.orphan_session_bytes, 4096);

    let redacted = redact_log_field(
        "Bearer tok_first_111 http://secretUser:secretPass@1.2.3.4:8080 Bearer tok_second_222 dpapi:v1:AAA111",
    );
    assert!(!redacted.contains("secretPass"));
    assert!(!redacted.contains("tok_first_111"));
    assert!(!redacted.contains("tok_second_222"));
    assert!(!redacted.contains("AAA111"));
    assert_eq!(redacted.matches("Bearer [REDACTED]").count(), 2);

    let _ = fs::remove_dir_all(&dir);
}
