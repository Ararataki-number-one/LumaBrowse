//! Minimal data shared by the isolated observer and idle history.
/// A document reload or even a short visit between two sweeps invalidates the idle interval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(super) loader: String,
    pub(super) visibility_changes: u64,
    pub(super) hidden_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Observation {
    Visible,
    Busy,
    Hidden(Stamp),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FreezeState {
    Watching,
    Unconfirmed,
    Frozen,
}
