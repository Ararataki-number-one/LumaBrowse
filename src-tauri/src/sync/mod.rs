//! LumaPocket Sync v2.0 transport, cryptography, and peer trust module.

use std::sync::Arc;

/// Transport-agnostic UI event callback so `crate::sync` stays decoupled from `tauri::AppHandle`.
pub type SyncEventEmitter = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

pub mod ai_quota;
pub mod blob;
pub mod cloud_sync;
pub mod companions;
pub mod crypto_provider;
pub mod diagnostics;
pub mod events;
pub mod manager;
pub mod node;
pub mod payload;
pub mod proxy_tunnel;
pub mod rpc;
pub mod workbench_sync;

pub use blob::{
    BLOB_CHUNK_BYTES, BLOB_TICKET_TTL_SECS, BlobPullProgress, BlobPullRequest, BlobPullResponse,
    BlobPullResult, BlobService, BlobTicket, BlobTicketStore, compute_file_sha256,
    pull_blob_from_peer, sanitize_received_filename,
};
pub use crypto_provider::pure_rust_quic_crypto_provider;
pub use manager::{
    ActivePairingView, InboxItem, MAX_INBOX_ITEMS, PendingPairView, SyncManager, SyncStatusView,
    render_qr_svg,
};
pub use node::{
    ALPN_BLOB, ALPN_EVENTS, ALPN_PAIR, ALPN_PROXY, ALPN_RPC, BlobConnectionHandler,
    CLOSE_CODE_UNSUPPORTED_ALPN, CLOSE_CODE_UNTRUSTED, MAX_RPC_FRAME_BYTES, PAIRING_CODE_LEN,
    PAIRING_TTL_SECS, PairConfirmHook, PairRequest, PairResponse, PairingSession, ParsedPairingUri,
    PendingPairRequest, ProxyConnectionHandler, RpcError, RpcMethodHandler, RpcRequest,
    RpcResponse, SyncNode, SyncNodeConfig, SyncResult, TrustedPeer, build_pairing_uri, client_pair,
    client_rpc_call, constant_time_eq, generate_pairing_code, load_or_create_secret_key,
    load_secret_key_dpapi, parse_pairing_uri, read_frame, read_json_frame, save_secret_key_dpapi,
    write_frame, write_json_frame,
};
pub use rpc::{
    DownloadStatusTask, RemotePeerTab, SyncedTabInfo, build_rpc_handler,
    fetch_remote_tabs_from_peers,
};
pub use workbench_sync::{
    SyncedCloudBookmark, SyncedMemo, SyncedMemoCheckItem, SyncedWebTool, WorkbenchSyncPayload,
    WorkbenchSyncResponse, WorkbenchSyncStats, build_local_workbench_sync_payload,
    merge_workbench_sync, seed_demo_workbench,
};

#[cfg(test)]
mod tests {
    use age::secrecy::SecretString;
    use flate2::{Compression, read::GzDecoder, write::GzEncoder};
    use std::io::{Read, Write};

    #[test]
    fn age_013_passphrase_scrypt_and_x25519_lpenv_roundtrip() {
        let sample_payload = serde_json::json!({
            "schema": "lumapocket.bundle.v2",
            "exportedAtMs": 1_798_200_000_000_i64,
            "environments": [{
                "syncUuid": uuid::Uuid::new_v4().to_string(),
                "name": "美区运营主力-01",
                "totpSecret": "JBSWY3DPEHPK3PXP"
            }]
        })
        .to_string();

        // Compress via pure-Rust flate2 backend (same pipeline as .lpenv)
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(sample_payload.as_bytes()).expect("gzip write");
        let compressed = gz.finish().expect("gzip finish");

        // 1. Standard age passphrase (scrypt) roundtrip
        let passphrase = SecretString::from("LumaPocket-Sync-v2-Passphrase!2026".to_owned());
        let scrypt_recipient = age::scrypt::Recipient::new(passphrase.clone());
        let encrypted_pass = age::encrypt(&scrypt_recipient, &compressed).expect("age scrypt enc");
        assert!(
            encrypted_pass.starts_with(b"age-encryption.org/v1\n"),
            "ciphertext must carry standard age-encryption.org/v1 header"
        );

        let wrong_id =
            age::scrypt::Identity::new(SecretString::from("wrong-passphrase".to_owned()));
        assert!(
            age::decrypt(&wrong_id, &encrypted_pass).is_err(),
            "wrong passphrase must fail decryption"
        );

        let scrypt_id = age::scrypt::Identity::new(passphrase);
        let decrypted_pass = age::decrypt(&scrypt_id, &encrypted_pass).expect("age scrypt dec");
        assert_eq!(decrypted_pass, compressed);

        let mut gunzip = GzDecoder::new(decrypted_pass.as_slice());
        let mut restored = String::new();
        gunzip.read_to_string(&mut restored).expect("gunzip");
        assert_eq!(restored, sample_payload);

        // 2. Classic X25519 recipient/identity roundtrip (cross-platform age1... interop)
        #[allow(deprecated)]
        let x25519_id = age::x25519::Identity::generate();
        let x25519_pub = x25519_id.to_public();
        assert!(x25519_pub.to_string().starts_with("age1"));

        let encrypted_x25519 = age::encrypt(&x25519_pub, &compressed).expect("age x25519 enc");
        let decrypted_x25519 = age::decrypt(&x25519_id, &encrypted_x25519).expect("age x25519 dec");
        assert_eq!(decrypted_x25519, compressed);

        // Also test ASCII-armored output
        let armored =
            age::encrypt_and_armor(&x25519_pub, sample_payload.as_bytes()).expect("age armor");
        assert!(armored.starts_with("-----BEGIN AGE ENCRYPTED FILE-----"));
        let armored_reader = age::armor::ArmoredReader::new(armored.as_bytes());
        let decryptor = age::Decryptor::new(armored_reader).expect("decryptor armored");
        let mut reader = decryptor
            .decrypt(std::iter::once(&x25519_id as &dyn age::Identity))
            .expect("decrypt armored");
        let mut armored_plain = String::new();
        reader
            .read_to_string(&mut armored_plain)
            .expect("read armored");
        assert_eq!(armored_plain, sample_payload);
    }
}
