use super::bundle::{commit_lpenv_bundle, preview_lpenv_bundle};
use super::cookies::normalize_synced_cookies;
use super::crypto::{LimitedWriter, decrypt_lpenv_bundle, encrypt_lpenv_bundle};
use super::export::build_env_payload;
use super::import::apply_env_payload_to_existing_profile;
use super::types::{
    BUNDLE_SCHEMA_V2, LpenvBundle, MAX_LPENV_CIPHERTEXT_BYTES, MAX_LPENV_GZIP_BYTES,
    MAX_LPENV_RAW_JSON_BYTES, MAX_SYNC_COOKIES, PullModules, SyncedCookie, SyncedVaultEntry,
};
use super::vault::merge_vault_entries;
use crate::accounts::PlatformAccount;
use crate::browser::cookies::CookieItem;
use crate::core::model::{BookmarkItem, Library, Profile, ProfileConfig, now, now_ms};
use crate::sync::node::SyncResult;
use std::io::Write;

#[test]
fn bounded_writers_reject_next_byte() {
    for limit in [
        MAX_LPENV_RAW_JSON_BYTES,
        MAX_LPENV_GZIP_BYTES,
        MAX_LPENV_CIPHERTEXT_BYTES,
    ] {
        let mut w = LimitedWriter::new(limit);
        w.write_all(&vec![0; limit - 1]).unwrap();
        w.write_all(&[1]).unwrap();
        assert!(w.write_all(&[2]).is_err());
        assert_eq!(w.1.len(), limit);
    }
}

#[test]
fn cookie_normalization_rules_samesite_hostonly_dedup_and_2000_cap() {
    let mut raw = vec![
        SyncedCookie {
            name: "sid".into(),
            value: "v1".into(),
            domain: ".Example.COM".into(),
            host_only: true,
            path: "".into(),
            expires: Some(2_000_000_000.0),
            http_only: true,
            secure: false,
            same_site: "None".into(), // must force secure = true!
        },
        SyncedCookie {
            name: "sid".into(),
            value: "v2_newer".into(),
            domain: "example.com".into(),
            host_only: true,
            path: "/".into(),
            expires: Some(2_000_000_100.0),
            http_only: true,
            secure: false,
            same_site: "NO_RESTRICTION".into(),
        },
        SyncedCookie {
            name: "sub".into(),
            value: "domain_cookie".into(),
            domain: ".shop.example.com".into(),
            host_only: false,
            path: "/cart".into(),
            expires: None,
            http_only: false,
            secure: false,
            same_site: "Strict".into(),
        },
    ];

    let norm = normalize_synced_cookies(raw.clone());
    assert_eq!(norm.len(), 2);
    let sid = norm.iter().find(|c| c.name == "sid").unwrap();
    assert_eq!(sid.value, "v2_newer");
    assert_eq!(sid.domain, "example.com"); // leading dot stripped!
    assert!(sid.host_only);
    assert_eq!(sid.same_site, "none");
    assert!(sid.secure, "SameSite=None MUST force secure=true");
    assert_eq!(sid.path, "/");

    // Verify 2000-cookie cap prefers non-expired cookies over expired ones (200 expired + 2050 live)
    raw.clear();
    for i in 0..2250 {
        raw.push(SyncedCookie {
            name: format!("c_{i}"),
            value: format!("val_{i}"),
            domain: "cap.example.com".into(),
            host_only: true,
            path: "/".into(),
            expires: if i < 200 {
                Some(100.0) // expired in 1970
            } else {
                Some((now() as f64) + 86_400.0 + i as f64)
            },
            http_only: false,
            secure: true,
            same_site: "lax".into(),
        });
    }
    let capped = normalize_synced_cookies(raw);
    assert_eq!(capped.len(), MAX_SYNC_COOKIES);
    assert!(
        capped.iter().all(|c| c.expires.unwrap_or(f64::MAX) > 100.0),
        "2000-cap must evict expired cookies before live ones"
    );
}

