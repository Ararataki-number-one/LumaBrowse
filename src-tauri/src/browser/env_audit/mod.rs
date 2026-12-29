//! Built-in 100-point Anti-Detect Environment Audit & One-Click Auto-Fix Engine.
//!
//! Audits 10 weighted privacy & anti-correlation dimensions across static config,
//! proxy geo alignment, active kernel tier, and optional live browser JS verification.
mod fix;
mod fleet;
mod geo;
mod hardware;
mod identity;
mod live;
mod network;
mod report;
mod types;

pub use fix::auto_fix_profile_config;
pub use fleet::audit_fleet_profiles;
pub(crate) use geo::plan_geo_alignment;
pub use report::audit_profile_config;
pub use types::{
    EnvironmentAuditItem, EnvironmentAuditReport, FleetAuditProfileItem, FleetAuditSummary,
    FleetAutoFixReport, GeoAlignReport,
};

#[cfg(test)]
mod tests;
