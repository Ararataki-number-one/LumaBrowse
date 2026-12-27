use std::net::Ipv4Addr;
use std::time::Duration;

pub(super) const IDLE: Duration = Duration::from_secs(120);
pub(super) const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
pub(super) const TIMEOUT: Duration = Duration::from_secs(12);
pub(super) const MAX_HEAD: usize = 64 * 1024;
pub(super) const SYS_PROXY_CACHE_TTL: Duration = Duration::from_secs(2);
pub(super) const ESTABLISHED: &[u8] = b"HTTP/1.1 200 Connection Established\r\n\r\n";
pub(super) const BAD_GATEWAY: &[u8] =
    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
