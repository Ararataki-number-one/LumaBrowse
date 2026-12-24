//! Win32 desktop integration:
//! - Frameless Win11 rounded corners + DWM dark/light synchronization
//! - `LUMA_TEST_BACKGROUND=1` cloaked non-activating offscreen mode (0 foreground activations)
//! - DPI-aware Win32 browser window focus, close, and Grid / Cascade / Split layout arrangement
//! - Direct Win32 Unicode clipboard helper for secret copy without DOM exposure
use crate::core::vault::Result;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK, DWMWA_USE_IMMERSIVE_DARK_MODE,
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
            },
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        },
        UI::WindowsAndMessaging::*,
    },
    core::BOOL,
};

pub const OFFSCREEN: i32 = -24000;

pub fn background_test_mode() -> bool {
    std::env::var_os("LUMA_TEST_BACKGROUND").is_some_and(|v| v == "1")
}

pub fn apply_win11_style(hwnd_raw: isize, dark: bool) {
    let hwnd = HWND(hwnd_raw as _);
    let enabled = BOOL::from(dark);
    // SAFETY: DWM attributes read value by pointer synchronously on a live HWND.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            std::ptr::from_ref(&DWMWCP_ROUND).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&enabled).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

/// Shows the Tauri manager HWND without ever taking foreground focus when `LUMA_TEST_BACKGROUND=1`.
pub fn show_manager_window(hwnd_raw: isize) -> Result<()> {
    let hwnd = HWND(hwnd_raw as _);
    if background_test_mode() {
        // SAFETY: newly created hidden top-level HWND; apply non-activating toolwindow + DWM cloak + offscreen.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let style = (style & !WS_EX_APPWINDOW.0) | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize);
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
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    } else {
        // SAFETY: live top-level HWND in interactive desktop mode.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }
    Ok(())
}

pub fn toggle_maximize_window(hwnd_raw: isize) -> bool {
    let hwnd = HWND(hwnd_raw as _);
    // SAFETY: live HWND on GUI thread.
    let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
    let cmd = if zoomed { SW_RESTORE } else { SW_MAXIMIZE };
    if background_test_mode() {
        unsafe extern "system" fn veto_activate(
            code: i32,
            w: WPARAM,
            l: LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            if code == HCBT_ACTIVATE as i32 {
                return windows::Win32::Foundation::LRESULT(1);
            }
            unsafe { CallNextHookEx(None, code, w, l) }
        }
        unsafe {
            let thread = GetWindowThreadProcessId(hwnd, None);
            if thread != 0
                && let Ok(hook) = SetWindowsHookExW(WH_CBT, Some(veto_activate), None, thread)
            {
                let _ = ShowWindow(hwnd, cmd);
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    } else {
        unsafe {
            let _ = ShowWindow(hwnd, cmd);
        }
    }
    unsafe { IsZoomed(hwnd).as_bool() }
}

pub fn minimize_window(hwnd_raw: isize) {
    let hwnd = HWND(hwnd_raw as _);
    let cmd = if background_test_mode() {
        SW_SHOWMINNOACTIVE
    } else {
        SW_MINIMIZE
    };
    unsafe {
        let _ = ShowWindow(hwnd, cmd);
    }
}

pub fn is_maximized(hwnd_raw: isize) -> bool {
    unsafe { IsZoomed(HWND(hwnd_raw as _)).as_bool() }
}

fn belongs_to(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) != 0 && owner == pid }
}

pub fn find_process_windows(pid: u32) -> Vec<isize> {
    struct Search {
        pid: u32,
        handles: Vec<isize>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            if belongs_to(hwnd, search.pid)
                && IsWindowVisible(hwnd).as_bool()
                && GetWindow(hwnd, GW_OWNER).is_err()
            {
                search.handles.push(hwnd.0 as isize);
            }
        }
        BOOL(1)
    }
    let mut search = Search {
        pid,
        handles: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut search as *mut Search as isize));
    }
    search.handles
}

pub fn focus_process_window(pid: u32) -> bool {
    if background_test_mode() {
        return !find_process_windows(pid).is_empty();
    }
    let Some(raw) = find_process_windows(pid).into_iter().next() else {
        return false;
    };
    let hwnd = HWND(raw as _);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd).as_bool()
    }
}

pub fn close_process_windows(pid: u32) -> bool {
    let mut posted = false;
    for raw in find_process_windows(pid) {
        let hwnd = HWND(raw as _);
        posted |= unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() };
    }
    posted
}

pub fn primary_work_area() -> RECT {
    let monitor = unsafe {
        MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: 0, y: 0 },
            MONITOR_DEFAULTTOPRIMARY,
        )
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info).as_bool() } {
        info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

/// Arranges running browser process windows in `grid`, `cascade`, or `split` layout.
pub fn arrange_process_windows(pids: &[u32], mode: &str) -> usize {
    if pids.is_empty() {
        return 0;
    }
    let bg = background_test_mode();
    let work = primary_work_area();
    let origin_x = if bg { OFFSCREEN } else { work.left };
    let origin_y = if bg { OFFSCREEN } else { work.top };
    let area_w = (work.right - work.left).max(800);
    let area_h = (work.bottom - work.top).max(600);
    let n = pids.len();
    let mut moved = 0usize;

    for (idx, &pid) in pids.iter().enumerate() {
        let Some(raw) = find_process_windows(pid).into_iter().next() else {
            continue;
        };
        let (x, y, w, h) = match mode {
            "split" => {
                let cols = n.min(2) as i32;
                let rows = ((n as i32) + cols - 1) / cols;
                let col = (idx as i32) % cols;
                let row = (idx as i32) / cols;
                let cell_w = area_w / cols;
                let cell_h = area_h / rows.max(1);
                (
                    origin_x + col * cell_w,
                    origin_y + row * cell_h,
                    cell_w,
                    cell_h,
                )
            }
            "cascade" => {
                let step = 36;
                let w = ((area_w as f64) * 0.72) as i32;
                let h = ((area_h as f64) * 0.78) as i32;
                let offset = (idx as i32 % 8) * step;
                (origin_x + offset, origin_y + offset, w, h)
            }
            _ => {
                // grid
                let cols = (n as f64).sqrt().ceil() as i32;
                let rows = ((n as i32) + cols - 1) / cols.max(1);
                let col = (idx as i32) % cols.max(1);
                let row = (idx as i32) / cols.max(1);
                let cell_w = area_w / cols.max(1);
                let cell_h = area_h / rows.max(1);
                (
                    origin_x + col * cell_w,
                    origin_y + row * cell_h,
                    cell_w,
                    cell_h,
                )
            }
        };
        let hwnd = HWND(raw as _);
        let flags = if bg {
            SWP_NOACTIVATE | SWP_NOZORDER
        } else {
            SWP_NOZORDER
        };
        unsafe {
            let _ = ShowWindow(hwnd, if bg { SW_SHOWNOACTIVATE } else { SW_RESTORE });
            if SetWindowPos(hwnd, None, x, y, w, h, flags).is_ok() {
                moved += 1;
            }
        }
    }
    moved
}

pub fn set_clipboard_text(text: &str) -> Result<()> {
    use std::ffi::c_void;
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len().checked_mul(2).ok_or("剪贴板内容过大")?;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("无法打开系统剪贴板".into());
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return Err("无法清空系统剪贴板".into());
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return Err("无法分配剪贴板内存".into());
        }
        let ptr = GlobalLock(hmem).cast::<u16>();
        if ptr.is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err("无法锁定剪贴板内存".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err("写入系统剪贴板失败".into());
        }
        CloseClipboard();
    }
    Ok(())
}
