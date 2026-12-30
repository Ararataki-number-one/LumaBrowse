use super::database::{KEY_LIVE_SESSION, STATE_TABLE, Storage, atomic_write};
use crate::core::model::{LiveSession, now};
use crate::core::vault::Result;
use std::fs;

// URLs in recovery records can contain sign-in query parameters. Protect both
// copies and continue reading the plain JSON used by previous desktop releases.
fn decode_session(bytes: &[u8]) -> Option<LiveSession> {
    if bytes.starts_with(b"\"") {
        let cipher = serde_json::from_slice::<String>(bytes).ok()?;
        if !crate::core::vault::is_protected(&cipher) {
            return None;
        }
        let json = zeroize::Zeroizing::new(crate::core::vault::unprotect_string(&cipher).ok()?);
        serde_json::from_str(&json).ok()
    } else {
        serde_json::from_slice(bytes).ok()
    }
}

const LIMIT: usize = 32 * 1024 * 1024;

impl Storage {
    pub fn save_live_session(&self, session: &LiveSession) -> Result<()> {
        if session.windows.is_empty() {
            return self.clear_live_session();
        }
        let bytes = {
            let json = zeroize::Zeroizing::new(serde_json::to_string(session)?);
            if json.len() > LIMIT {
                return Err("会话恢复记录过大".into());
            }
            serde_json::to_vec(&crate::core::vault::protect_string(&json)?)?
        };
        if bytes.len() > LIMIT {
            return Err("会话恢复记录过大".into());
        }
        let write_txn = self.db.begin_write()?;
        write_txn
            .open_table(STATE_TABLE)?
            .insert(KEY_LIVE_SESSION, bytes.as_slice())?;
        write_txn.commit()?;
        let path =
            crate::core::paths::managed(&self.dir, std::path::Path::new("live_session.json"))?;
        // Propagate mirror failures to the coalescing writer so it can retry.
        atomic_write(&path, &bytes)
    }

    pub fn load_live_session(&self) -> Option<LiveSession> {
        self.load_live_session_checked().0
    }

    /// The database commit is authoritative. Do not clear its only healthy
    /// copy when an interrupted write, permissions or corruption affect JSON.
    pub fn load_live_session_checked(&self) -> (Option<LiveSession>, Option<String>) {
        let from_redb = (|| {
            let tx = self.db.begin_read().ok()?;
            let table = tx.open_table(STATE_TABLE).ok()?;
            let row = table.get(KEY_LIVE_SESSION).ok()??;
            if row.value().len() > LIMIT {
                return None;
            }
            decode_session(row.value()).filter(|s| !s.windows.is_empty())
        })();
        let json_path = self.dir.join("live_session.json");
        let bytes = match crate::core::paths::read_optional(&json_path, LIMIT) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return (from_redb, None),
            Err(_) => {
                return (
                    from_redb,
                    Some("会话文件无法读取或超过上限，已保留原文件".into()),
                );
            }
        };
        if let Some(session) = decode_session(&bytes) {
            return (
                from_redb.or_else(|| (!session.windows.is_empty()).then_some(session)),
                None,
            );
        }
        let name = format!(
            "live_session.corrupt.{}.{}.json",
            now(),
            uuid::Uuid::new_v4()
        );
        let quarantine = self.dir.join(&name);
        let notice = if fs::rename(&json_path, &quarantine).is_ok() {
            format!("会话文件损坏，已隔离为 {name}")
        } else {
            "会话文件损坏且无法隔离，已保留原文件".into()
        };
        (from_redb, Some(notice))
    }

    pub fn clear_live_session(&self) -> Result<()> {
        // Remove the legacy fallback before clearing the committed copy.
        // Otherwise a failed delete can resurrect a dismissed session.
        let path =
            crate::core::paths::managed(&self.dir, std::path::Path::new("live_session.json"))?;
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let write_txn = self.db.begin_write()?;
        write_txn
            .open_table(STATE_TABLE)?
            .remove(KEY_LIVE_SESSION)?;
        write_txn.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::LiveWindow;

    #[test]
    fn truncated_or_unreadable_mirror_cannot_erase_committed_recovery() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let db = Storage::open(&root)?;
        db.load_library()?;
        let session = LiveSession {
            at: now(),
            windows: vec![LiveWindow {
                id: 1,
                name: "fixture".into(),
                tabs: vec!["https://fixture.invalid/?test".into()],
                active: 0,
            }],
        };
        db.save_live_session(&session)?;
        let file = root.join("live_session.json");
        for _ in 0..2 {
            fs::write(&file, b"{")?;
            let (loaded, notice) = db.load_live_session_checked();
            assert_eq!(loaded.as_ref(), Some(&session));
            assert!(notice.is_some_and(|s| s.contains("live_session.corrupt.")));
        }
        assert_eq!(
            fs::read_dir(&root)?
                .flatten()
                .filter(|e| e
                    .file_name()
                    .to_string_lossy()
                    .starts_with("live_session.corrupt."))
                .count(),
            2
        );
        fs::create_dir(&file)?;
        assert!(db.save_live_session(&session).is_err());
        assert!(db.clear_live_session().is_err());
        assert_eq!(db.load_live_session_checked().0.as_ref(), Some(&session));
        fs::remove_dir(&file)?;
        drop(db);
        let reopened = Storage::open(&root)?;
        assert_eq!(reopened.load_live_session().as_ref(), Some(&session));
        reopened.clear_live_session()?;
        assert!(reopened.load_live_session().is_none());
        drop(reopened);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
