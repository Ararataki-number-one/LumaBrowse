//! User-configured account health and local, authenticated API failover.
//! Pool secrets never serialize to a view. Only the encrypted document is persisted.
#[cfg(test)]
pub(super) use backup::merge_pool;
pub(super) use backup::{open_pool, plan_pool, seal_pool};
pub(super) use sensitive::SensitiveJson;
#[cfg(test)]
pub(super) use test_support::seed_for_tests;
mod account;
mod authorization;
mod backup;
mod commands;
mod cooldown;
mod gateway;
mod guide;
mod headers;
mod http;
mod listener;
mod meter;
mod persistence;
mod pool;
mod provider;
mod refresh;
mod response;
mod selector;
mod sensitive;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
pub(super) mod types;
mod usage;
pub use commands::command;
pub use guide::copy_guide;
pub use types::Radar;
#[cfg(test)]
pub(crate) use types::RadarView;
