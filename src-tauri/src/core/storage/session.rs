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

impl Storage {
    pub fn save_live_session(&self, session: &LiveSession) -> Result<()> {
        let json_path = self.dir.join("live_session.json");
        let bytes = if session.windows.is_empty() {
            vec![]
        } else {
            let json = zeroize::Zeroizing::new(serde_json::to_string(session)?);
            serde_json::to_vec(&crate::core::vault::protect_string(&json)?)?
        };
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(STATE_TABLE)?;
            if session.windows.is_empty() {
                let _ = table.remove(KEY_LIVE_SESSION)?;
            } else {
                table.insert(KEY_LIVE_SESSION, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        if session.windows.is_empty() {
            let _ = fs::remove_file(&json_path);
        } else {
            let _ = atomic_write(&json_path, &bytes);
        }
        Ok(())
    }

    pub fn load_live_session(&self) -> Option<LiveSession> {
        self.load_live_session_checked().0
    }

    /// Loads recovery snapshot while auto-quarantining any corrupted/truncated `live_session.json`
    /// so startup never panics and the user receives a clear Chinese warning.
    pub fn load_live_session_checked(&self) -> (Option<LiveSession>, Option<String>) {
        let mut corrupt_notice: Option<String> = None;
        let json_path = self.dir.join("live_session.json");
        let mut from_disk: Option<LiveSession> = None;

        if crate::core::paths::plain_or_absent(&json_path).is_ok() && json_path.is_file() {
            match fs::read(&json_path)
                .ok()
                .and_then(|raw| decode_session(&raw))
            {
                Some(sess) if !sess.windows.is_empty() => {
                    from_disk = Some(sess);
                }
                Some(_) => {
                    let _ = fs::remove_file(&json_path);
                }
                None => {
                    let corrupt_name = format!("live_session.corrupt.{}.json", now());
                    let quarantine = self.dir.join(&corrupt_name);
                    if fs::rename(&json_path, &quarantine).is_err() {
                        let _ = fs::copy(&json_path, &quarantine);
                        let _ = fs::remove_file(&json_path);
                    }
                    // Also clear stale redb key so corrupt snapshot does not linger
                    if let Ok(write_txn) = self.db.begin_write() {
                        if let Ok(mut table) = write_txn.open_table(STATE_TABLE) {
                            let _ = table.remove(KEY_LIVE_SESSION);
                        }
                        let _ = write_txn.commit();
                    }
                    corrupt_notice = Some(format!(
                        "检测到损坏的会话快照 live_session.json，已自动隔离备份为 {corrupt_name}，主控台已正常启动"
                    ));
                }
            }
        }

        if corrupt_notice.is_some() {
            return (None, corrupt_notice);
        }

        let from_redb = (|| {
            let read_txn = self.db.begin_read().ok()?;
            let table = read_txn.open_table(STATE_TABLE).ok()?;
            let guard = table.get(KEY_LIVE_SESSION).ok()??;
            decode_session(guard.value())
        })();
        if let Some(sess) = from_redb.filter(|s| !s.windows.is_empty()) {
            return (Some(sess), None);
        }
        (from_disk, None)
    }

    pub fn clear_live_session(&self) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(STATE_TABLE)?;
            let _ = table.remove(KEY_LIVE_SESSION)?;
        }
        write_txn.commit()?;
        let _ = fs::remove_file(self.dir.join("live_session.json"));
        Ok(())
    }
}
