//! Real browser engine discovery, priority resolution (Fingerprint-Chromium > local Chrome/Edge > Camoucat),
//! C++ fingerprint launch flag generation, and isolated process spawning.
//! WebView2 browsing shell is permanently removed in v2.0.

mod bookmarks;
mod camoucat;
mod candidates;
mod chromium;
mod detect;
mod process;
mod resolve;
mod servo;
#[cfg(test)]
mod tests;
mod types;

pub use bookmarks::*;
pub use camoucat::*;
pub use candidates::*;
pub use chromium::*;
pub use detect::*;
pub use process::*;
pub use resolve::*;
pub use servo::*;
pub use types::*;
