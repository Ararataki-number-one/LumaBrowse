use super::backup::ProfileBackup;
use super::bookmarks::BookmarkItem;
use super::library::Library;
use super::preferences::Preferences;
use super::profile_config::ProfileConfig;
use super::tabular::parse_tabular;
use crate::core::limits::KEEP_PROXY_SENTINEL;
use crate::core::vault;
use std::collections::HashSet;

#[test]
fn profile_masking_and_keep_proxy_sentinel() {
    let mut db = Library::empty();
    let cfg = ProfileConfig {
        name: "测试窗口".into(),
        proxy: "socks5://alice:topsecret@127.0.0.1:1080".into(),
        ..Default::default()
    };
    let ids = db.save_profile(0, cfg, 1).unwrap();
    let view = db.get(ids[0]).unwrap().view();
    let view_json = serde_json::to_string(&view).unwrap();
    assert!(!view_json.contains("topsecret"));
    assert!(view.has_proxy_auth);
    assert_eq!(view.config.proxy, KEEP_PROXY_SENTINEL);

    // Editing name with KEEP_PROXY_SENTINEL preserves secret proxy intact.
    let mut edited = view.config.clone();
    edited.name = "更新名称".into();
    db.save_profile(ids[0], edited, 1).unwrap();
    assert_eq!(
        db.get(ids[0]).unwrap().config.proxy,
        "socks5://alice:topsecret@127.0.0.1:1080"
    );
}

#[test]
fn exhausted_or_reused_profile_ids_never_partially_insert() -> crate::core::Result<()> {
    let mut lib = Library::seed_defaults();
    let id = lib.profiles[0].id;
    let cfg = lib.profiles[0].config.clone();
    for invalid in [0, id, u32::MAX] {
        lib.next_id = invalid;
        assert!(lib.save_profile(0, cfg.clone(), 2).is_err());
        assert!(lib.clone_profile(id).is_err());
        assert!(
            lib.batch_clone_profile(id, 2, "name", 1, false, None, false, false, None)
                .is_err()
        );
        assert_eq!(lib.next_id, invalid);
        assert_eq!(lib.profiles.len(), 1);
    }
    lib.next_id = 2;
    assert!(
        lib.batch_clone_profile(id, 2, "name", u32::MAX, false, None, false, false, None)
            .is_err()
    );
    assert_eq!(lib.profiles.len(), 1);
    Ok(())
}

#[test]
fn tabular_import_and_public_snapshot_hygiene() {
    let rows = parse_tabular("窗口名称,项目,标签,备注\n主店,跨境,\"Amazon,VIP\",私密备注").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tags, ["Amazon", "VIP"]);

    let mut db = Library::empty();
    let mut c = rows[0].clone();
    c.proxy = "http://user:pwSecret@127.0.0.1:8080".into();
    db.save_profile(0, c, 1).unwrap();
    let snap = db.public_snapshot().to_string();
    assert!(!snap.contains("pwSecret"));
    assert!(!snap.contains("私密备注"));
    assert!(snap.contains("HTTP (已认证)"));

    // Encrypted single-profile backup export, preview diff, and zero secret leak
    let plain_backup = ProfileBackup::export(&db.profiles[0]).unwrap();
    assert!(!plain_backup.contains("pwSecret"));
    let enc_backup = vault::encrypt_backup_json(&plain_backup).unwrap();
    assert!(!enc_backup.contains("主店"));
    let (parsed, was_encrypted) = ProfileBackup::read(&enc_backup).unwrap();
    assert!(was_encrypted);
    let mut modified = db.profiles[0].clone();
    modified.config.name = "改名窗口".into();
    let diff = parsed.diff(&modified);
    assert!(diff.iter().any(|d| d.field == "name"));
}

