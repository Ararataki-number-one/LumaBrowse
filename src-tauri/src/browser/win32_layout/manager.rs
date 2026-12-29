//! Desktop manager appearance, visibility and activation-safe window commands.
use super::desktop::{OFFSCREEN, background_test_mode};
use crate::core::vault::Result;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Dwm::{
            DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
            DwmSetWindowAttribute,
        },
        UI::{
            Controls::MARGINS,
            WindowsAndMessaging::{
                CallNextHookEx, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowThreadProcessId,
                HCBT_ACTIVATE, HWND_BOTTOM, IsZoomed, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
                SW_SHOW, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
                SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
                UnhookWindowsHookEx, WH_CBT, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::BOOL,
};

/// Windows 11 DWM backdrop enum values (per `dwmapi.h` DWM_SYSTEMBACKDROP_TYPE):
/// 1 = DWMSBT_NONE (solid high-contrast surface),
/// 2 = DWMSBT_MAINWINDOW (Mica fallback),
/// 4 = DWMSBT_TABBEDWINDOW (Mica Alt — preferred flagship desktop surface).
const BACKDROP_NONE: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(1);
const BACKDROP_MICA: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(2);
const BACKDROP_MICA_ALT: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(4);

pub fn apply_window_appearance(hwnd_raw: isize, theme: &str, reduce_transparency: bool) {
    let hwnd = HWND(hwnd_raw as _);
    let dark = theme == "dark";
    let enabled = BOOL::from(dark);
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: DWM attributes read value by pointer synchronously on a live HWND;
    // unsupported attributes on Win10 or non-DWM surfaces safely return Err and are ignored.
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
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        if reduce_transparency {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                std::ptr::from_ref(&BACKDROP_NONE).cast(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            );
        } else if DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            std::ptr::from_ref(&BACKDROP_MICA_ALT).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
        .is_err()
        {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                std::ptr::from_ref(&BACKDROP_MICA).cast(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            );
        }
    }
}

pub fn apply_win11_style(hwnd_raw: isize, dark: bool) {
    apply_window_appearance(hwnd_raw, if dark { "dark" } else { "light" }, false);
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
        // SAFETY: Static WH_CBT callback uses the system ABI and does not dereference hook parameters.
        unsafe extern "system" fn veto_activate(
            code: i32,
            w: WPARAM,
            l: LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            if code == HCBT_ACTIVATE as i32 {
                return windows::Win32::Foundation::LRESULT(1);
            }
            // SAFETY: Forward the unchanged hook arguments while the OS callback frame is live.
            unsafe { CallNextHookEx(None, code, w, l) }
        }
        // SAFETY: The hook is thread-local, installed only around ShowWindow and removed on return.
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
        // SAFETY: The caller supplied a top-level manager HWND and a valid show command.
        unsafe {
            let _ = ShowWindow(hwnd, cmd);
        }
    }
    // SAFETY: IsZoomed only inspects the caller’s window and retains no pointer.
    unsafe { IsZoomed(hwnd).as_bool() }
}

pub fn minimize_window(hwnd_raw: isize) {
    let hwnd = HWND(hwnd_raw as _);
    let cmd = if background_test_mode() {
        SW_SHOWMINNOACTIVE
    } else {
        SW_MINIMIZE
    };
    // SAFETY: The manager HWND is borrowed for this call. Both commands are valid ShowWindow values.
    unsafe {
        let _ = ShowWindow(hwnd, cmd);
    }
}

pub fn is_maximized(hwnd_raw: isize) -> bool {
    // SAFETY: IsZoomed accepts this opaque HWND by value and does not retain it.
    unsafe { IsZoomed(HWND(hwnd_raw as _)).as_bool() }
}
