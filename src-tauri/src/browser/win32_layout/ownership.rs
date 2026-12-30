//! Keep a private duplicate of each spawned process handle until its session
//! is closed. An old PID cannot redirect a wait or termination to a new process.
use super::process::BrowserProcess;
use crate::core::RecoverLock;
use std::{
    collections::BTreeMap,
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::Win32::{
    Foundation::{HANDLE, RECT, WAIT_TIMEOUT},
    System::Threading::{GetProcessId, TerminateProcess, WaitForSingleObject},
};

// The compatibility APIs take only a PID. This weak index never owns a process
// or keeps a saved rectangle alive after its session's last binding disappears.
static BY_PID: Mutex<BTreeMap<u32, Weak<BoundBrowser>>> = Mutex::new(BTreeMap::new());

pub(crate) struct BoundBrowser {
    pid: u32,
    owner: Weak<AtomicBool>,
    handle: OwnedHandle,
    saved_rect: Mutex<Option<RECT>>,
}

impl BoundBrowser {
    /// Bind before publishing the session. The watcher keeps the original
    /// handle and the session owns a non-inheritable DuplicateHandle copy.
    pub(crate) fn bind(child: &BrowserProcess, owner: &Arc<AtomicBool>) -> io::Result<Arc<Self>> {
        let raw = match child {
            BrowserProcess::Std(process) => HANDLE(process.as_raw_handle()),
            BrowserProcess::Win32 { handle, .. } => HANDLE(*handle as _),
        };
        let pid = child.id();
        // SAFETY: the borrowed child owns this process handle until its Drop.
        if pid == 0 || unsafe { GetProcessId(raw) } != pid {
            return Err(io::Error::other("Browser process identity mismatch"));
        }
        // SAFETY: the checked child stays borrowed until duplication completes.
        let original = unsafe { BorrowedHandle::borrow_raw(raw.0) };
        let handle = original.try_clone_to_owned().inspect_err(|_| {
            // Never publish an untracked child. Only the original handle is used.
            wait_for_child(original, 0);
        })?;
        let browser = Arc::new(Self {
            pid,
            owner: Arc::downgrade(owner),
            handle,
            saved_rect: Mutex::new(None),
        });
        BY_PID
            .lock()
            .or_recover()
            .insert(pid, Arc::downgrade(&browser));
        Ok(browser)
    }

    pub(crate) fn matches(&self, pid: u32, owner: &Arc<AtomicBool>) -> bool {
        self.pid == pid && std::ptr::eq(self.owner.as_ptr(), Arc::as_ptr(owner))
    }

    pub(crate) fn running(&self) -> bool {
        // SAFETY: the owned duplicate stays open for the entire zero-duration wait.
        unsafe { WaitForSingleObject(HANDLE(self.handle.as_raw_handle()), 0) == WAIT_TIMEOUT }
    }

    pub(super) fn registered(pid: u32) -> Option<Arc<Self>> {
        // Release the index before testing or dropping the upgraded Arc.
        let browser = BY_PID.lock().or_recover().get(&pid).and_then(Weak::upgrade);
        browser.filter(|item| item.running())
    }

    pub(crate) fn active(pid: u32) -> Option<Arc<Self>> {
        Self::registered(pid).filter(|item| {
            item.owner
                .upgrade()
                .is_some_and(|owner| owner.load(Ordering::Acquire))
        })
    }

    pub(super) fn save_rect(&self, rect: RECT) {
        *self.saved_rect.lock().or_recover() = Some(rect);
    }

    pub(super) fn take_rect(&self) -> Option<RECT> {
        self.saved_rect.lock().or_recover().take()
    }

    pub(crate) fn wait_or_terminate(&self, timeout_ms: u32) {
        use std::os::windows::io::AsHandle;
        wait_for_child(self.handle.as_handle(), timeout_ms);
    }
}

impl Drop for BoundBrowser {
    fn drop(&mut self) {
        let mut index = BY_PID.lock().or_recover();
        if index
            .get(&self.pid)
            .is_some_and(|entry| std::ptr::eq(entry.as_ptr(), self))
        {
            index.remove(&self.pid);
        }
        // OwnedHandle and the optional saved rectangle are released together.
    }
}

fn should_terminate(wait_result: u32) -> bool {
    wait_result == WAIT_TIMEOUT.0
}

fn wait_for_child(process: BorrowedHandle<'_>, timeout_ms: u32) {
    let handle = HANDLE(process.as_raw_handle());
    // SAFETY: this is a borrowed original or its owned duplicate, never a PID lookup.
    let result = unsafe { WaitForSingleObject(handle, timeout_ms) };
    if should_terminate(result.0) {
        // SAFETY: the same borrow pins the child through termination and the final wait.
        unsafe {
            let _ = TerminateProcess(handle, 0);
            let _ = WaitForSingleObject(handle, 1500);
        }
    }
}

/// Backward-compatible entry point. Only a browser registered by this manager
/// is eligible. Unbound or already exited processes are deliberately ignored.
pub fn wait_or_terminate_pid(pid: u32, timeout_ms: u32) {
    if let Some(browser) = BoundBrowser::registered(pid) {
        browser.wait_or_terminate(timeout_ms);
    }
}

#[cfg(test)]
mod tests;
