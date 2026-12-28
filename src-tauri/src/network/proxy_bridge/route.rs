use crate::core::vault::Result;
use crate::network::address;
use serde::Serialize;
use std::sync::Arc;
use zeroize::Zeroize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upstream {
    Direct,
    Http {
        host_port: String,
        credentials: Option<(String, String)>,
    },
    Socks5 {
        host_port: String,
        credentials: Option<(String, String)>,
    },
}

impl Drop for Upstream {
    fn drop(&mut self) {
        match self {
            Self::Direct => {}
            Self::Http { credentials, .. } | Self::Socks5 { credentials, .. } => {
                credentials.zeroize()
            }
        }
    }
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeSnapshot {
    pub port: u16,
    pub mode: String,
    pub target: String,
    pub connections: u64,
    pub active: u64,
    pub bytes_up: u64,
    pub bytes_down: u64,
    pub blocked_count: u64,
    pub mocked_count: u64,
    pub host_mapped_count: u64,
    pub last_error: String,
}

pub(super) struct Route {
    pub(super) upstream: Upstream,
    pub(super) target: String,
}

impl Route {
    pub(super) fn parse(proxy: &str) -> Result<Arc<Self>> {
        let upstream = match address::proxy_parts(proxy)? {
            None => Upstream::Direct,
            Some(mut p) if p.scheme == "http" => Upstream::Http {
                host_port: std::mem::take(&mut p.host_port),
                credentials: p.credentials.take(),
            },
            Some(mut p) => Upstream::Socks5 {
                host_port: std::mem::take(&mut p.host_port),
                credentials: p.credentials.take(),
            },
        };
        Ok(Arc::new(Self {
            upstream,
            target: address::proxy_display(proxy),
        }))
    }
}
