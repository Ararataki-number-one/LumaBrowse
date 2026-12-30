use super::database::{KEY_LIBRARY, STATE_TABLE, Storage, atomic_write};
use crate::core::model::Library;
use crate::core::vault::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;

const RESTORE: &str = "cloud_restore";
const OFFLINE_RESTORE: &str = "offline_restore";
const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
const MAX_PLAN_BYTES: usize = 128 * 1024 * 1024;
const MAX_FILES: usize = crate::core::limits::MAX_PROFILES + 4;
const MAX_JOURNAL_BYTES: usize = MAX_PLAN_BYTES.div_ceil(3) * 4 + 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreJournal {
    restore_id: String,
    status: String,
    #[serde(deserialize_with = "read_before_images")]
    before: Vec<BeforeImage>,
}
type BeforeImage = (String, Option<String>);

fn read_before_images<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<BeforeImage>, D::Error> {
    struct Images;
    impl<'de> serde::de::Visitor<'de> for Images {
        type Value = Vec<BeforeImage>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("bounded restore entries")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while let Some(entry) = seq.next_element()? {
                if out.len() >= MAX_FILES {
                    return Err(serde::de::Error::custom("too many restore entries"));
                }
                out.push(entry);
            }
            Ok(out)
        }
    }
    d.deserialize_seq(Images)
}
pub(crate) struct RestorePlan {
    pub id: String,
    pub files: Vec<(String, Vec<u8>)>,
}

impl RestorePlan {
    pub(crate) fn add(&mut self, name: String, bytes: Vec<u8>) -> Result<()> {
        let used = self.files.iter().map(|(_, b)| b.len()).sum::<usize>();
        if self.files.len() >= MAX_FILES
            || bytes.len() > MAX_FILE_BYTES
            || bytes.len() > MAX_PLAN_BYTES.saturating_sub(used)
        {
            return Err("恢复文件总量超过上限，请分批导入".into());
        }
        self.files.push((name, bytes));
        Ok(())
    }
}