#[test]
fn vault_merge_totp_normalization_conflict_copy_and_tombstone() {
    let mut lib = Library::empty();
    lib.save_account(
        PlatformAccount {
            id: "acc-001".into(),
            profile_id: 1,
            platform: "Amazon US".into(),
            url: "https://sellercentral.amazon.com/".into(),
            username: "ops@example.com".into(),
            password: "OldPassword#111".into(),
            totp_secret: "JBSWY3DPEHPK3PXP".into(),
            note: "主账号".into(),
            updated: 1_700_000_000,
            updated_ms: 1_700_000_000_000,
        },
        false,
        false,
    )
    .unwrap();
    // Force deterministic older timestamp
    lib.accounts[0].updated = 1_700_000_000;
    lib.accounts[0].updated_ms = 1_700_000_000_000;

    // Incoming newer entry with DIFFERENT password + otpauth:// TOTP secret -> MUST create conflict copy!
    let incoming = vec![
        SyncedVaultEntry {
            id: "acc-001".into(),
            title: "Amazon US".into(),
            url: "https://sellercentral.amazon.com/".into(),
            domain: "sellercentral.amazon.com".into(),
            username: "ops@example.com".into(),
            password: "NewPassword#222".into(),
            totp_secret: "otpauth://totp/Amazon:ops?secret=jbsw-y3dp-ehpk-3pxp".into(),
            note: "手机端修改".into(),
            updated_at_ms: 1_800_000_000_000,
            deleted: false,
        },
        SyncedVaultEntry {
            id: "acc-del".into(),
            title: "Deleted".into(),
            url: String::new(),
            domain: String::new(),
            username: "gone".into(),
            password: String::new(),
            totp_secret: String::new(),
            note: String::new(),
            updated_at_ms: 1_800_000_000_000,
            deleted: true,
        },
    ];

    let stats = merge_vault_entries(&mut lib, &incoming, Some(1));
    assert_eq!(stats.conflicts, 1);
    assert_eq!(
        lib.accounts.len(),
        2,
        "conflict copy must preserve old password"
    );
    let primary = lib.accounts.iter().find(|a| a.id == "acc-001").unwrap();
    assert_eq!(primary.password, "NewPassword#222");
    assert_eq!(primary.totp_secret, "JBSWY3DPEHPK3PXP");

    let conflict = lib
        .accounts
        .iter()
        .find(|a| a.platform.contains("冲突副本"))
        .expect("must create conflict copy entry");
    assert_eq!(conflict.password, "OldPassword#111");
    assert_eq!(conflict.totp_secret, "JBSWY3DPEHPK3PXP");

    // Tombstone prevents resurrecting `acc-del` with an older timestamp
    let stale_resurrect = vec![SyncedVaultEntry {
        id: "acc-del".into(),
        title: "Zombie".into(),
        username: "zombie@test.com".into(),
        password: "pw".into(),
        updated_at_ms: 1_750_000_000_000,
        deleted: false,
        ..Default::default()
    }];
    let tomb_stats = merge_vault_entries(&mut lib, &stale_resurrect, None);
    assert_eq!(tomb_stats.ignored_stale, 1);
    assert!(lib.accounts.iter().all(|a| a.id != "acc-del"));
}

#[test]
fn desktop_46_item_fingerprint_zero_byte_mutation_on_phone_push() {
    let mut lib = Library::seed_defaults();
    let profile_id = lib.profiles[0].id;
    lib.profiles[0].sync_to_phone = true;
    let orig_fp_json = serde_json::to_string(&lib.profiles[0].config.fingerprint).unwrap();

    let mut payload = build_env_payload(&lib, &lib.profiles[0], &[], &[], PullModules::all());
    // Simulate phone modifying desktop field maliciously/accidentally & attaching mobile fp
    payload.fingerprints.desktop = Some(serde_json::json!({
        "os": "android",
        "userAgent": "EvilPhoneOverwrite/1.0",
        "seed": 999999
    }));
    payload.fingerprints.mobile = Some(serde_json::json!({
        "androidModel": "OPPO Find X8",
        "userAgent": "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36"
    }));
    payload.tabs.urls = vec!["https://example.com/mobile-tab".into()];

    let (summary, _) =
        apply_env_payload_to_existing_profile(&mut lib, profile_id, &payload, true, true).unwrap();
    assert!(summary.desktop_fingerprint_preserved);
    let after_fp_json = serde_json::to_string(&lib.profiles[0].config.fingerprint).unwrap();
    assert_eq!(
        orig_fp_json, after_fp_json,
        "desktop 46-item fingerprint MUST be 100% byte-identical after phone push!"
    );
    assert_eq!(
        lib.profiles[0].mobile_fingerprint.as_ref().unwrap()["androidModel"],
        "OPPO Find X8"
    );
    assert!(lib.profiles[0].phone_handoff_pending);
}

#[test]
fn profile_migration_and_clone_uuid_isolation() {
    let mut lib = Library::empty();
    // Legacy profile without sync_uuid
    lib.profiles.push(Profile {
        id: 1,
        config: ProfileConfig {
            name: "Legacy".into(),
            ..Default::default()
        },
        sync_uuid: String::new(),
        sync_to_phone: true,
        ..Default::default()
    });
    lib.next_id = 2;
    assert!(lib.ensure_sync_uuids());
    let orig_uuid = lib.profiles[0].sync_uuid.clone();
    assert!(uuid::Uuid::parse_str(&orig_uuid).is_ok());

    let cloned = lib.clone_profile(1).unwrap();
    assert!(uuid::Uuid::parse_str(&cloned.sync_uuid).is_ok());
    assert_ne!(
        cloned.sync_uuid, orig_uuid,
        "cloned profile must get fresh sync_uuid"
    );
    assert!(
        !cloned.sync_to_phone,
        "cloned profile must default sync_to_phone=false"
    );
}

