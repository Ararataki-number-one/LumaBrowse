use super::{BY_PID, BoundBrowser, should_terminate, wait_or_terminate_pid};
use crate::browser::win32_layout::process::BrowserProcess;
use crate::core::{RecoverLock, Result};
use std::{
    os::windows::{io::IntoRawHandle, process::CommandExt},
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::Win32::{
    Foundation::{RECT, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::CREATE_NO_WINDOW,
};

#[test]
fn failed_wait_is_not_authority_to_terminate() {
    assert!(should_terminate(WAIT_TIMEOUT.0));
    assert!(!should_terminate(WAIT_FAILED.0));
    assert!(!should_terminate(WAIT_OBJECT_0.0));
    assert!(!should_terminate(1));
}

// These tests own only a hidden, disposable stdin reader. Closing its pipe
// releases it even if an assertion unwinds before the explicit wait.
fn reader(native: bool) -> Result<(BrowserProcess, ChildStdin)> {
    let mut child = Command::new("cmd.exe")
        .args(["/D", "/Q", "/C", "set /p gate="])
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child.stdin.take().ok_or("missing pipe")?;
    let browser = if native {
        BrowserProcess::Win32 {
            pid: child.id(),
            handle: child.into_raw_handle() as isize,
        }
    } else {
        BrowserProcess::Std(child)
    };
    Ok((browser, pipe))
}

#[test]
fn a_pid_without_a_binding_cannot_close_a_child() -> Result<()> {
    for native in [false, true] {
        let (mut child, pipe) = reader(native)?;
        let pid = child.id();
        wait_or_terminate_pid(pid, 0);
        assert!(child.try_wait()?.is_none());
        let owner = Arc::new(AtomicBool::new(true));
        let binding = BoundBrowser::bind(&child, &owner)?;
        assert!(binding.matches(pid, &owner));
        assert!(!binding.matches(pid, &Arc::new(AtomicBool::new(true))));
        assert!(!binding.matches(0, &owner));
        assert!(BoundBrowser::active(pid).is_some());
        owner.store(false, Ordering::Release);
        assert!(BoundBrowser::active(pid).is_none());
        drop(pipe);
        binding.wait_or_terminate(2000);
        child.wait()?;
        assert!(!binding.running());
        assert!(BoundBrowser::registered(pid).is_none());
        drop(binding);
        assert!(!BY_PID.lock().or_recover().contains_key(&pid));
    }
    Ok(())
}

#[test]
fn late_drop_cannot_evict_replacement_or_transfer_stealth_bounds() -> Result<()> {
    let (mut child, pipe) = reader(true)?;
    let pid = child.id();
    let first_owner = Arc::new(AtomicBool::new(true));
    let original = BoundBrowser::bind(&child, &first_owner)?;
    original.save_rect(RECT {
        left: 52,
        ..Default::default()
    });
    // Simulate PID reuse deterministically with two bindings of our own child.
    let next_owner = Arc::new(AtomicBool::new(true));
    let next = BoundBrowser::bind(&child, &next_owner)?;
    assert!(next.take_rect().is_none());
    assert_eq!(original.take_rect().map(|rect| rect.left), Some(52));
    original.save_rect(RECT::default());
    let old = Arc::downgrade(&original);
    drop(original);
    assert!(old.upgrade().is_none());
    assert!(BoundBrowser::active(pid).is_some_and(|current| Arc::ptr_eq(&current, &next)));
    assert!(next.take_rect().is_none());
    drop(next);
    assert!(!BY_PID.lock().or_recover().contains_key(&pid));
    wait_or_terminate_pid(pid, 0);
    assert!(child.try_wait()?.is_none());
    drop(pipe);
    child.wait()?;
    Ok(())
}
