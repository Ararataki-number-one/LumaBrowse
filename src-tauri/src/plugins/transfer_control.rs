use crate::core::RecoverLock;
use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};
struct TransferControl {
    cancel: Arc<AtomicBool>,
    child_pid: Arc<AtomicU32>,
}

#[derive(Default)]
pub struct TransferManager {
    active: Mutex<HashMap<String, TransferControl>>,
}

impl TransferManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn register_control(&self, id: &str) -> (Arc<AtomicBool>, Arc<AtomicU32>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let child_pid = Arc::new(AtomicU32::new(0));
        self.active.lock().or_recover().insert(
            id.to_owned(),
            TransferControl {
                cancel: cancel.clone(),
                child_pid: child_pid.clone(),
            },
        );
        (cancel, child_pid)
    }

    pub(super) fn unregister_control(&self, id: &str) {
        self.active.lock().or_recover().remove(id);
    }

    pub fn cancel_control(&self, id: &str) -> bool {
        let guard = self.active.lock().or_recover();
        if let Some(ctrl) = guard.get(id) {
            ctrl.cancel.store(true, Ordering::Release);
            let pid = ctrl.child_pid.load(Ordering::Acquire);
            if pid > 0 {
                kill_process_tree(pid);
            }
            return true;
        }
        false
    }

    pub fn cancel_all(&self) {
        let guard = self.active.lock().or_recover();
        for ctrl in guard.values() {
            ctrl.cancel.store(true, Ordering::Release);
            let pid = ctrl.child_pid.load(Ordering::Acquire);
            if pid > 0 {
                kill_process_tree(pid);
            }
        }
    }
}

pub fn kill_process_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill.exe");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000);
        let _ = cmd.status();
    }
}
