//! Multi-version open-source C++ fingerprint kernel manager:
//! - Live GitHub Releases catalog for `adryfish/fingerprint-chromium`, `daijro/camoucat`, and Ungoogled-Chromium (with offline fallback)
//! - Async streaming download via pure-Rust `reqwest` with live progress events
//! - Pure-Rust SHA-256 verification and ZipSlip-safe extraction
//! - Compatible detection of both `camoucat.exe` and `camoufox.exe`

mod catalog;
mod download;
mod health;
mod install;
mod store;
#[cfg(test)]
mod tests;
mod types;

pub use catalog::*;
pub use download::*;
pub use health::*;
pub use install::*;
pub use store::*;
pub use types::*;
