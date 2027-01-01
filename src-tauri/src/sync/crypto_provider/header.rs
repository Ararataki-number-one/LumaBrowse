use aead::KeyInit;
use aes::{Aes128Enc, Aes256Enc, Block as AesBlock};
use chacha20::{ChaCha20, Key as ChaChaKey, Nonce as ChaChaNonce};
use cipher::{BlockCipherEncrypt, KeyIvInit, StreamCipher, StreamCipherSeek};
use rustls::{Error, crypto::cipher::AeadKey, quic};

const QUIC_SAMPLE_LEN: usize = 16;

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
pub(super) struct Aes128HeaderProtectionKey(Option<Aes128Enc>);

impl Aes128HeaderProtectionKey {
    pub(super) fn new(key: AeadKey) -> Self {
        let cipher = Aes128Enc::new_from_slice(key.as_ref()).ok();
        Self(cipher)
    }

    pub(super) fn new_mask(&self, sample: &[u8]) -> Result<[u8; 5], Error> {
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
pub(super) struct Aes256HeaderProtectionKey(Option<Aes256Enc>);

impl Aes256HeaderProtectionKey {
    pub(super) fn new(key: AeadKey) -> Self {
        let cipher = Aes256Enc::new_from_slice(key.as_ref()).ok();
        Self(cipher)
    }

    pub(super) fn new_mask(&self, sample: &[u8]) -> Result<[u8; 5], Error> {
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
pub(super) struct ChaCha20HeaderProtectionKey {
    key: AeadKey,
}

impl ChaCha20HeaderProtectionKey {
    pub(super) fn new(key: AeadKey) -> Self {
        Self { key }
    }

    pub(super) fn new_mask(&self, sample: &[u8]) -> Result<[u8; 5], Error> {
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
