//! Shared Windows path validation with the portable updater's tighter entry budget.
use super::types::MAX_ZIP_FILES;
pub(super) use crate::extensions::hub::MAX_ARCHIVE_DEPTH as MAX_DEPTH;
pub(super) type EntryNames = crate::extensions::hub::ArchiveNames<MAX_ZIP_FILES>;
