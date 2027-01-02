//! Hide and restore windows using rectangles owned by the browser session.
use super::{
    arrange::primary_work_area,
    desktop::{OFFSCREEN, background_test_mode},
    ownership::BoundBrowser,
    windows_by_pid::{belongs_to, find_process_windows},
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM, HWND_TOP, IsIconic,
            SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE,
            SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
            WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
    core::BOOL,
};

/// Hides a running browser window off-taskbar & cloaked while keeping its Chromium compositor alive
/// for instant 0ms `Stealth ⇄ Visible` switching and live CDP screencast observation.
pub fn hide_process_windows_stealth(pid: u32) -> bool {
    let Some(browser) = BoundBrowser::active(pid) else {
        return false;
    };
    let windows = find_process_windows(pid);
    if windows.is_empty() {
        return false;
    }
    let mut hid = false;
    for raw in windows {
        let hwnd = HWND(raw as _);
        if !browser.running() || !belongs_to(hwnd, pid) {
            continue;
        }
        // SAFETY: The live session owns this PID. The RECT and cloak value are borrowed only for each synchronous call.
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok()
                && rect.left > OFFSCREEN / 2
                && rect.right.saturating_sub(rect.left) >= 200
                && rect.bottom.saturating_sub(rect.top) >= 150
            {
                browser.save_rect(rect);
            }
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let next_style = (style & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_style as isize);
            let cloak = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                std::ptr::from_ref(&cloak).cast(),
                size_of::<BOOL>() as u32,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                OFFSCREEN,
                OFFSCREEN,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            hid = true;
        }
    }
    hid
}

/// Restores a Stealth-hidden browser window to the visible interactive desktop in 0ms without restart.
pub fn show_process_windows_visible(pid: u32, activate: bool) -> bool {
    let Some(browser) = BoundBrowser::active(pid) else {
        return false;
    };
    let windows = find_process_windows(pid);
    if windows.is_empty() {
        return false;
    }
    let saved = browser.take_rect();
    let bg = background_test_mode();
    let work = primary_work_area();
    let work_w = work.right.saturating_sub(work.left).max(800);
    let work_h = work.bottom.saturating_sub(work.top).max(600);

    let mut shown = false;
    for raw in windows {
        let hwnd = HWND(raw as _);
        if !browser.running() || !belongs_to(hwnd, pid) {
            continue;
        }
        // SAFETY: The bound browser remains pinned. DWM reads a local BOOL synchronously and no rectangle pointer escapes.
        unsafe {
            let mut rect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rect);
            let cur_w = rect.right.saturating_sub(rect.left).clamp(640, work_w);
            let cur_h = rect.bottom.saturating_sub(rect.top).clamp(480, work_h);
            let (x, y, w, h) = if let Some(s) = saved {
                (
                    s.left,
                    s.top,
                    s.right.saturating_sub(s.left).max(320),
                    s.bottom.saturating_sub(s.top).max(240),
                )
            } else if rect.left <= OFFSCREEN / 2 || rect.top <= OFFSCREEN / 2 {
                (
                    work.left.saturating_add(((work_w - cur_w) / 2).max(0)),
                    work.top.saturating_add(((work_h - cur_h) / 2).max(0)),
                    cur_w,
                    cur_h,
                )
            } else {
                (rect.left, rect.top, cur_w, cur_h)
            };

            if !bg {
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                let next_style =
                    (style & !(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) | WS_EX_APPWINDOW.0;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_style as isize);
                let cloak = BOOL::from(false);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAK,
                    std::ptr::from_ref(&cloak).cast(),
                    size_of::<BOOL>() as u32,
                );
                // AI can request a visible window without restoring or raising it.
                if !activate {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
                    );
                    shown = true;
                    continue;
                }
                let _ = SetWindowPos(hwnd, Some(HWND_TOP), x, y, w, h, SWP_FRAMECHANGED);
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            } else {
                // Keep 0 foreground activations under automated background test mode.
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            shown = true;
        }
    }
    shown
}
