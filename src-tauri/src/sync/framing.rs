use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
pub type SyncResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
/// Maximum permitted length for a single framed RPC message (8 MiB per SYNC_PROTOCOL_V2.md §3.2).
pub const MAX_RPC_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Close code sent when an untrusted peer attempts a non-pairing ALPN.
pub const CLOSE_CODE_UNTRUSTED: u32 = 403;
/// Writes a length-prefixed (`u32 BE`) frame, enforcing `1 <= len <= MAX_RPC_FRAME_BYTES`.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, payload: &[u8]) -> SyncResult<()> {
    if payload.is_empty() {
        return Err("refusing to write empty RPC frame".into());
    }
    if payload.len() > MAX_RPC_FRAME_BYTES {
        return Err(format!(
            "RPC frame size {} exceeds maximum {} bytes",
            payload.len(),
            MAX_RPC_FRAME_BYTES
        )
        .into());
    }
    let len_be = (payload.len() as u32).to_be_bytes();
    writer.write_all(&len_be).await?;
    writer.write_all(payload).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads a length-prefixed (`u32 BE`) frame, enforcing `1 <= len <= MAX_RPC_FRAME_BYTES`
/// BEFORE allocating the payload buffer.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> SyncResult<Vec<u8>> {
    read_limited_frame(reader, MAX_RPC_FRAME_BYTES).await
}

async fn read_limited_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> SyncResult<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 {
        return Err("received empty RPC frame".into());
    }
    if len > limit {
        return Err(format!(
            "incoming RPC frame size {} exceeds maximum {} bytes",
            len, limit
        )
        .into());
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    Ok(buf)
}

#[derive(Default)]
struct FrameWriter(zeroize::Zeroizing<Vec<u8>>);
impl std::io::Write for FrameWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_RPC_FRAME_BYTES.saturating_sub(self.0.len()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::FileTooLarge,
                "RPC frame too large",
            ));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(super) fn frame_bytes<T: Serialize>(value: &T) -> SyncResult<zeroize::Zeroizing<Vec<u8>>> {
    let mut writer = FrameWriter::default();
    serde_json::to_writer(&mut writer, value)?;
    Ok(writer.0)
}

/// Serializes `value` as UTF-8 JSON and writes it as a length-prefixed frame.
pub async fn write_json_frame<W: AsyncWrite + Unpin, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> SyncResult<()> {
    let bytes = frame_bytes(value)?;
    tokio::time::timeout(Duration::from_secs(30), write_frame(writer, &bytes)).await?
}

/// Reads a length-prefixed UTF-8 JSON frame and deserializes it as `T`.
pub async fn read_json_frame<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    reader: &mut R,
) -> SyncResult<T> {
    let bytes = zeroize::Zeroizing::new(read_frame(reader).await?);
    let text = std::str::from_utf8(&bytes)?;
    Ok(serde_json::from_str(text)?)
}

pub(super) async fn read_request<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    input: &mut R,
    limit: usize,
    deadline: Duration,
) -> SyncResult<T> {
    let frame = tokio::time::timeout(
        deadline,
        read_limited_frame(input, limit.min(MAX_RPC_FRAME_BYTES)),
    )
    .await??;
    let data = zeroize::Zeroizing::new(frame);
    serde_json::from_slice(&data).map_err(|_| "Invalid request body".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn bounded_frame_rejects_oversized_header_partial_body_and_large_output() -> SyncResult<()>
    {
        let mut header = &1025u32.to_be_bytes()[..];
        assert!(
            read_request::<_, serde_json::Value>(&mut header, 1024, Duration::from_secs(1))
                .await
                .is_err()
        );
        let (mut read, mut write) = tokio::io::duplex(32);
        write.write_all(&1024u32.to_be_bytes()).await?;
        write.write_all(b"{").await?;
        let error =
            read_request::<_, serde_json::Value>(&mut read, 1024, Duration::from_millis(25))
                .await
                .unwrap_err();
        assert!(error.is::<tokio::time::error::Elapsed>());
        assert!(frame_bytes(&"x".repeat(MAX_RPC_FRAME_BYTES)).is_err());
        let expected = serde_json::json!({"id":"local"});
        assert_eq!(&*frame_bytes(&expected)?, &serde_json::to_vec(&expected)?);
        Ok(())
    }
}
