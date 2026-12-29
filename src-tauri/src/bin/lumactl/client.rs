//! Authenticated loopback transport. Keep the token out of errors and output.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    path::Path,
    time::Duration,
};

const OFFLINE: &str =
    "请先运行 LumaBrowse v2，并在「API & AI MCP」中启用本地可控自动化 API，确认数据目录一致";

#[derive(Deserialize)]
pub(crate) struct Control {
    port: u16,
    token: String,
}

impl Control {
    pub(crate) fn load(dir: &Path) -> Result<Self, String> {
        let file = fs::File::open(dir.join("control_api.json")).map_err(|_| OFFLINE)?;
        let mut bytes = Vec::new();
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
        let err = "本地控制接口响应无效";
        let mut response = String::new();
        socket
            .take(8 * 1024 * 1024 + 1)
            .read_to_string(&mut response)
            .map_err(|_| "本地控制接口读取失败或超时")?;
        let (head, body) = response.split_once("\r\n\r\n").ok_or(err)?;
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(err)?;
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
