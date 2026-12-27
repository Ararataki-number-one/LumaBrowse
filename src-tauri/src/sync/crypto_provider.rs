//! Pure-Rust `rustls` QUIC `CryptoProvider` built on `rustls-rustcrypto` + RustCrypto AEAD/ECB/ChaCha20.
//!
//! Enables `iroh 1.7.0` (`noq 1.7.0`) to compile and run on `x86_64-pc-windows-gnu` with ZERO C compiler
//! while remaining 100% wire-compatible with RFC 9001 (QUIC v1), RFC 9369 (QUIC v2), and QUIC Multipath
//! implementations (including `ring` / `aws-lc-rs` / `iroh-android:2.0.0`).

use std::sync::Arc;

use aead::{AeadCore, AeadInOut, KeyInit};
use aes::{Aes128Enc, Aes256Enc, Block as AesBlock};
use aes_gcm::{Aes128Gcm, Aes256Gcm};
use chacha20::{ChaCha20, Key as ChaChaKey, Nonce as ChaChaNonce};
use chacha20poly1305::ChaCha20Poly1305;
use cipher::{
    BlockCipherEncrypt, KeyIvInit, StreamCipher, StreamCipherSeek,
    consts::{U12, U16},
};
use rustls::crypto::cipher::{AeadKey, Iv, Nonce};
use rustls::crypto::{CipherSuiteCommon, CryptoProvider};
use rustls::{Error, SupportedCipherSuite, Tls13CipherSuite, quic};

const QUIC_SAMPLE_LEN: usize = 16;
const QUIC_TAG_LEN: usize = 16;

// RFC 9001 Section B.1.1 & B.1.2 (AES-GCM limits)
const AES_GCM_QUIC_CONFIDENTIALITY_LIMIT: u64 = 1 << 23;
const AES_GCM_QUIC_INTEGRITY_LIMIT: u64 = 1 << 52;

// RFC 9001 Section 6.6 (ChaCha20-Poly1305 limits)
const CHACHA20_QUIC_CONFIDENTIALITY_LIMIT: u64 = u64::MAX;
const CHACHA20_QUIC_INTEGRITY_LIMIT: u64 = 1 << 36;

/// Applies or removes RFC 9001 Section 5.4.1 QUIC header protection in place.
fn apply_header_protection_mask(
    mask: [u8; 5],
    first: &mut u8,
    packet_number: &mut [u8],
    masked: bool,
) -> Result<(), Error> {
    let first_mask = mask[0];
    let pn_mask = &mask[1..];

    if packet_number.len() > pn_mask.len() {
        return Err(Error::General("packet number too long".into()));
    }

    const LONG_HEADER_FORM: u8 = 0x80;
    let bits = if *first & LONG_HEADER_FORM == LONG_HEADER_FORM {
        0x0f // Long header: low 4 bits masked
    } else {
        0x1f // Short header: low 5 bits masked
    };

    let first_plain = if masked {
        // When unmasking, inspect pn_len bits after removing the mask.
        *first ^ (first_mask & bits)
    } else {
        // When masking, inspect pn_len bits before applying the mask.
        *first
    };
    let pn_len = (first_plain & 0x03) as usize + 1;

    *first ^= first_mask & bits;
    for (dst, m) in packet_number.iter_mut().zip(pn_mask).take(pn_len) {
        *dst ^= m;
    }
    Ok(())
}

/// RFC 9001 Section 5.4.3 AES-128-ECB QUIC Header Protection Key.
struct Aes128HeaderProtectionKey(Option<Aes128Enc>);

impl Aes128HeaderProtectionKey {
    fn new(key: AeadKey) -> Self {
        let cipher = Aes128Enc::new_from_slice(key.as_ref()).ok();
        Self(cipher)
    }

    fn new_mask(&self, sample: &[u8]) -> Result<[u8; 5], Error> {
        let mut block = AesBlock::try_from(sample)
            .map_err(|_| Error::General("sample of invalid length".into()))?;
        self.0
            .as_ref()
            .ok_or_else(|| Error::General("invalid AES header protection key length".into()))?
            .encrypt_block(&mut block);
        let mut mask = [0u8; 5];
        mask.copy_from_slice(&block[..5]);
        Ok(mask)
    }
}

impl quic::HeaderProtectionKey for Aes128HeaderProtectionKey {
    fn encrypt_in_place(
        &self,
        sample: &[u8],
        first: &mut u8,
        packet_number: &mut [u8],
    ) -> Result<(), Error> {
        let mask = self.new_mask(sample)?;
        apply_header_protection_mask(mask, first, packet_number, false)
    }

    fn decrypt_in_place(
        &self,
        sample: &[u8],
        first: &mut u8,
        packet_number: &mut [u8],
    ) -> Result<(), Error> {
        let mask = self.new_mask(sample)?;
        apply_header_protection_mask(mask, first, packet_number, true)
    }

    #[inline]
    fn sample_len(&self) -> usize {
        QUIC_SAMPLE_LEN
    }
}

