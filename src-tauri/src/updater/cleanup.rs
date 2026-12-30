//! Cleanup is confined to paths a staging operation created itself.
use crate::{core::Result, extensions::hub::reject_link};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct ScratchDir(Option<PathBuf>);

impl ScratchDir {
    pub(super) fn create(path: &Path) -> Result<Self> {
        fs::create_dir(path)?;
        let owned = Self(Some(path.to_owned()));
        reject_link(path)?;
        Ok(owned)
    }

    pub(super) fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if let Some(path) = self.0.take()
            && reject_link(&path).is_ok()
        {
            let _ = fs::remove_dir_all(path);
        }
    }
}
