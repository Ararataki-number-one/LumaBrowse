//! Local per-profile loopback proxy bridge supporting Direct, HTTP Auth, and RFC 1928/1929 SOCKS5 Auth
//! with zero-restart upstream hot-swapping, live traffic counters, and token-gated local startup dashboard.

mod bridge;
mod connect;
mod dashboard_adapter;
mod deadline;
mod errors;
#[cfg(test)]
mod fuzz;
mod http_body;
mod http_head;
mod http_request;
mod limits;
mod listener;
mod relay;
mod route;
pub mod rules;
mod session;
mod socks5;
mod state;
mod system_proxy;
#[cfg(test)]
mod tests;
pub use bridge::ProxyBridge;
pub use route::{BridgeSnapshot, Upstream};
pub use rules::{HostRule, HttpMockRule, NetworkLogEntry, RuleSet};
pub use system_proxy::system_proxy_url_for_host;
