//! Immutable encrypted generations. Only the verified pointer publishes a new snapshot.

mod backup;
mod client;
mod config;
mod contract;
mod manifest;
mod operations;
mod progress;
mod restore;
mod schedule;
mod signing;
#[cfg(test)]
mod tests;

pub use config::{CloudInput, CloudSyncConfigView, get, save};
pub use contract::Action;
pub use operations::run;
pub use progress::AutoCloud;
pub use schedule::watch_changes;
