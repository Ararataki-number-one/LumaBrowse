//! Shared size limits for downloads that must fit in memory and captured subprocess output.
use crate::core::Result;
use std::{
    io,
    process::{Output, Stdio},
};
use tokio::io::{AsyncRead, AsyncReadExt};

fn append(data: &mut Vec<u8>, chunk: &[u8], limit: usize) -> Result<()> {
    if chunk.len() > limit.saturating_sub(data.len()) {
        return Err("响应超过大小限制".into());
    }
    data.extend_from_slice(chunk);
    Ok(())
}

pub(crate) async fn http(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err("响应超过大小限制".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
        append(&mut bytes, &chunk, limit)?;
    }
    Ok(bytes)
}

async fn pipe(reader: impl AsyncRead + Unpin, limit: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut out).await?;
    if out.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "工具输出超过大小限制",
        ));
    }
    Ok(out)
}

pub(crate) async fn output(cmd: &mut tokio::process::Command, limit: usize) -> io::Result<Output> {
    let mut child = cmd
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let out = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("stdout unavailable"))?;
    let err = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("stderr unavailable"))?;
    // Drain both pipes concurrently. Any error, timeout or dropped future
    // tears down the child and both reads together.
    let (status, stdout, stderr) =
        tokio::try_join!(child.wait(), pipe(out, limit), pipe(err, 256 * 1024))?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn body_and_pipe_limits_hold_across_fragment_boundaries() -> Result<()> {
        let mut data = Vec::new();
        append(&mut data, b"abc", 5)?;
        append(&mut data, b"de", 5)?;
        assert!(append(&mut data, b"f", 5).is_err());
        assert_eq!(data, b"abcde");
        assert_eq!(pipe(&data[..], 5).await?, data);
        assert!(pipe(&data[..], 4).await.is_err());
        Ok(())
    }
}
