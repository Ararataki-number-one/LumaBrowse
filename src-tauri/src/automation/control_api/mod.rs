//! Opt-in 127.0.0.1 Bearer-authenticated local automation HTTP API with constant-time token check
//! and strict Host / Origin DNS-rebinding guards.

mod actions;
mod auth;
#[cfg(test)]
mod fuzz;
mod http;
mod router;
mod runtime;
mod server;
#[cfg(test)]
mod tests;

pub(crate) use actions::DispatchBudget;
pub use actions::{ApiAction, ApiRequest, Reply};
pub use auth::{generate_token, random_bytes, valid_token};
pub use runtime::{remove_runtime_file, write_runtime_file};
pub use server::ControlServer;
