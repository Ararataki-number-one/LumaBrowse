use super::database::{KEY_LIBRARY, STATE_TABLE, Storage, atomic_write};
use crate::core::model::Library;
use crate::core::vault::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;

const RESTORE: &str = "cloud_restore";
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreJournal {
    restore_id: String,
    status: String,
    before: Vec<(String, Option<String>)>,
}
pub(crate) struct RestorePlan {
    pub id: String,
    pub files: Vec<(String, Vec<u8>)>,
}
fn restore_target(root: &std::path::Path, name: &str) -> Result<std::path::PathBuf> {
    let cookie = name
        .strip_prefix("pending_cookies/")
        .and_then(|s| s.strip_suffix(".dpapi"))
        .is_some_and(|s| {
            s.parse::<u32>()
                .is_ok_and(|id| id > 0 && id.to_string() == s)
        });
    if !cookie
        && !matches!(
            name,
            "public_snapshot.json"
                | "quota_pool.dpapi"
                | "workbench_state.json"
                | "workbench_sync_state.json"
        )
    {
        return Err("invalid restore target".into());
    }
    crate::core::paths::managed(root, std::path::Path::new(name))
}

impl Storage {
    fn journal(&self) -> Result<Option<RestoreJournal>> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(STATE_TABLE)?;
        table
            .get(RESTORE)?
            .map(|v| Ok(serde_json::from_slice(v.value())?))
            .transpose()
    }
    fn checkpoint(&self, j: &RestoreJournal) -> Result<()> {
        let tx = self.db.begin_write()?;
        tx.open_table(STATE_TABLE)?
            .insert(RESTORE, serde_json::to_vec(j)?.as_slice())?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn restore_status(&self) -> Result<Option<Value>> {
        Ok(self
            .journal()?
            .map(|j| serde_json::json!({"restoreId":j.restore_id,"status":j.status})))
    }
    pub(crate) fn mark_partial(&self, id: &str) -> Result<()> {
        if let Some(mut j) = self.journal()?
            && j.restore_id == id
            && j.status == "Committed"
        {
            j.status = "Partial".into();
            self.checkpoint(&j)?;
        }
        Ok(())
    }
    pub(super) fn recover_restore(&self) -> Result<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let Some(mut journal) = self.journal()? else {
            return Ok(());
        };
        if journal.status != "RetryRequired" {
            return Ok(());
        }
        for (name, old) in journal.before.iter().rev() {
            let path = restore_target(&self.dir, name)?;
            match old {
                Some(encoded) => {
                    let bytes = STANDARD.decode(encoded)?;
                    if fs::read(&path).ok().as_ref() != Some(&bytes) {
                        atomic_write(&path, &bytes)?;
                    }
                }
                None => match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                },
            }
        }
        journal.before.clear();
        journal.status = "RolledBack".into();
        self.checkpoint(&journal)
    }
    /// File before-images are durable before the first replacement. Library
    /// and the final status share a single redb commit, including on restart.
    pub(crate) fn commit_restore(
        &self,
        lib: &Library,
        mut plan: RestorePlan,
        fault: Option<(usize, bool)>,
    ) -> Result<&'static str> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        self.recover_restore()?;
        let bytes = Self::library_bytes(lib)?;
        plan.files
            .push(("public_snapshot.json".into(), lib.public_bytes()?));
        let mut journal = RestoreJournal {
            restore_id: plan.id,
            status: "RetryRequired".into(),
            before: vec![],
        };
        let mut seen = std::collections::HashSet::new();
        for (name, _) in &plan.files {
            if !seen.insert(name) {
                return Err("duplicate restore target".into());
            }
            let old = match fs::read(restore_target(&self.dir, name)?) {
                Ok(b) => Some(STANDARD.encode(b)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            journal.before.push((name.clone(), old));
        }
        self.checkpoint(&journal)?;
        let commit = (|| -> Result<()> {
            for (i, (name, data)) in plan.files.iter().enumerate() {
                atomic_write(&restore_target(&self.dir, name)?, data)?;
                if fault.is_some_and(|(at, _)| at == i) {
                    return Err("restore interrupted".into());
                }
            }
            let tx = self.db.begin_write()?;
            journal.status = "Committed".into();
            journal.before.clear();
            {
                let mut table = tx.open_table(STATE_TABLE)?;
                table.insert(KEY_LIBRARY, bytes.as_slice())?;
                table.insert(RESTORE, serde_json::to_vec(&journal)?.as_slice())?;
            }
            tx.commit()?;
            Ok(())
        })();
        if commit.is_ok() {
            return Ok("Committed");
        }
        #[cfg(test)]
        if matches!(fault, Some((_, true))) {
            return Ok("RetryRequired");
        }
        if self.recover_restore().is_err() {
            return Ok("RetryRequired");
        }
        Ok(
            if self.journal()?.is_some_and(|j| j.status == "Committed") {
                "Committed"
            } else {
                "RolledBack"
            },
        )
    }
}
