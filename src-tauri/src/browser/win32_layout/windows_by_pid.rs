//! Borrow browser window handles for enumeration, geometry, focus and close requests.
use super::{
    desktop::{background_test_mode, ensure_background_desktop_info},
    ownership::BoundBrowser,
    process::process_is_alive,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowRect,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SW_RESTORE,
            SetForegroundWindow, ShowWindow, WM_CLOSE, WNDENUMPROC,
        },
    },
    core::BOOL,
};

/// Returns the PID owning the current Windows foreground window (0 if none).
pub fn foreground_window_pid() -> u32 {
    // SAFETY: `GetForegroundWindow` and `GetWindowThreadProcessId` are read-only Win32 queries.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return 0;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid
    }
}

pub(super) fn belongs_to(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    // SAFETY: The owner PID out parameter points to a local u32 for this synchronous query.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) != 0 && owner == pid }
}

pub fn find_process_windows(pid: u32) -> Vec<isize> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    // SAFETY: The user32 ABI passes a borrowed HDESK, an enumeration callback and its LPARAM.
    unsafe extern "system" {
        fn EnumDesktopWindows(hdesktop: *mut c_void, lpfn: WNDENUMPROC, lparam: LPARAM) -> BOOL;
    }
    struct Search {
        pid: u32,
        primary: Vec<isize>,
        fallback: Vec<isize>,
    }
    // SAFETY: Both enumeration calls below pass a live, exclusive Search pointer in LPARAM.
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: Enumeration is synchronous. The callback uses the borrowed Search and local RECT only here.
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            if belongs_to(hwnd, search.pid)
                && IsWindowVisible(hwnd).as_bool()
                && GetWindow(hwnd, GW_OWNER).is_err()
            {
                let mut rect = RECT::default();
                let sized = GetWindowRect(hwnd, &mut rect).is_ok()
                    && rect.right.saturating_sub(rect.left) >= 120
                    && rect.bottom.saturating_sub(rect.top) >= 80;
                let windows = if sized {
                    &mut search.primary
                } else {
                    &mut search.fallback
                };
                if windows.try_reserve(1).is_err() {
                    return BOOL(0);
                }
                windows.push(hwnd.0 as isize);
            }
        }
        BOOL(1)
    }
    let mut search = Search {
        pid,
        primary: Vec::new(),
        fallback: Vec::new(),
    };
    // SAFETY: The desktop handle is kept by OnceLock. Neither enumerator retains the Search pointer.
    unsafe {
        if background_test_mode()
            && let Some((hdesk, _)) = ensure_background_desktop_info()
        {
            let _ = EnumDesktopWindows(
                hdesk as *mut c_void,
                Some(collect),
                LPARAM(&mut search as *mut Search as isize),
            );
        } else {
            let _ = EnumWindows(Some(collect), LPARAM(&mut search as *mut Search as isize));
        }
    }
    if !search.primary.is_empty() {
        search.primary
    } else {
        search.fallback
    }
}

pub fn get_window_rect(raw: isize) -> Option<(i32, i32, i32, i32)> {
    if raw == 0 {
        return None;
    }
    let mut rect = RECT::default();
    // SAFETY: The RECT is a writable local and read only if GetWindowRect succeeds.
    unsafe {
        GetWindowRect(HWND(raw as _), &mut rect)
            .ok()
            .map(|()| (rect.left, rect.top, rect.right, rect.bottom))
    }
}

/// Polls every 150ms (up to `timeout_ms`) until every live PID has a visible top-level HWND.
pub fn wait_for_process_windows(pids: &[u32], timeout_ms: u64) -> usize {
    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_millis(timeout_ms);
    loop {
        let mut ready = 0usize;
        let mut pending = 0usize;
        for &pid in pids {
            if !find_process_windows(pid).is_empty() {
                ready += 1;
            } else if process_is_alive(pid) {
                pending += 1;
            }
        }
        if pending == 0 || start.elapsed() >= timeout {
            return ready;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

pub fn focus_process_window(pid: u32) -> bool {
    let Some(browser) = BoundBrowser::active(pid) else {
        return false;
    };
    if background_test_mode() {
        return !find_process_windows(pid).is_empty();
    }
    let Some(raw) = find_process_windows(pid).into_iter().next() else {
        return false;
    };
    let hwnd = HWND(raw as _);
    if !browser.running() || !belongs_to(hwnd, pid) {
        return false;
    }
    // SAFETY: The enumerated HWND is borrowed by value. No client memory is passed to other processes.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd).as_bool()
    }
}

pub fn close_process_windows(pid: u32) -> bool {
    let Some(browser) = BoundBrowser::registered(pid) else {
        return false;
    };
    let mut posted = false;
    for raw in find_process_windows(pid) {
        let hwnd = HWND(raw as _);
        if !browser.running() || !belongs_to(hwnd, pid) {
            continue;
        }
        // SAFETY: WM_CLOSE takes no pointer payload. Recheck the HWND owner before posting it.
        posted |= unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() };
    }
    posted
}