fn before_image(path: &std::path::Path, remaining: &mut usize) -> Result<Option<Vec<u8>>> {
    let limit = (*remaining).min(MAX_FILE_BYTES);
    let data = crate::core::paths::read_optional(path, limit)?;
    if let Some(bytes) = &data {
        *remaining -= bytes.len();
    }
    Ok(data)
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
    fn journal(&self, key: &str) -> Result<Option<RestoreJournal>> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(STATE_TABLE)?;
        table
            .get(key)?
            .map(|v| -> Result<RestoreJournal> {
                if v.value().len() > MAX_JOURNAL_BYTES {
                    return Err("恢复日志超过容量上限".into());
                }
                Ok(serde_json::from_slice(v.value())?)
            })
            .transpose()
    }
    fn checkpoint(&self, key: &str, j: &RestoreJournal) -> Result<()> {
        let tx = self.db.begin_write()?;
        tx.open_table(STATE_TABLE)?
            .insert(key, serde_json::to_vec(j)?.as_slice())?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn restore_status(&self) -> Result<Option<Value>> {
        Ok(self
            .journal(RESTORE)?
            .map(|j| serde_json::json!({"restoreId":j.restore_id,"status":j.status})))
    }
    pub(crate) fn mark_partial(&self, id: &str) -> Result<()> {
        if let Some(mut j) = self.journal(RESTORE)?
            && j.restore_id == id
            && j.status == "Committed"
        {
            j.status = "Partial".into();
            self.checkpoint(RESTORE, &j)?;
        }
        Ok(())
    }
    pub(super) fn recover_restore(&self) -> Result<()> {
        self.recover_journal(RESTORE)?;
        self.recover_journal(OFFLINE_RESTORE)
    }

    fn recover_journal(&self, key: &str) -> Result<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let Some(mut journal) = self.journal(key)? else {
            return Ok(());
        };
        if journal.status != "RetryRequired" {
            return Ok(());
        }
        let mut remaining = MAX_PLAN_BYTES;
        for (name, old) in journal.before.iter().rev() {
            let path = restore_target(&self.dir, name)?;
            match old {
                Some(encoded) => {
                    if encoded.len() > remaining.min(MAX_FILE_BYTES).div_ceil(3) * 4 {
                        return Err("回滚数据超过容量上限".into());
                    }
                    let bytes = STANDARD.decode(encoded)?;
                    if bytes.len() > remaining.min(MAX_FILE_BYTES) {
                        return Err("回滚数据超过容量上限".into());
                    }
                    remaining -= bytes.len();
                    let mut limit = MAX_FILE_BYTES;
                    if before_image(&path, &mut limit)?.as_ref() != Some(&bytes) {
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
        self.checkpoint(key, &journal)
    }
    /// File before-images are durable before the first replacement. Library
    /// and the final status share a single redb commit, including on restart.
    pub(crate) fn commit_restore(
        &self,
        lib: &Library,
        plan: RestorePlan,
        fault: Option<(usize, bool)>,
    ) -> Result<&'static str> {
        self.commit_with_journal(RESTORE, lib, plan, fault)
    }

    pub(crate) fn commit_offline_restore(
        &self,
        lib: &Library,
        plan: RestorePlan,
        fault: Option<(usize, bool)>,
    ) -> Result<&'static str> {
        self.commit_with_journal(OFFLINE_RESTORE, lib, plan, fault)
    }

    // Both import paths reserve the library writer before taking the same
    // exclusive storage slot. Never overlap a pending rollback with new files.
    fn commit_with_journal(
        &self,
        key: &str,
        lib: &Library,
        mut plan: RestorePlan,
        fault: Option<(usize, bool)>,
    ) -> Result<&'static str> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        // A plan captured during an earlier failed restore may have read a
        // half-applied cookie queue. Recover first and do not use that plan.
        for pending in [RESTORE, OFFLINE_RESTORE] {
            if self
                .journal(pending)?
                .is_some_and(|j| j.status == "RetryRequired")
            {
                self.recover_restore()?;
                return Err("已回滚上次中断的恢复，请重新预览".into());
            }
        }
        let bytes = Self::library_bytes(lib)?;
        plan.add("public_snapshot.json".into(), lib.public_bytes()?)?;
        let mut journal = RestoreJournal {
            restore_id: plan.id,
            status: "RetryRequired".into(),
            before: vec![],
        };
        let mut seen = std::collections::HashSet::new();
        let mut remaining = MAX_PLAN_BYTES;
        for (name, data) in &plan.files {
            if data.len() > MAX_FILE_BYTES {
                return Err("单项恢复文件超过容量上限".into());
            }
            if !seen.insert(name) {
                return Err("duplicate restore target".into());
            }
            let old = before_image(&restore_target(&self.dir, name)?, &mut remaining)?
                .map(|b| STANDARD.encode(b));
            journal.before.push((name.clone(), old));
        }
        self.checkpoint(key, &journal)?;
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
                table.insert(key, serde_json::to_vec(&journal)?.as_slice())?;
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
            if self.journal(key)?.is_some_and(|j| j.status == "Committed") {
                "Committed"
            } else {
                "RolledBack"
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_failure_rolls_back_all_files_and_preserves_cloud_status() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut db = Storage::open(&root)?;
        let current = db.load_library()?;
        let make = |id: &str| RestorePlan {
            id: id.into(),
            files: vec![
                ("pending_cookies/1.dpapi".into(), b"next".to_vec()),
                ("pending_cookies/7.dpapi".into(), b"new".to_vec()),
            ],
        };
        let first = root.join("pending_cookies/1.dpapi");
        let second = root.join("pending_cookies/7.dpapi");
        db.commit_restore(
            &current,
            RestorePlan {
                id: "cloud-1".into(),
                files: vec![],
            },
            None,
        )?;
        let cloud_status = db.restore_status()?;
        atomic_write(&first, b"before")?;
        let original = fs::read(root.join("public_snapshot.json"))?;
        let mut changed = current.clone();
        changed.profiles[0].config.name = "offline".into();
        for (index, reopen) in [(0, false), (1, true), (2, false)] {
            let result =
                db.commit_offline_restore(&changed, make("offline-fault"), Some((index, reopen)))?;
            if reopen {
                assert_eq!(result, "RetryRequired");
                drop(db);
                db = Storage::open(&root)?;
            } else {
                assert_eq!(result, "RolledBack");
            }
            assert_eq!(db.restore_status()?, cloud_status);
            assert_eq!(
                db.load_library()?.profiles[0].config.name,
                current.profiles[0].config.name
            );
            assert_eq!(fs::read(&first)?, b"before");
            assert!(!second.exists());
            assert_eq!(fs::read(root.join("public_snapshot.json"))?, original);
        }
        assert_eq!(
            db.commit_offline_restore(&changed, make("offline-ok"), None)?,
            "Committed"
        );
        assert_eq!(db.restore_status()?, cloud_status);
        assert_eq!(fs::read(&second)?, b"new");
        assert_eq!(db.load_library()?.profiles[0].config.name, "offline");
        drop(db);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn stale_cross_restore_plan_is_refused_after_recovery() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let db = Storage::open(&root)?;
        let lib = db.load_library()?;
        let plan = || RestorePlan {
            id: "r".into(),
            files: vec![("quota_pool.dpapi".into(), vec![1, 2, 3])],
        };
        assert_eq!(
            db.commit_restore(&lib, plan(), Some((0, true)))?,
            "RetryRequired"
        );
        assert!(db.commit_offline_restore(&lib, plan(), None).is_err());
        assert!(!root.join("quota_pool.dpapi").exists());
        assert_eq!(
            db.restore_status()?.ok_or("missing status")?["status"],
            "RolledBack"
        );
        let file = root.join("bounded");
        fs::write(&file, b"1234")?;
        let mut remaining = 7;
        assert!(before_image(&file, &mut remaining)?.is_some());
        assert!(before_image(&file, &mut remaining).is_err());
        drop(db);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