/// RFC 9001 Section 5.4.3 AES-256-ECB QUIC Header Protection Key.
struct Aes256HeaderProtectionKey(Option<Aes256Enc>);

impl Aes256HeaderProtectionKey {
    fn new(key: AeadKey) -> Self {
        let cipher = Aes256Enc::new_from_slice(key.as_ref()).ok();
        Self(cipher)
    }

    fn new_mask(&self, sample: &[u8]) -> Result<[u8; 5], Error> {
        let mut block = AesBlock::try_from(sample)
            .map_err(|_| Error::General("sample of invalid length".into()))?;
        self.0
            .as_ref()
            .ok_or_else(|| Error::General("invalid AES header protection key length".into()))?
            .encrypt_block(&mut block);
        let mut mask = [0u8; 5];
        mask.copy_from_slice(&block[..5]);
        Ok(mask)
    }
}

impl quic::HeaderProtectionKey for Aes256HeaderProtectionKey {
    fn encrypt_in_place(
        &self,
        sample: &[u8],
        first: &mut u8,
        packet_number: &mut [u8],
    ) -> Result<(), Error> {
        let mask = self.new_mask(sample)?;
        apply_header_protection_mask(mask, first, packet_number, false)
    }

    fn decrypt_in_place(
        &self,
        sample: &[u8],
        first: &mut u8,
        packet_number: &mut [u8],
    ) -> Result<(), Error> {
        let mask = self.new_mask(sample)?;
        apply_header_protection_mask(mask, first, packet_number, true)
    }

    #[inline]
    fn sample_len(&self) -> usize {
        QUIC_SAMPLE_LEN
    }
}

/// RFC 9001 Section 5.4.4 ChaCha20 QUIC Header Protection Key.
///
/// Stores `AeadKey` directly so key material is automatically zeroized on drop.
struct ChaCha20HeaderProtectionKey {
    key: AeadKey,
}

impl ChaCha20HeaderProtectionKey {
    fn new(key: AeadKey) -> Self {
        Self { key }
    }

    fn new_mask(&self, sample: &[u8]) -> Result<[u8; 5], Error> {
        if sample.len() != QUIC_SAMPLE_LEN {
            return Err(Error::General("sample of invalid length".into()));
        }
        // RFC 9001 Section 5.4.4:
        // counter = sample[0..4] (32-bit little-endian)
        // nonce   = sample[4..16] (96-bit)
        // mask    = ChaCha20(hp_key, counter, nonce, {0,0,0,0,0})
        let counter_bytes: [u8; 4] = sample[0..4]
            .try_into()
            .map_err(|_| Error::General("sample of invalid length".into()))?;
        let counter = u32::from_le_bytes(counter_bytes);
        let nonce = ChaChaNonce::try_from(&sample[4..16])
            .map_err(|_| Error::General("sample of invalid length".into()))?;
        let key = ChaChaKey::try_from(self.key.as_ref())
            .map_err(|_| Error::General("invalid chacha20 hp key length".into()))?;

        let mut cipher = ChaCha20::new(&key, &nonce);
        cipher.seek(u64::from(counter) * 64);
        let mut mask = [0u8; 5];
        // Safe: only 5 bytes are drawn from a single 64-byte block, so even counter == u32::MAX
        // never overflows the 32-bit block counter.
        cipher.unchecked_write_keystream(&mut mask);
        Ok(mask)
    }
}

impl quic::HeaderProtectionKey for ChaCha20HeaderProtectionKey {
    fn encrypt_in_place(
        &self,
        sample: &[u8],
        first: &mut u8,
        packet_number: &mut [u8],
    ) -> Result<(), Error> {
        let mask = self.new_mask(sample)?;
        apply_header_protection_mask(mask, first, packet_number, false)
    }

    fn decrypt_in_place(
        &self,
        sample: &[u8],
        first: &mut u8,
        packet_number: &mut [u8],
    ) -> Result<(), Error> {
        let mask = self.new_mask(sample)?;
        apply_header_protection_mask(mask, first, packet_number, true)
    }

    #[inline]
    fn sample_len(&self) -> usize {
        QUIC_SAMPLE_LEN
    }
}

/// Zero-allocation generic RFC 9001 Section 5.3 + QUIC Multipath PacketKey.
struct QuicAeadPacketKey<A> {
    // The rustls constructor is infallible. Reject malformed key material
    // on the first operation instead of panicking or substituting a key.
    cipher: Option<A>,
    iv: Iv,
    confidentiality_limit: u64,
    integrity_limit: u64,
}

