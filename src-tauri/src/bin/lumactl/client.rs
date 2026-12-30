//! Authenticated loopback transport. Keep the token out of errors and output.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

const OFFLINE: &str =
    "请先运行 LumaBrowse v2，并在「API & AI MCP」中启用本地可控自动化 API，确认数据目录一致";

#[derive(Deserialize)]
pub(crate) struct Control {
    port: u16,
    token: String,
}

impl Drop for Control {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.token);
    }
}

impl Control {
    pub(crate) fn load(dir: &Path) -> Result<Self, String> {
        let file = fs::File::open(dir.join("control_api.json")).map_err(|_| OFFLINE)?;
        let mut bytes = zeroize::Zeroizing::new(Vec::new());
        file.take(4097)
            .read_to_end(&mut bytes)
            .map_err(|_| OFFLINE)?;
        if bytes.len() > 4096 {
            return Err(OFFLINE.into());
        }
        let config: Self = serde_json::from_slice(&bytes).map_err(|_| OFFLINE)?;
        if config.port == 0
            || !(1..=1024).contains(&config.token.len())
            || !config.token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(OFFLINE.into());
        }
        Ok(config)
    }

    pub(crate) fn align_geo(&self, id: u32, probe: bool) -> Result<Value, String> {
        self.request(
            "POST",
            &format!("profiles/{id}/align-geo"),
            &json!({"probeIfMissing": probe}).to_string(),
        )
    }

    pub(crate) fn request(&self, method: &str, path: &str, body: &str) -> Result<Value, String> {
        if !matches!(method, "GET" | "POST")
            || path.contains(char::is_control)
            || body.len() > 256 * 1024
        {
            return Err("本机控制请求无效或过大".into());
        }
        let timeout = if path == "health" {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(32)
        };
        let mut socket = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(2),
        )
        .map_err(|_| OFFLINE)?;
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|_| OFFLINE)?;
        socket
            .set_write_timeout(Some(timeout))
            .map_err(|_| OFFLINE)?;
        write!(
            socket,
            "{method} /api/v1/{path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            self.token,
            body.len()
        )
        .map_err(|_| OFFLINE)?;
        const MAX_RESPONSE: usize = 8 * 1024 * 1024;
        let deadline = Instant::now() + timeout;
        let mut response = Vec::new();
        let mut chunk = [0; 16384];
        loop {
            let left = deadline
                .checked_duration_since(Instant::now())
                .filter(|n| !n.is_zero())
                .ok_or("本地控制接口读取超时")?;
            socket.set_read_timeout(Some(left)).map_err(|_| OFFLINE)?;
            let n = socket
                .read(&mut chunk)
                .map_err(|_| "本地控制接口读取失败或超时")?;
            if n == 0 {
                break;
            }
            if n > MAX_RESPONSE - response.len() {
                return Err("本地控制接口响应过大".into());
            }
            response.extend_from_slice(&chunk[..n]);
        }
        Self::decode(&response)
    }

    fn decode(response: &[u8]) -> Result<Value, String> {
        let err = "本地控制接口响应无效";
        let response = std::str::from_utf8(response).map_err(|_| err)?;
        let (head, body) = response.split_once("\r\n\r\n").ok_or(err)?;
        let mut lines = head.split("\r\n");
        let mut parts = lines.next().ok_or(err)?.split(' ');
        if !matches!(parts.next(), Some("HTTP/1.1" | "HTTP/1.0")) || head.len() > 16 * 1024 {
            return Err(err.into());
        }
        let status = parts
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(err)?;
        let mut length = None;
        for field in lines {
            let (name, value) = field.split_once(':').ok_or(err)?;
            if name.eq_ignore_ascii_case("content-length") {
                let n = value.trim_ascii();
                if length.is_some() || !n.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(err.into());
                }
                length = Some(n.parse::<usize>().map_err(|_| err)?);
            }
            if name.eq_ignore_ascii_case("transfer-encoding") {
                return Err(err.into());
            }
        }
        if length != Some(body.len()) {
            return Err(err.into());
        }
        if status == 401 {
            return Err("本地控制接口认证失败，请检查令牌".into());
        }
        let data: Value = serde_json::from_str(body).map_err(|_| err)?;
        if status != 200 {
            return Err(format!(
                "本地控制接口错误 ({status}) {}",
                data["error"].as_str().unwrap_or("操作失败")
            ));
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_does_not_accept_a_truncated_or_ambiguous_json_response() {
        for headers in [
            "Content-Length: 3",
            "Content-Length: 1",
            "Content-Length: 2\r\nContent-Length: 2",
            "Transfer-Encoding: chunked\r\nContent-Length: 2",
            "X-Fixture: true",
        ] {
            let raw = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\n{{}}");
            assert!(Control::decode(raw.as_bytes()).is_err());
        }
        assert!(Control::decode(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").is_ok());
    }
}