#[test]
fn lpenv_age_passphrase_and_x25519_export_preview_import_roundtrip() -> SyncResult<()> {
    let mut src_lib = Library::seed_defaults();
    let pid = src_lib.profiles[0].id;
    src_lib.profiles[0].config.name = "美区主力-01".into();
    src_lib.profiles[0].config.proxy = "socks5://ops:ProxyPass!9@203.0.113.10:1080".into();
    src_lib.profiles[0].sync_to_phone = true;
    src_lib.profiles[0].mobile_fingerprint = Some(serde_json::json!({ "device": "Pixel 9" }));
    src_lib.profiles[0]
        .set_bookmarks(vec![BookmarkItem {
            title: "后台".into(),
            url: "https://example.com/admin".into(),
        }])
        .unwrap();
    src_lib
        .save_account(
            PlatformAccount {
                id: "acc-lpenv-1".into(),
                profile_id: pid,
                platform: "Shopify".into(),
                url: "https://admin.shopify.com/".into(),
                username: "boss@shop.test".into(),
                password: "ShopSuperSecret!42".into(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                note: "主力店".into(),
                updated: now(),
                updated_ms: now_ms(),
            },
            false,
            false,
        )
        .unwrap();

    let src_cookies = vec![CookieItem {
        name: "session_id".into(),
        value: "cookie_secret_val".into(),
        domain: ".example.com".into(),
        path: "/".into(),
        expires: Some((now() as f64) + 3600.0),
        http_only: true,
        secure: false,
        same_site: "none".into(),
    }];

    let payload = build_env_payload(
        &src_lib,
        &src_lib.profiles[0],
        &src_cookies,
        &["https://example.com/dashboard".into()],
        PullModules::all(),
    );
    let bundle = LpenvBundle {
        ai_quota_pool: None,
        vault: vec![],
        workbench: None,
        schema: BUNDLE_SCHEMA_V2.into(),
        exported_at_ms: now_ms(),
        environments: vec![payload],
    };

    // 1. Passphrase scrypt roundtrip + wrong passphrase rejection
    let bytes = encrypt_lpenv_bundle(&bundle, Some("StrongPass!2026"), None, false)?;
    assert!(bytes.starts_with(b"age-encryption.org/v1\n"));
    assert!(decrypt_lpenv_bundle(&bytes, Some("WrongPass"), None).is_err());

    let decoded = decrypt_lpenv_bundle(&bytes, Some("StrongPass!2026"), None)?;
    assert_eq!(decoded.environments.len(), 1);
    assert!(decoded.environments[0].cookies[0].secure); // SameSite=none forced secure=true

    // Preview against empty target library -> action == "new"
    let mut dst_lib = Library::empty();
    let preview_new = preview_lpenv_bundle(&dst_lib, &decoded);
    assert_eq!(preview_new.new_count, 1);
    assert_eq!(preview_new.update_count, 0);
    assert_eq!(preview_new.environments[0].action, "new");

    let (imp_report, staged_cookies) = commit_lpenv_bundle(&mut dst_lib, &decoded, &[])?;
    assert_eq!(imp_report.created_profiles, 1);
    assert_eq!(imp_report.cookies_staged, 1);
    assert_eq!(imp_report.vault.added, 1);
    assert_eq!(staged_cookies.len(), 1);
    assert_eq!(dst_lib.profiles[0].config.name, "美区主力-01");
    assert_eq!(
        dst_lib.profiles[0].config.proxy,
        "socks5://ops:ProxyPass%219@203.0.113.10:1080"
    );

    // Preview again against dst_lib -> action == "update" + desktop_fingerprint_preserved == true
    let preview_upd = preview_lpenv_bundle(&dst_lib, &decoded);
    assert_eq!(preview_upd.update_count, 1);
    assert!(preview_upd.environments[0].desktop_fingerprint_preserved);

    // 2. X25519 armored roundtrip
    #[allow(deprecated)]
    let id_x = age::x25519::Identity::generate();
    let pub_x = id_x.to_public().to_string();
    use age::secrecy::ExposeSecret;
    let sec_x = id_x.to_string();
    let armored = encrypt_lpenv_bundle(&bundle, None, Some(&pub_x), true)?;
    assert!(armored.starts_with(b"-----BEGIN AGE ENCRYPTED FILE-----"));
    let decoded_x = decrypt_lpenv_bundle(&armored, None, Some(sec_x.expose_secret()))?;
    assert_eq!(
        decoded_x.environments[0].sync_uuid,
        bundle.environments[0].sync_uuid
    );

    Ok(())
}
