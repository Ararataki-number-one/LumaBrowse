//! Domain models, strict validation, backup diffing, CSV/TSV tabular import, and masked views.
pub use crate::core::{
    clock::*,
    limits::*,
    validation::{clean_title, label, local_path, multiline_note, normalize_runtime},
};
mod accounts;
mod activity;
mod backup;
mod bookmarks;
mod library;
mod network_rules;
mod preferences;
mod profile;
mod profile_config;
mod profiles;
mod projection;
mod projects;
mod route;
mod routes;
mod secrets;
mod session;
mod tabular;
#[cfg(test)]
mod tests;
pub use activity::ActivityEntry;
pub use backup::{BackupDiffItem, BackupPreview, BackupProfile, Bundle, ProfileBackup};
pub use bookmarks::BookmarkItem;
pub use library::Library;
pub use network_rules::{HostMappingRule, MockRule, NetworkRulesConfig};
pub use preferences::{Preferences, SavedFilter, default_shortcuts};
pub use profile::{Profile, ProfileView};
pub use profile_config::ProfileConfig;
pub use route::{DeduplicateRoutesReport, Route, RouteView};
pub use session::{LiveSession, LiveWindow, ProjectSummary};
pub use tabular::parse_tabular;
