//! Native evening roll-call check-in engine (on-campus & off-campus anywhere).
//!
//! Protocol logic adapted with MIT attribution from `Mahiroa/fzu-auto-checkin`.

pub mod auth;
pub mod crypto;
pub mod manager;
pub mod model;
pub mod notify;
pub mod protocol;
mod schedule;
pub mod store;
#[cfg(test)]
mod tests;

pub use manager::RollCallManager;
