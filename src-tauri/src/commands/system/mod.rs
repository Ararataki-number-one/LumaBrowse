//! Desktop shell commands, configuration, storage and maintenance reports.

mod activities;
mod backup;
mod bootstrap;
mod cache;
mod integrity;
mod preferences;
mod reports;
mod storage;
#[cfg(test)]
mod tests;
mod window;

// Re-export each Tauri command together with its generated handler macros.
pub use activities::*;
pub use backup::*;
pub use bootstrap::*;
pub use cache::*;
pub use integrity::*;
pub use preferences::*;
pub use reports::{
    CompactDatabaseReport, IntegrityHealthReport, IntegrityIssue, IntegrityRepairReport,
    ProfileStorageItem, PruneCachesReport, StorageUsageReport,
};
pub use storage::*;
pub use window::*;
