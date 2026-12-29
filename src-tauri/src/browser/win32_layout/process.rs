//! Ownership and wait semantics for native and standard-library browser children.
use std::process::Child;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, STILL_ACTIVE, WAIT_OBJECT_0},
    System::Threading::{
        GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        TerminateProcess, WaitForSingleObject,
    },
};

pub(super) fn process_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: OpenProcess grants query rights only. We close its handle after the synchronous PID query.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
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
                let mut code = 0u32;
                // SAFETY: The borrowed process handle stays owned by this variant while Win32 writes the local exit code.
                let ok = unsafe { GetExitCodeProcess(HANDLE(*handle as _), &mut code).is_ok() };
                if !ok {
                    return Ok(Some(0));
                }
                if code == STILL_ACTIVE.0 as u32 {
                    Ok(None)
                } else {
                    Ok(Some(code))
                }
            }
        }
    }

    pub fn kill(&mut self) -> std::io::Result<()> {
        match self {
            Self::Std(c) => c.kill(),
            Self::Win32 { handle, .. } => {
                // SAFETY: the owned process handle is valid until Drop.
                unsafe { TerminateProcess(HANDLE(*handle as _), 1) }.map_err(std::io::Error::other)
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
        {
            // SAFETY: This variant owns the original CreateProcess handle. Drop closes it exactly once.
            unsafe {
                let _ = CloseHandle(HANDLE(*handle as _));
            }
            *handle = 0;
        }
    }
}