impl<A> QuicAeadPacketKey<A>
where
    A: AeadInOut + AeadCore<NonceSize = U12, TagSize = U16> + KeyInit + Send + Sync,
{
    fn new(key: AeadKey, iv: Iv, confidentiality_limit: u64, integrity_limit: u64) -> Self {
        Self::new_from_slice(key.as_ref(), iv, confidentiality_limit, integrity_limit)
    }

    fn new_from_slice(
        key: &[u8],
        iv: Iv,
        confidentiality_limit: u64,
        integrity_limit: u64,
    ) -> Self {
        let cipher = A::new_from_slice(key).ok();
        Self {
            cipher,
            iv,
            confidentiality_limit,
            integrity_limit,
        }
    }

    fn seal_with_nonce(
        &self,
        nonce_bytes: [u8; 12],
        header: &[u8],
        payload: &mut [u8],
    ) -> Result<quic::Tag, Error> {
        let nonce = aead::Nonce::<A>::from(nonce_bytes);
        let tag = self
            .cipher
            .as_ref()
            .ok_or(Error::EncryptError)?
            .encrypt_inout_detached(&nonce, header, payload.into())
            .map_err(|_| Error::EncryptError)?;
        Ok(quic::Tag::from(tag.as_ref()))
    }

    fn open_with_nonce<'a>(
        &self,
        nonce_bytes: [u8; 12],
        header: &[u8],
        payload: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        if payload.len() < QUIC_TAG_LEN {
            return Err(Error::DecryptError);
        }
        let plain_len = payload.len() - QUIC_TAG_LEN;
        let (ciphertext, tag_slice) = payload.split_at_mut(plain_len);
        let tag = aead::Tag::<A>::try_from(&*tag_slice).map_err(|_| Error::DecryptError)?;
        let nonce = aead::Nonce::<A>::from(nonce_bytes);
        self.cipher
            .as_ref()
            .ok_or(Error::DecryptError)?
            .decrypt_inout_detached(&nonce, header, ciphertext.into(), &tag)
            .map_err(|_| Error::DecryptError)?;
        Ok(&payload[..plain_len])
    }
}

impl<A> quic::PacketKey for QuicAeadPacketKey<A>
where
    A: AeadInOut + AeadCore<NonceSize = U12, TagSize = U16> + KeyInit + Send + Sync,
{
    fn encrypt_in_place(
        &self,
        packet_number: u64,
        header: &[u8],
        payload: &mut [u8],
    ) -> Result<quic::Tag, Error> {
        let nonce = Nonce::new(&self.iv, packet_number).0;
        self.seal_with_nonce(nonce, header, payload)
    }

    fn encrypt_in_place_for_path(
        &self,
        path_id: u32,
        packet_number: u64,
        header: &[u8],
        payload: &mut [u8],
    ) -> Result<quic::Tag, Error> {
        let nonce = Nonce::for_path(path_id, &self.iv, packet_number).0;
        self.seal_with_nonce(nonce, header, payload)
    }

    fn decrypt_in_place<'a>(
        &self,
        packet_number: u64,
        header: &[u8],
        payload: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        let nonce = Nonce::new(&self.iv, packet_number).0;
        self.open_with_nonce(nonce, header, payload)
    }

    fn decrypt_in_place_for_path<'a>(
        &self,
        path_id: u32,
        packet_number: u64,
        header: &[u8],
        payload: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        let nonce = Nonce::for_path(path_id, &self.iv, packet_number).0;
        self.open_with_nonce(nonce, header, payload)
    }

    #[inline]
    fn tag_len(&self) -> usize {
        QUIC_TAG_LEN
    }

    #[inline]
    fn confidentiality_limit(&self) -> u64 {
        self.confidentiality_limit
    }

    #[inline]
    fn integrity_limit(&self) -> u64 {
        self.integrity_limit
    }
}

struct Aes128GcmQuicAlg;

impl quic::Algorithm for Aes128GcmQuicAlg {
    fn packet_key(&self, key: AeadKey, iv: Iv) -> Box<dyn quic::PacketKey> {
        Box::new(QuicAeadPacketKey::<Aes128Gcm>::new(
            key,
            iv,
            AES_GCM_QUIC_CONFIDENTIALITY_LIMIT,
            AES_GCM_QUIC_INTEGRITY_LIMIT,
        ))
    }

    fn header_protection_key(&self, key: AeadKey) -> Box<dyn quic::HeaderProtectionKey> {
        Box::new(Aes128HeaderProtectionKey::new(key))
    }

    #[inline]
    fn aead_key_len(&self) -> usize {
        16
    }
}

struct Aes256GcmQuicAlg;

impl quic::Algorithm for Aes256GcmQuicAlg {
    fn packet_key(&self, key: AeadKey, iv: Iv) -> Box<dyn quic::PacketKey> {
        Box::new(QuicAeadPacketKey::<Aes256Gcm>::new(
            key,
            iv,
            AES_GCM_QUIC_CONFIDENTIALITY_LIMIT,
            AES_GCM_QUIC_INTEGRITY_LIMIT,
        ))
    }

    fn header_protection_key(&self, key: AeadKey) -> Box<dyn quic::HeaderProtectionKey> {
        Box::new(Aes256HeaderProtectionKey::new(key))
    }

    #[inline]
    fn aead_key_len(&self) -> usize {
        32
    }
}

struct ChaCha20Poly1305QuicAlg;

