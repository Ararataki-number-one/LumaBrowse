//! SHA-256 digests and canonical S3 request signing.

use reqwest::{Method, Url};
use sha2::{Digest, Sha256};

pub(super) fn sha(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub(super) fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new()
        .chain_update(block.map(|x| x ^ 0x36))
        .chain_update(data)
        .finalize();
    Sha256::new()
        .chain_update(block.map(|x| x ^ 0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}
pub(super) fn signature(secret: &str, region: &str, stamp: &str, canonical: &str) -> String {
    let date = &stamp[..8];
    let scope = format!("{date}/{region}/s3/aws4_request");
    let key = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let key = hmac(
        &hmac(&hmac(&key, region.as_bytes()), b"s3"),
        b"aws4_request",
    );
    let msg = format!("AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}", sha(canonical));
    hmac(&key, msg.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(super) const SIGNED: &str = "host;x-amz-content-sha256;x-amz-date";
pub(super) fn canonical(method: &Method, url: &Url, hash: &str, stamp: &str) -> String {
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    format!(
        "{method}\n{}\n\nhost:{host}\nx-amz-content-sha256:{hash}\nx-amz-date:{stamp}\n\n{SIGNED}\n{hash}",
        url.path()
    )
}
