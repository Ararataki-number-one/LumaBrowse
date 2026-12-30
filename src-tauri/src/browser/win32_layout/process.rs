//! Ownership and wait semantics for native and standard-library browser children.
use std::process::Child;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, TerminateProcess,
        WaitForSingleObject,
    },
};

pub(super) fn process_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: OpenProcess grants synchronize rights only. The temporary
    // handle is closed after the zero-duration wait, including on failure.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return false;
        };
        let alive = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(handle);
        alive
    }
}

/// Unified handle for both normal `std::process::Child` and non-activating Win32 `CreateProcessW` launches.
pub enum BrowserProcess {
    Std(Child),
    Win32 { handle: isize, pid: u32 },
}

impl BrowserProcess {
    pub fn id(&self) -> u32 {
        match self {
            Self::Std(c) => c.id(),
            Self::Win32 { pid, .. } => *pid,
        }
    }

    pub fn try_wait(&mut self) -> std::io::Result<Option<u32>> {
        match self {
            Self::Std(c) => c
                .try_wait()
                .map(|o| o.map(|s| s.code().unwrap_or(0) as u32)),
            Self::Win32 { handle, .. } => {
                let process = HANDLE(*handle as _);
                // SAFETY: the wait borrows this owned handle only for this call.
                match unsafe { WaitForSingleObject(process, 0) } {
                    WAIT_TIMEOUT => return Ok(None),
                    WAIT_OBJECT_0 => {}
                    _ => return Err(std::io::Error::last_os_error()),
                }
                let mut code = 0u32;
                // SAFETY: this process has signalled and code is a writable local.
                // An actual exit status of 259 is not a live process here.
                unsafe { GetExitCodeProcess(process, &mut code) }.map_err(std::io::Error::other)?;
                Ok(Some(code))
            }
        }
    }

    pub fn kill(&mut self) -> std::io::Result<()> {
        match self {
            Self::Std(c) => c.kill(),
            Self::Win32 { handle, .. } => {
                let process = HANDLE(*handle as _);
                // SAFETY: the same owned process handle spans the wait and termination.
                unsafe {
                    match WaitForSingleObject(process, 0) {
                        WAIT_OBJECT_0 => Ok(()),
                        WAIT_TIMEOUT => TerminateProcess(process, 1).map_err(std::io::Error::other),
                        _ => Err(std::io::Error::last_os_error()),
                    }
                }
            }
        }
    }

    pub fn wait(&mut self) -> std::io::Result<()> {
        match self {
            Self::Std(c) => c.wait().map(|_| ()),
            Self::Win32 { handle, .. } => {
                // SAFETY: the mutable borrow keeps this process handle open until signalled.
                if unsafe { WaitForSingleObject(HANDLE(*handle as _), INFINITE) } == WAIT_OBJECT_0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            }
        }
    }
}

impl Drop for BrowserProcess {
    fn drop(&mut self) {
        if let Self::Win32 { handle, .. } = self
            && *handle != 0
            && *handle != -1
        {
            // SAFETY: This variant owns the original CreateProcess handle. Drop closes it exactly once.
            unsafe {
                let _ = CloseHandle(HANDLE(*handle as _));
            }
            *handle = 0;
        }
    }
}