impl quic::Algorithm for ChaCha20Poly1305QuicAlg {
    fn packet_key(&self, key: AeadKey, iv: Iv) -> Box<dyn quic::PacketKey> {
        Box::new(QuicAeadPacketKey::<ChaCha20Poly1305>::new(
            key,
            iv,
            CHACHA20_QUIC_CONFIDENTIALITY_LIMIT,
            CHACHA20_QUIC_INTEGRITY_LIMIT,
        ))
    }

    fn header_protection_key(&self, key: AeadKey) -> Box<dyn quic::HeaderProtectionKey> {
        Box::new(ChaCha20HeaderProtectionKey::new(key))
    }

    #[inline]
    fn aead_key_len(&self) -> usize {
        32
    }
}

static AES_128_GCM_QUIC: Aes128GcmQuicAlg = Aes128GcmQuicAlg;
static AES_256_GCM_QUIC: Aes256GcmQuicAlg = Aes256GcmQuicAlg;
static CHACHA20_POLY1305_QUIC: ChaCha20Poly1305QuicAlg = ChaCha20Poly1305QuicAlg;

// Used exclusively in static initializers. A mismatched suite is a compile error.
const fn unwrap_tls13(suite: SupportedCipherSuite) -> &'static Tls13CipherSuite {
    match suite {
        SupportedCipherSuite::Tls13(s) => s,
        _ => panic!("expected TLS 1.3 cipher suite"),
    }
}

static TLS13_AES_256_GCM_SHA384_SUITE: Tls13CipherSuite = {
    let base = unwrap_tls13(rustls_rustcrypto::TLS13_AES_256_GCM_SHA384);
    Tls13CipherSuite {
        common: CipherSuiteCommon {
            suite: base.common.suite,
            hash_provider: base.common.hash_provider,
            confidentiality_limit: 1 << 24,
        },
        hkdf_provider: base.hkdf_provider,
        aead_alg: base.aead_alg,
        quic: Some(&AES_256_GCM_QUIC),
    }
};

static TLS13_AES_128_GCM_SHA256_SUITE: Tls13CipherSuite = {
    let base = unwrap_tls13(rustls_rustcrypto::TLS13_AES_128_GCM_SHA256);
    Tls13CipherSuite {
        common: CipherSuiteCommon {
            suite: base.common.suite,
            hash_provider: base.common.hash_provider,
            confidentiality_limit: 1 << 24,
        },
        hkdf_provider: base.hkdf_provider,
        aead_alg: base.aead_alg,
        quic: Some(&AES_128_GCM_QUIC),
    }
};

static TLS13_CHACHA20_POLY1305_SHA256_SUITE: Tls13CipherSuite = {
    let base = unwrap_tls13(rustls_rustcrypto::TLS13_CHACHA20_POLY1305_SHA256);
    Tls13CipherSuite {
        common: CipherSuiteCommon {
            suite: base.common.suite,
            hash_provider: base.common.hash_provider,
            confidentiality_limit: u64::MAX,
        },
        hkdf_provider: base.hkdf_provider,
        aead_alg: base.aead_alg,
        quic: Some(&CHACHA20_POLY1305_QUIC),
    }
};