#[test]
fn batch_clone_and_deduplicate_routes() {
    let mut db = Library::empty();
    let src_cfg = ProfileConfig {
        name: "母版店铺".into(),
        group: "日本站点".into(),
        pages: vec![
            "https://a.example.test/".into(),
            "https://b.example.test/".into(),
        ],
        ..Default::default()
    };
    let ids = db.save_profile(0, src_cfg, 1).unwrap();
    let src_id = ids[0];
    db.get_mut(src_id)
        .unwrap()
        .set_bookmarks(vec![BookmarkItem {
            title: "Seller Central".into(),
            url: "https://sellercentral.amazon.co.jp/".into(),
        }])
        .unwrap();

    // Add 5 distinct routes in group "日本住宅" + 1 duplicate slower route
    for i in 1..=5 {
        db.save_route(
            None,
            &format!("JP-{i}"),
            &format!("socks5://u:p@127.0.0.1:{}", 12000 + i),
            "",
            "日本住宅",
        )
        .unwrap();
    }
    // Duplicate of JP-1 with worse latency vs healthy JP-1
    db.routes[0].last_latency_ms = Some(48);
    let dup = db
        .save_route(
            None,
            "JP-1-DUP",
            "socks5://u:p@127.0.0.1:12001",
            "duplicate",
            "日本住宅",
        )
        .unwrap();
    db.routes
        .iter_mut()
        .find(|r| r.id == dup.id)
        .unwrap()
        .last_latency_ms = Some(320);

    let dedup = db.deduplicate_routes();
    assert_eq!(dedup.removed, 1);
    assert_eq!(dedup.kept, 5);
    assert_eq!(db.routes[0].last_latency_ms, Some(48));

    let clones = db
        .batch_clone_profile(
            src_id,
            5,
            "衍生店",
            1,
            true,
            Some("日本住宅"),
            true,
            true,
            Some("148"),
        )
        .unwrap();
    assert_eq!(clones.len(), 5);
    let seeds: HashSet<u64> = clones.iter().map(|c| c.config.fingerprint.seed).collect();
    let macs: HashSet<String> = clones
        .iter()
        .map(|c| c.config.fingerprint.mac_address.clone())
        .collect();
    let devs: HashSet<String> = clones
        .iter()
        .map(|c| c.config.fingerprint.device_name.clone())
        .collect();
    let proxies: HashSet<String> = clones.iter().map(|c| c.config.proxy.clone()).collect();
    assert_eq!(seeds.len(), 5);
    assert_eq!(macs.len(), 5);
    assert_eq!(devs.len(), 5);
    assert_eq!(proxies.len(), 5);
    assert!(clones.iter().all(|c| c.config.group == "日本站点"));
    assert!(clones.iter().all(|c| c.bookmarks.len() == 1));
}

#[test]
fn preferences_accept_warm_theme_and_reduce_transparency() {
    let mut prefs = Preferences {
        theme: "warm".into(),
        reduce_transparency: true,
        ..Default::default()
    };
    assert!(prefs.check().is_ok());
    let masked = prefs.masked();
    assert_eq!(masked["theme"], "warm");
    assert_eq!(masked["reduceTransparency"], true);

    prefs.theme = "neon-invalid".into();
    assert!(prefs.check().is_err());
}

#[test]
fn stable_library_view_and_public_projection() {
    let mut library = Library::empty();
    library.profiles.push(super::Profile {
        id: 1,
        sync_uuid: "fixture".into(),
        config: ProfileConfig {
            name: "demo".into(),
            proxy: "http://u:fixture-secret@localhost:8888".into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let bytes = serde_json::to_vec(&library).unwrap();
    let loaded: Library = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&loaded).unwrap(), bytes);
    let view = serde_json::to_string(&loaded.profiles[0].view()).unwrap();
    assert!(view.contains(KEEP_PROXY_SENTINEL));
    assert!(!view.contains("fixture-secret"));
    let snapshot = loaded.public_bytes().unwrap();
    assert_eq!(snapshot, library.public_bytes().unwrap());
    assert!(
        !String::from_utf8(snapshot)
            .unwrap()
            .contains("fixture-secret")
    );
    assert_eq!(
        serde_json::to_string(&super::BookmarkItem {
            title: "demo".into(),
            url: "https://example.org".into()
        })
        .unwrap(),
        r#"{"title":"demo","url":"https://example.org"}"#
    );
}
