//! Pure-Rust `rustls` QUIC `CryptoProvider` built on `rustls-rustcrypto` + RustCrypto AEAD/ECB/ChaCha20.
//!
//! Enables `iroh 1.7.0` (`noq 1.7.0`) to compile and run on `x86_64-pc-windows-gnu` with ZERO C compiler
//! while remaining 100% wire-compatible with RFC 9001 (QUIC v1), RFC 9369 (QUIC v2), and QUIC Multipath
//! implementations (including `ring` / `aws-lc-rs` / `iroh-android:2.0.0`).

mod header;
mod packet;
#[cfg(test)]
mod provider_tests;
#[cfg(test)]
mod tests;

use aes_gcm::{Aes128Gcm, Aes256Gcm};
use chacha20poly1305::ChaCha20Poly1305;
use header::{Aes128HeaderProtectionKey, Aes256HeaderProtectionKey, ChaCha20HeaderProtectionKey};
use packet::QuicAeadPacketKey;
use rustls::crypto::cipher::{AeadKey, Iv};
use rustls::crypto::{CipherSuiteCommon, CryptoProvider};
use rustls::{SupportedCipherSuite, Tls13CipherSuite, quic};
use std::sync::Arc;

// RFC 9001 Section B.1.1 & B.1.2 (AES-GCM limits)
const AES_GCM_QUIC_CONFIDENTIALITY_LIMIT: u64 = 1 << 23;
const AES_GCM_QUIC_INTEGRITY_LIMIT: u64 = 1 << 52;

// RFC 9001 Section 6.6 (ChaCha20-Poly1305 limits)
const CHACHA20_QUIC_CONFIDENTIALITY_LIMIT: u64 = u64::MAX;
const CHACHA20_QUIC_INTEGRITY_LIMIT: u64 = 1 << 36;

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
