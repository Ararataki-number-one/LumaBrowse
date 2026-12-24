pub mod accounts;
pub mod api;
pub mod cookies;
pub mod extensions;
pub mod kernels;
pub mod profiles;
pub mod proxies;
pub mod system;

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
