//! Tauri IPC commands for LumaPocket Sync v2.0 ("手机互联") & standard `age` `.lpenv` bundles.

mod cloud;
mod companions;
mod events;
mod files;
mod inbox;
mod limits;
mod lpenv;
mod pairing;
mod profiles;
mod quota;
mod workbench;

// Keep command paths and Tauri-generated handler macros available to lib.rs.
pub use cloud::*;
pub use companions::*;
pub use events::tauri_sync_emitter;
pub use files::*;
pub use inbox::*;
pub use lpenv::*;
pub use pairing::*;
pub use profiles::*;
pub use quota::*;
pub use workbench::*;
