use crate::core::RecoverLock;
use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
const MAX_ACTIVE: usize = 32;
type Active = Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>;

#[derive(Default)]
pub struct TransferManager {
    active: Active,
}

/// Captured by the transfer future itself so drop-before-first-poll and
/// aborted tasks cannot strand a registration or clear a replacement.
pub(crate) struct TransferLease {
    active: Active,
    id: String,
    pub(crate) cancel: Arc<AtomicBool>,
}
impl Drop for TransferLease {
    fn drop(&mut self) {
        let mut map = self.active.lock().or_recover();
        if map
            .get(&self.id)
            .is_some_and(|current| Arc::ptr_eq(current, &self.cancel))
        {
            map.remove(&self.id);
        }
    }
}

impl TransferManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn register_control(&self, id: &str) -> crate::core::Result<Arc<AtomicBool>> {
        let mut active = self.active.lock().or_recover();
        if active.contains_key(id) {
            return Err("传输任务仍在收尾，请稍后重试".into());
        }
        if active.len() >= MAX_ACTIVE {
            return Err("同时执行的传输任务过多，请稍后重试".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        active.insert(id.to_owned(), cancel.clone());
        Ok(cancel)
    }
    pub(super) fn acquire(&self, id: &str) -> crate::core::Result<TransferLease> {
        Ok(TransferLease {
            active: self.active.clone(),
            id: id.to_owned(),
            cancel: self.register_control(id)?,
        })
    }
    pub(super) fn unregister_control(&self, id: &str) {
        self.active.lock().or_recover().remove(id);
    }

    // Signal the owning future. Only it holds the process handle, and it
    // performs termination after releasing all queue locks.
    pub fn cancel_control(&self, id: &str) -> bool {
        if let Some(flag) = self.active.lock().or_recover().get(id) {
            flag.store(true, Ordering::Release);
            return true;
        }
        false
    }
    pub fn cancel_all(&self) {
        for flag in self.active.lock().or_recover().values() {
            flag.store(true, Ordering::Release);
        }
    }
}

// Only outstanding I/O waits use this timer; idle queues have no timer.
pub(crate) async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Acquire) {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

pub fn kill_process_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        let Some(root) = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
        else {
            return;
        };
        let mut cmd = Command::new(root.join("System32").join("taskkill.exe"));
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000);
        let _ = cmd.status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_lease_is_exclusive_bounded_and_released_on_drop() -> crate::core::Result<()> {
        let manager = TransferManager::new();
        let first = manager.acquire("one")?;
        assert!(manager.acquire("one").is_err());
        assert!(manager.cancel_control("one"));
        assert!(first.cancel.load(Ordering::Acquire));
        manager.unregister_control("one");
        let second = manager.acquire("one")?;
        drop(first);
        assert!(manager.cancel_control("one"));
        assert!(second.cancel.load(Ordering::Acquire));
        drop(second);
        let leases = (0..MAX_ACTIVE)
            .map(|n| manager.acquire(&n.to_string()))
            .collect::<crate::core::Result<Vec<_>>>()?;
        assert!(manager.acquire("extra").is_err());
        drop(leases);
        assert!(manager.active.lock().or_recover().is_empty());
        Ok(())
    }
    #[tokio::test]
    async fn cancellation_does_not_need_new_socket_data() {
        let flag = Arc::new(AtomicBool::new(false));
        let writer = flag.clone();
        tokio::spawn(async move {
            writer.store(true, Ordering::Release);
        });
        tokio::time::timeout(std::time::Duration::from_secs(1), cancelled(&flag))
            .await
            .unwrap();
    }
}
