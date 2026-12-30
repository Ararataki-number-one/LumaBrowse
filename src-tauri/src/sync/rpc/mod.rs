//! `/lumapocket/rpc/1` JSON-RPC 2.0 handlers for LumaPocket Sync v2.0 (Phase 1 + Phase 2):
//! - Phase 1: `env.list`, `env.pull`, `env.push`, `env.handoff_acquire`, `vault.sync`
//! - Phase 2: `download.submit`, `download.status`, `file.offer`, `workbench.sync`, `inbox.send`, `tabs.list`
//!
//! (`device.info` is served natively by `sync::node`.)

mod control;
mod download;
mod dto;
mod environment;
mod file_offer;
mod group;
mod health;
mod inbox;
mod profile_access;
mod quota;
mod rollcall;
mod router;
mod session_io;
mod tabs;
#[cfg(test)]
mod tests;
mod vault;
mod workbench;
pub use dto::{DownloadStatusTask, EnvListItem, RemotePeerTab, SyncedTabInfo};
pub(super) use router::desktop_rpc_handler;
pub use router::{build_phase1_rpc_handler, build_rpc_handler};
pub use session_io::{
    apply_cookies_to_profile, harvest_profile_cookies_and_tabs, unpack_env_pull_result,
};
pub use tabs::fetch_remote_tabs_from_peers;
