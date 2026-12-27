use super::dto::VaultSyncParams;
use super::session_io::unpack_env_pull_result;
use crate::sync::payload::SyncedEnvPayload;
use serde_json::json;

use crate::sync::payload::ENV_SCHEMA_V2;

#[test]
fn vault_sync_params_accepts_canonical_items_and_legacy_entries_alias() {
    let entry_json = json!({
        "id": "vault-alias-1",
        "title": "Amazon",
        "url": "https://sellercentral.amazon.com/",
        "domain": "sellercentral.amazon.com",
        "username": "ops@example.com",
        "password": "Secret!123",
        "totpSecret": "JBSWY3DPEHPK3PXP",
        "note": "alias check",
        "updatedAtMs": 1_800_000_000_000_i64,
        "deleted": false
    });

    let canonical: VaultSyncParams = serde_json::from_value(json!({
        "sinceMs": 100,
        "items": [entry_json.clone()]
    }))
    .expect("canonical items must deserialize");
    assert_eq!(canonical.since_ms, Some(100));
    assert_eq!(canonical.items.len(), 1);
    assert_eq!(canonical.items[0].id, "vault-alias-1");

    let legacy: VaultSyncParams = serde_json::from_value(json!({
        "sinceMs": 200,
        "entries": [entry_json]
    }))
    .expect("legacy entries alias must deserialize");
    assert_eq!(legacy.since_ms, Some(200));
    assert_eq!(legacy.items.len(), 1);
    assert_eq!(legacy.items[0].id, "vault-alias-1");
    assert_eq!(legacy.items[0].totp_secret, "JBSWY3DPEHPK3PXP");
}

#[test]
fn large_payload_move_preserves_shape() {
    let perf = std::env::var_os("LUMA_PERF_RUST").is_some();
    for mb in [1, 4, 8] {
        let bytes = mb * 1024 * 1024 - 1024;
        let mut copy = Vec::new();
        let mut moved = Vec::new();
        for _ in 0..if perf { 30 } else { 1 } {
            let bare = json!({"schema":ENV_SCHEMA_V2,"syncUuid":"11111111-2222-3333-4444-555555555555","revision":3,"updatedAtMs":1800000000000i64,"identity":{"name":"fixture"},"fingerprints":{"mobile":{"padding":"x".repeat(bytes)}}});
            let wrapped = json!({"payload":bare});
            assert!(
                serde_json::to_vec(&wrapped).unwrap().len()
                    <= crate::sync::node::MAX_RPC_FRAME_BYTES
            );
            let t = std::time::Instant::now();
            let old: SyncedEnvPayload =
                serde_json::from_value(wrapped.get("payload").cloned().unwrap()).unwrap();
            copy.push(t.elapsed().as_nanos());
            let t = std::time::Instant::now();
            let current = unpack_env_pull_result(wrapped).unwrap();
            moved.push(t.elapsed().as_nanos());
            assert_eq!(current.sync_uuid, old.sync_uuid);
        }
        copy.sort();
        moved.sort();
        let p = (copy.len() * 95).div_ceil(100) - 1;
        println!(
            "PERF rpc_unwrap size_mib={mb} legacy_p95_ns={} current_p95_ns={}",
            copy[p], moved[p]
        );
    }
}
#[test]
fn env_pull_unpack_accepts_wrapped_and_bare_payload() {
    let bare = json!({
        "schema": ENV_SCHEMA_V2,
        "syncUuid": "11111111-2222-3333-4444-555555555555",
        "revision": 3,
        "updatedAtMs": 1_800_000_000_000_i64,
        "identity": { "name": "Wrapped-Check" },
        "fingerprints": {}
    });

    let from_wrapped = unpack_env_pull_result(json!({ "payload": bare.clone() }))
        .expect("wrapped payload must unpack");
    assert_eq!(from_wrapped.schema, ENV_SCHEMA_V2);
    assert_eq!(from_wrapped.identity.name, "Wrapped-Check");

    let from_bare = unpack_env_pull_result(bare).expect("bare payload must also unpack");
    assert_eq!(from_bare.sync_uuid, "11111111-2222-3333-4444-555555555555");
    assert_eq!(from_bare.revision, 3);
}

#[test]
fn env_list_item_keeps_exact_wire_bytes() {
    let raw=br#"{"syncUuid":"p1","profileId":1,"revision":42,"running":false,"name":"demo","group":"","color":0,"favorite":false,"activeUrls":[],"updatedAtMs":0,"bookmarksCount":0,"hasProxy":true}"#;
    let item: super::EnvListItem = serde_json::from_slice(raw).unwrap();
    assert_eq!(serde_json::to_vec(&item).unwrap(), raw);
}
