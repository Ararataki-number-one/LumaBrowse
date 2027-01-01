use super::*;

#[test]
fn chacha20_hp_max_counter_and_provider_token_key_safety() {
    // Edge case: ChaCha20 header protection sample with counter == u32::MAX (0xFFFF_FFFF)
    let hp = ChaCha20HeaderProtectionKey::new(AeadKey::from([0x42u8; 32]));
    let sample_max_ctr = [
        0xff, 0xff, 0xff, 0xff, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0x0c,
    ];
    let mut first = 0x41u8; // short header, 2-byte pn
    let mut pn = [0x12u8, 0x34u8];
    quic::HeaderProtectionKey::encrypt_in_place(&hp, &sample_max_ctr, &mut first, &mut pn)
        .expect("encrypt max counter");
    quic::HeaderProtectionKey::decrypt_in_place(&hp, &sample_max_ctr, &mut first, &mut pn)
        .expect("decrypt max counter");
    assert_eq!(first, 0x41);
    assert_eq!(pn, [0x12, 0x34]);

    // Verify provider's first TLS 1.3 suite accepts 32-byte key (required by iroh RustlsTokenKey)
    let provider = pure_rust_quic_crypto_provider();
    let first_tls13 = provider
        .cipher_suites
        .iter()
        .filter_map(|s| s.tls13())
        .next()
        .expect("provider must expose TLS 1.3 suites");
    assert_eq!(first_tls13.aead_alg.key_len(), 32);
    let _enc = first_tls13
        .aead_alg
        .encrypter(AeadKey::from([0x11u8; 32]), Iv::new([0x22u8; 12]));
    // Verify all 3 TLS 1.3 suites have QUIC algorithms attached
    let tls13_quic_count = provider
        .cipher_suites
        .iter()
        .filter_map(|s| s.tls13())
        .filter(|s| s.quic.is_some())
        .count();
    assert_eq!(tls13_quic_count, 3);
}
