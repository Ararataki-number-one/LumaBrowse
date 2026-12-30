//! Unified Transfer Queue shared by Video Downloader (`source: "video"`) and
//! Cloud Drive / Direct HTTP Downloader (`source: "cloud"`).
//! 100% pure-Rust MIT streaming downloader with per-profile ProxyBridge isolation,
//! per-host Cookie scoping across redirects, HTTP Range resume, cancellation, and atomic persistence.

mod control;
mod direct;
mod http;
mod media;
mod queue;
mod resume;
pub(crate) use queue::{acquire_external_transfer, scope_enabled};
#[cfg(test)]
mod tests;

pub use super::transfer_control::TransferManager;
pub use control::{
    cancel_transfer, clear_finished_transfers, open_transfer_location, remove_transfer,
    retry_transfer,
};
pub(crate) use direct::enqueue_direct_for_peer;
pub use direct::{DirectDownloadInput, enqueue_direct_download};
pub use media::enqueue_media_download;
pub(crate) use media::enqueue_media_for_peer;
pub use queue::{
    finish_external_transfer, format_eta, format_speed, list_transfers, next_transfer_id,
    register_external_transfer, update_external_transfer,
};
