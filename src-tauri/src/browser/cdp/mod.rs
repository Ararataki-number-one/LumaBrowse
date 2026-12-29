//! Pure-Rust loopback RFC 6455 Chrome DevTools Protocol client:
//! - Persistent browser session with document-start profile policy + Emulation overrides
//! - Live page tab discovery, remote tab create / activate / close
//! - Live cookie inspection, import, and clearing
mod client;
mod cookies;
pub(crate) mod idle;
mod maintenance;
mod session;
mod startup;
mod tabs;
mod targets;
mod transport;

pub(crate) use client::Client;
pub use cookies::{clear_cookies, get_cookies, set_cookies};
pub use maintenance::{FreezeTabsReport, freeze_inactive_tabs, purge_browser_memory};
pub use session::run_fingerprint_session;
pub(crate) use tabs::close_browser_if_running;
pub use tabs::{activate_tab, close_browser, close_tab, create_tab};
pub(crate) use targets::bounded_tabs;
pub use targets::{
    CdpTarget, browser_ws_url, browser_ws_url_with_timeout, is_user_visible_tab_url,
    list_page_targets, list_page_targets_with_timeout,
};

#[cfg(test)]
mod tests;
