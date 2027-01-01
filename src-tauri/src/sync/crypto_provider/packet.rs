use aead::{AeadCore, AeadInOut, KeyInit};
use cipher::consts::{U12, U16};
use rustls::crypto::cipher::{AeadKey, Iv, Nonce};
use rustls::{Error, quic};

const QUIC_TAG_LEN: usize = 16;

/// Zero-allocation generic RFC 9001 Section 5.3 + QUIC Multipath PacketKey.
pub(super) struct QuicAeadPacketKey<A> {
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
    pub(super) fn new(
        key: AeadKey,
        iv: Iv,
        confidentiality_limit: u64,
        integrity_limit: u64,
    ) -> Self {
        Self::new_from_slice(key.as_ref(), iv, confidentiality_limit, integrity_limit)
    }

    pub(super) fn new_from_slice(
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

    pub(super) fn seal_with_nonce(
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

    pub(super) fn open_with_nonce<'a>(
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