/// Returns a 100% pure-Rust `rustls::crypto::CryptoProvider` with full RFC 9001 QUIC support.
///
/// Cipher suite ordering places `TLS13_AES_256_GCM_SHA384` (32-byte key) first — matching
/// `rustls`'s `ring` provider so `iroh`'s internal `RustlsTokenKey` (which uses a 32-byte key with
/// the first TLS 1.3 cipher suite) always succeeds without key-length mismatch.
pub fn pure_rust_quic_crypto_provider() -> Arc<CryptoProvider> {
    let base = rustls_rustcrypto::provider();
    let mut cipher_suites = Vec::with_capacity(base.cipher_suites.len());
    // TLS 1.3 QUIC-enabled cipher suites first (matching rustls ring order)
    cipher_suites.push(SupportedCipherSuite::Tls13(&TLS13_AES_256_GCM_SHA384_SUITE));
    cipher_suites.push(SupportedCipherSuite::Tls13(&TLS13_AES_128_GCM_SHA256_SUITE));
    cipher_suites.push(SupportedCipherSuite::Tls13(
        &TLS13_CHACHA20_POLY1305_SHA256_SUITE,
    ));
    // Preserve TLS 1.2 suites for HTTPS relay / DNS compatibility
    for suite in base.cipher_suites {
        if matches!(suite, SupportedCipherSuite::Tls12(_)) {
            cipher_suites.push(suite);
        }
    }

    Arc::new(CryptoProvider {
        cipher_suites,
        kx_groups: base.kx_groups,
        signature_verification_algorithms: base.signature_verification_algorithms,
        secure_random: base.secure_random,
        key_provider: base.key_provider,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::Side;
    use rustls::crypto::tls13::{Hkdf, OkmBlock};
    use rustls::quic::{Algorithm, Keys, PacketKey as _, Version};

    #[test]
    fn invalid_key_sizes_fail_closed() {
        let header = Aes128HeaderProtectionKey::new(AeadKey::from([0u8; 32]));
        assert!(header.new_mask(&[0; 16]).is_err());
        let packet = QuicAeadPacketKey::<Aes256Gcm>::new_from_slice(&[], Iv::new([0; 12]), 1, 1);
        assert!(packet.seal_with_nonce([0; 12], &[], &mut []).is_err());
        assert!(packet.open_with_nonce([0; 12], &[], &mut [0; 16]).is_err());
    }

    fn hkdf_expand_label_vec(hkdf: &dyn Hkdf, secret: &[u8], label: &[u8], len: usize) -> Vec<u8> {
        let expander = hkdf.expander_for_okm(&OkmBlock::new(secret));
        let full_label_len = 6 + label.len();
        let mut info = Vec::with_capacity(2 + 1 + full_label_len + 1);
        info.extend_from_slice(&(len as u16).to_be_bytes());
        info.push(full_label_len as u8);
        info.extend_from_slice(b"tls13 ");
        info.extend_from_slice(label);
        info.push(0); // empty context
        let mut out = vec![0u8; len];
        expander
            .expand_slice(&[&info], &mut out)
            .expect("hkdf expand label");
        out
    }

    #[test]
    fn rfc9001_appendix_a3_server_initial_v1_and_roundtrip() {
        // RFC 9001 Appendix A.3: Server Initial Packet (QUIC v1, AES-128-GCM + AES-128-ECB HP)
        let dcid = [0x83, 0x94, 0xc8, 0xf0, 0x3e, 0x51, 0x57, 0x08];
        let server_keys = Keys::initial(
            Version::V1,
            &TLS13_AES_128_GCM_SHA256_SUITE,
            &AES_128_GCM_QUIC,
            &dcid,
            Side::Server,
        );
        let client_keys = Keys::initial(
            Version::V1,
            &TLS13_AES_128_GCM_SHA256_SUITE,
            &AES_128_GCM_QUIC,
            &dcid,
            Side::Client,
        );

        let mut server_header = [
            0xc1, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0xf0, 0x67, 0xa5, 0x50, 0x2a, 0x42, 0x62,
            0xb5, 0x00, 0x40, 0x75, 0x00, 0x01,
        ];
        let plain_payload = [
            0x02, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00, 0x40, 0x5a, 0x02, 0x00, 0x00, 0x56, 0x03,
            0x03, 0xee, 0xfc, 0xe7, 0xf7, 0xb3, 0x7b, 0xa1, 0xd1, 0x63, 0x2e, 0x96, 0x67, 0x78,
            0x25, 0xdd, 0xf7, 0x39, 0x88, 0xcf, 0xc7, 0x98, 0x25, 0xdf, 0x56, 0x6d, 0xc5, 0x43,
            0x0b, 0x9a, 0x04, 0x5a, 0x12, 0x00, 0x13, 0x01, 0x00, 0x00, 0x2e, 0x00, 0x33, 0x00,
            0x24, 0x00, 0x1d, 0x00, 0x20, 0x9d, 0x3c, 0x94, 0x0d, 0x89, 0x69, 0x0b, 0x84, 0xd0,
            0x8a, 0x60, 0x99, 0x3c, 0x14, 0x4e, 0xca, 0x68, 0x4d, 0x10, 0x81, 0x28, 0x7c, 0x83,
            0x4d, 0x53, 0x11, 0xbc, 0xf3, 0x2b, 0xb9, 0xda, 0x1a, 0x00, 0x2b, 0x00, 0x02, 0x03,
            0x04,
        ];
        let mut server_payload = plain_payload;

        let tag = server_keys
            .local
            .packet
            .encrypt_in_place(1, &server_header, &mut server_payload)
            .expect("encrypt server initial");

        let (first, rest) = server_header.split_at_mut(1);
        let rest_len = rest.len();
        server_keys
            .local
            .header
            .encrypt_in_place(
                &server_payload[2..18],
                &mut first[0],
                &mut rest[rest_len - 2..],
            )
            .expect("protect server initial header");

        let mut wire = server_header.to_vec();
        wire.extend_from_slice(&server_payload);
        wire.extend_from_slice(tag.as_ref());

        // Official RFC 9001 Appendix A.3 protected packet bytes
        let expected_wire: [u8; 135] = [
            0xcf, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0xf0, 0x67, 0xa5, 0x50, 0x2a, 0x42, 0x62,
            0xb5, 0x00, 0x40, 0x75, 0xc0, 0xd9, 0x5a, 0x48, 0x2c, 0xd0, 0x99, 0x1c, 0xd2, 0x5b,
            0x0a, 0xac, 0x40, 0x6a, 0x58, 0x16, 0xb6, 0x39, 0x41, 0x00, 0xf3, 0x7a, 0x1c, 0x69,
            0x79, 0x75, 0x54, 0x78, 0x0b, 0xb3, 0x8c, 0xc5, 0xa9, 0x9f, 0x5e, 0xde, 0x4c, 0xf7,
            0x3c, 0x3e, 0xc2, 0x49, 0x3a, 0x18, 0x39, 0xb3, 0xdb, 0xcb, 0xa3, 0xf6, 0xea, 0x46,
            0xc5, 0xb7, 0x68, 0x4d, 0xf3, 0x54, 0x8e, 0x7d, 0xde, 0xb9, 0xc3, 0xbf, 0x9c, 0x73,
            0xcc, 0x3f, 0x3b, 0xde, 0xd7, 0x4b, 0x56, 0x2b, 0xfb, 0x19, 0xfb, 0x84, 0x02, 0x2f,
            0x8e, 0xf4, 0xcd, 0xd9, 0x37, 0x95, 0xd7, 0x7d, 0x06, 0xed, 0xbb, 0x7a, 0xaf, 0x2f,
            0x58, 0x89, 0x18, 0x50, 0xab, 0xbd, 0xca, 0x3d, 0x20, 0x39, 0x8c, 0x27, 0x64, 0x56,
            0xcb, 0xc4, 0x21, 0x58, 0x40, 0x7d, 0xd0, 0x74, 0xee,
        ];
        assert_eq!(wire.as_slice(), expected_wire.as_slice());

        // Client side unprotects header & decrypts payload back to exact plaintext
        let pn_offset = 18;
        let sample = wire[pn_offset + 4..pn_offset + 20].to_vec();
        let (first_slice, after_first) = wire.split_at_mut(1);
        let pn_slice = &mut after_first[pn_offset - 1..pn_offset - 1 + 4];
        client_keys
            .remote
            .header
            .decrypt_in_place(&sample, &mut first_slice[0], pn_slice)
            .expect("unprotect server initial header");
        assert_eq!(wire[0], 0xc1);
        assert_eq!(&wire[18..20], &[0x00, 0x01]);

        let (hdr, payload_and_tag) = wire.split_at_mut(20);
        let decrypted = client_keys
            .remote
            .packet
            .decrypt_in_place(1, hdr, payload_and_tag)
            .expect("decrypt server initial payload");
        assert_eq!(decrypted, plain_payload.as_slice());
    }

    #[test]
    fn rfc9001_appendix_a5_chacha20_short_header_v1_and_v2() {
        // RFC 9001 Appendix A.5: ChaCha20-Poly1305 Short Header Packet
        const PN: u64 = 654_360_564;
        const SECRET: [u8; 32] = [
            0x9a, 0xc3, 0x12, 0xa7, 0xf8, 0x77, 0x46, 0x8e, 0xbe, 0x69, 0x42, 0x27, 0x48, 0xad,
            0x00, 0xa1, 0x54, 0x43, 0xf1, 0x82, 0x03, 0xa0, 0x7d, 0x60, 0x60, 0xf6, 0x88, 0xf3,
            0x0f, 0x21, 0x63, 0x2b,
        ];
        const PLAIN: [u8; 5] = [0x42, 0x00, 0xbf, 0xf4, 0x01];

        let expected_v1: [u8; 21] = [
            0x4c, 0xfe, 0x41, 0x89, 0x65, 0x5e, 0x5c, 0xd5, 0x5c, 0x41, 0xf6, 0x90, 0x80, 0x57,
            0x5d, 0x79, 0x99, 0xc2, 0x5a, 0x5b, 0xfb,
        ];
        // RFC 9369 (QUIC v2) ChaCha20-Poly1305 Short Header vector
        let expected_v2: [u8; 21] = [
            0x55, 0x58, 0xb1, 0xc6, 0x0a, 0xe7, 0xb6, 0xb9, 0x32, 0xbc, 0x27, 0xd7, 0x86, 0xf4,
            0xbc, 0x2b, 0xb2, 0x0f, 0x21, 0x62, 0xba,
        ];

        for (key_label, iv_label, hp_label, expected) in [
            (
                b"quic key".as_slice(),
                b"quic iv".as_slice(),
                b"quic hp".as_slice(),
                expected_v1,
            ),
            (
                b"quicv2 key".as_slice(),
                b"quicv2 iv".as_slice(),
                b"quicv2 hp".as_slice(),
                expected_v2,
            ),
        ] {
            let hkdf = TLS13_CHACHA20_POLY1305_SHA256_SUITE.hkdf_provider;
            let key_bytes = hkdf_expand_label_vec(hkdf, &SECRET, key_label, 32);
            let iv_bytes = hkdf_expand_label_vec(hkdf, &SECRET, iv_label, 12);
            let hp_bytes = hkdf_expand_label_vec(hkdf, &SECRET, hp_label, 32);

            let packet = CHACHA20_POLY1305_QUIC.packet_key(
                AeadKey::from(<[u8; 32]>::try_from(key_bytes).unwrap()),
                Iv::new(<[u8; 12]>::try_from(iv_bytes).unwrap()),
            );
            let hpk = CHACHA20_POLY1305_QUIC
                .header_protection_key(AeadKey::from(<[u8; 32]>::try_from(hp_bytes).unwrap()));

            let mut buf = PLAIN.to_vec();
            let (header, payload) = buf.split_at_mut(4);
            let tag = packet
                .encrypt_in_place(PN, header, payload)
                .expect("chacha20 encrypt");
            buf.extend_from_slice(tag.as_ref());

            let pn_offset = 1;
            let (header, sample) = buf.split_at_mut(pn_offset + 4);
            let (first, rest) = header.split_at_mut(1);
            hpk.encrypt_in_place(&sample[..hpk.sample_len()], &mut first[0], rest)
                .expect("chacha20 hp encrypt");
            assert_eq!(buf.as_slice(), expected.as_slice());

            let (header, sample) = buf.split_at_mut(pn_offset + 4);
            let (first, rest) = header.split_at_mut(1);
            hpk.decrypt_in_place(&sample[..hpk.sample_len()], &mut first[0], rest)
                .expect("chacha20 hp decrypt");

            let (header, payload_tag) = buf.split_at_mut(4);
            let plain = packet
                .decrypt_in_place(PN, header, payload_tag)
                .expect("chacha20 decrypt");
            assert_eq!(plain, &PLAIN[4..]);
        }
    }

    #[test]
    fn rfc9369_quic_v2_initial_server_vector() {
        let icid = [0x83, 0x94, 0xc8, 0xf0, 0x3e, 0x51, 0x57, 0x08];
        let server = Keys::initial(
            Version::V2,
            &TLS13_AES_128_GCM_SHA256_SUITE,
            &AES_128_GCM_QUIC,
            &icid,
            Side::Server,
        );
        let mut server_payload = [
            0x02, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00, 0x40, 0x5a, 0x02, 0x00, 0x00, 0x56, 0x03,
            0x03, 0xee, 0xfc, 0xe7, 0xf7, 0xb3, 0x7b, 0xa1, 0xd1, 0x63, 0x2e, 0x96, 0x67, 0x78,
            0x25, 0xdd, 0xf7, 0x39, 0x88, 0xcf, 0xc7, 0x98, 0x25, 0xdf, 0x56, 0x6d, 0xc5, 0x43,
            0x0b, 0x9a, 0x04, 0x5a, 0x12, 0x00, 0x13, 0x01, 0x00, 0x00, 0x2e, 0x00, 0x33, 0x00,
            0x24, 0x00, 0x1d, 0x00, 0x20, 0x9d, 0x3c, 0x94, 0x0d, 0x89, 0x69, 0x0b, 0x84, 0xd0,
            0x8a, 0x60, 0x99, 0x3c, 0x14, 0x4e, 0xca, 0x68, 0x4d, 0x10, 0x81, 0x28, 0x7c, 0x83,
            0x4d, 0x53, 0x11, 0xbc, 0xf3, 0x2b, 0xb9, 0xda, 0x1a, 0x00, 0x2b, 0x00, 0x02, 0x03,
            0x04,
        ];
        let mut server_header = [
            0xd1, 0x6b, 0x33, 0x43, 0xcf, 0x00, 0x08, 0xf0, 0x67, 0xa5, 0x50, 0x2a, 0x42, 0x62,
            0xb5, 0x00, 0x40, 0x75, 0x00, 0x01,
        ];
        let tag = server
            .local
            .packet
            .encrypt_in_place(1, &server_header, &mut server_payload)
            .expect("v2 encrypt");
        let (first, rest) = server_header.split_at_mut(1);
        let rest_len = rest.len();
        server
            .local
            .header
            .encrypt_in_place(
                &server_payload[2..18],
                &mut first[0],
                &mut rest[rest_len - 2..],
            )
            .expect("v2 hp encrypt");
        let mut server_packet = server_header.to_vec();
        server_packet.extend_from_slice(&server_payload);
        server_packet.extend_from_slice(tag.as_ref());

        let expected: [u8; 135] = [
            0xdc, 0x6b, 0x33, 0x43, 0xcf, 0x00, 0x08, 0xf0, 0x67, 0xa5, 0x50, 0x2a, 0x42, 0x62,
            0xb5, 0x00, 0x40, 0x75, 0xd9, 0x2f, 0xaa, 0xf1, 0x6f, 0x05, 0xd8, 0xa4, 0x39, 0x8c,
            0x47, 0x08, 0x96, 0x98, 0xba, 0xee, 0xa2, 0x6b, 0x91, 0xeb, 0x76, 0x1d, 0x9b, 0x89,
            0x23, 0x7b, 0xbf, 0x87, 0x26, 0x30, 0x17, 0x91, 0x53, 0x58, 0x23, 0x00, 0x35, 0xf7,
            0xfd, 0x39, 0x45, 0xd8, 0x89, 0x65, 0xcf, 0x17, 0xf9, 0xaf, 0x6e, 0x16, 0x88, 0x6c,
            0x61, 0xbf, 0xc7, 0x03, 0x10, 0x6f, 0xba, 0xf3, 0xcb, 0x4c, 0xfa, 0x52, 0x38, 0x2d,
            0xd1, 0x6a, 0x39, 0x3e, 0x42, 0x75, 0x75, 0x07, 0x69, 0x80, 0x75, 0xb2, 0xc9, 0x84,
            0xc7, 0x07, 0xf0, 0xa0, 0x81, 0x2d, 0x8c, 0xd5, 0xa6, 0x88, 0x1e, 0xaf, 0x21, 0xce,
            0xda, 0x98, 0xf4, 0xbd, 0x23, 0xf6, 0xfe, 0x1a, 0x3e, 0x2c, 0x43, 0xed, 0xd9, 0xce,
            0x7c, 0xa8, 0x4b, 0xed, 0x85, 0x21, 0xe2, 0xe1, 0x40,
        ];
        assert_eq!(server_packet.as_slice(), expected.as_slice());
    }

    #[test]
    fn quic_multipath_aead_vector_and_aes256_roundtrip() {
        // Matches picoquic multipath_aead_test vector verified by rustls ring provider
        const SECRET: [u8; 32] = [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 35, 26, 27, 28, 29, 30, 31,
        ];
        const PN: u64 = 12345;
        const PATH_ID: u32 = 2;
        const PAYLOAD: &[u8] = b"The quick brown fox jumps over the lazy dog";
        const HEADER: &[u8] = b"This is a test";
        const EXPECTED: [u8; 59] = [
            123, 139, 232, 52, 136, 25, 201, 143, 250, 89, 87, 39, 37, 63, 0, 210, 220, 227, 186,
            140, 183, 251, 13, 203, 6, 116, 204, 100, 166, 64, 43, 185, 174, 85, 212, 163, 242,
            141, 24, 166, 62, 228, 187, 137, 248, 31, 152, 126, 240, 151, 79, 51, 253, 130, 43,
            114, 173, 234, 254,
        ];

        let hkdf = TLS13_AES_128_GCM_SHA256_SUITE.hkdf_provider;
        let key_bytes = hkdf_expand_label_vec(hkdf, &SECRET, b"quic key", 16);
        let iv_bytes = hkdf_expand_label_vec(hkdf, &SECRET, b"quic iv", 12);
        let packet = QuicAeadPacketKey::<Aes128Gcm>::new_from_slice(
            &key_bytes,
            Iv::new(<[u8; 12]>::try_from(iv_bytes).unwrap()),
            AES_GCM_QUIC_CONFIDENTIALITY_LIMIT,
            AES_GCM_QUIC_INTEGRITY_LIMIT,
        );

        let mut buf = PAYLOAD.to_vec();
        let tag = packet
            .encrypt_in_place_for_path(PATH_ID, PN, HEADER, &mut buf)
            .expect("multipath encrypt");
        buf.extend_from_slice(tag.as_ref());
        assert_eq!(buf.as_slice(), EXPECTED.as_slice());

        let plain = packet
            .decrypt_in_place_for_path(PATH_ID, PN, HEADER, &mut buf)
            .expect("multipath decrypt");
        assert_eq!(plain, PAYLOAD);

        // AES-256-GCM + AES-256-ECB NIST FIPS-197 Appendix C.3 HP mask + AEAD roundtrip
        let nist_key: [u8; 32] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b,
            0x1c, 0x1d, 0x1e, 0x1f,
        ];
        let nist_sample: [u8; 16] = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        // FIPS-197 C.3 AES-256 ciphertext starts with: 8e a2 b7 ca 51 ...
        let aes256_hp = Aes256HeaderProtectionKey::new(AeadKey::from(nist_key));
        assert_eq!(
            aes256_hp.new_mask(&nist_sample).unwrap(),
            [0x8e, 0xa2, 0xb7, 0xca, 0x51]
        );

        let pkt256 = AES_256_GCM_QUIC.packet_key(AeadKey::from(nist_key), Iv::new([7u8; 12]));
        let mut msg = b"LumaPocket AES-256-GCM QUIC test".to_vec();
        let tag = pkt256
            .encrypt_in_place(42, b"hdr", &mut msg)
            .expect("aes256 encrypt");
        msg.extend_from_slice(tag.as_ref());
        let pt = pkt256
            .decrypt_in_place(42, b"hdr", &mut msg)
            .expect("aes256 decrypt");
        assert_eq!(pt, b"LumaPocket AES-256-GCM QUIC test");
    }

    #[test]
    fn chacha20_hp_max_counter_and_provider_token_key_safety() {
        // Edge case: ChaCha20 header protection sample with counter == u32::MAX (0xFFFF_FFFF)
        let hp = ChaCha20HeaderProtectionKey::new(AeadKey::from([0x42u8; 32]));
        let sample_max_ctr = [
            0xff, 0xff, 0xff, 0xff, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a,
            0x0b, 0x0c,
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
}
