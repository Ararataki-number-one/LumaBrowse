//! Bidirectional Bento Workbench Sync (`workbench.sync`) for LumaPocket Sync v2.0 Phase 2.
//!
//! Synchronizes three Bento workbench collections between Windows LumaBrowse and Android PocketChat:
//! 1. `memos` <-> `WorkbenchCanvas` `sticky-note` widgets (conflict-copy protected + lossless checklist `items` + tombstones)
//! 2. `cloudBookmarks` <-> `WorkbenchState.cloud_bookmarks` (LWW + tombstone anti-resurrection)
//! 3. `webTools` <-> `WorkbenchState.custom_plugins` (`kind == "web_tool"`) + `WorkbenchCanvas` `web-tool` widgets (LWW + tombstones)
//!
//! Metadata & tombstones persist atomically in `<data_dir>/workbench_sync_state.json` (zero secrets).

mod merge;
mod mirror;
mod normalize;
mod snapshot;
mod storage;
#[cfg(test)]
mod tests;
mod types;

pub use merge::*;
pub use normalize::*;
pub use snapshot::*;
pub use types::*;
