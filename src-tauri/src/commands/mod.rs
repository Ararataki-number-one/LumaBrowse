pub mod accounts;
pub mod api;
mod bootstrap;
pub mod cookies;
pub mod extensions;
pub mod flagship;
pub mod kernels;
pub mod profiles;
pub mod proxies;
pub mod rollcall;
pub mod sync;
pub mod system;
pub mod updater;
pub mod workbench;

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
