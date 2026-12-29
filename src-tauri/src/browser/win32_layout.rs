//! Win32 desktop integration:
//! - Frameless Win11 rounded corners + DWM dark/light synchronization
//! - `LUMA_TEST_BACKGROUND=1` cloaked non-activating offscreen mode (0 foreground activations)
//! - DPI-aware Win32 browser window focus, close, and Grid / Cascade / Split layout arrangement
//! - Direct Win32 Unicode clipboard helper for secret copy without DOM exposure
use crate::core::vault::Result;
use std::path::Path;
use std::process::Child;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, HANDLE, HWND, LPARAM, RECT, STILL_ACTIVE, WAIT_OBJECT_0, WPARAM,
        },
        Graphics::{
            Dwm::{
                DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK,
                DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
                DwmSetWindowAttribute,
            },
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        },
        System::Threading::{
            CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_INFORMATION,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            STARTF_USESHOWWINDOW, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
        },
        UI::{Controls::MARGINS, WindowsAndMessaging::*},
    },
    core::{BOOL, PWSTR},
};

pub const OFFSCREEN: i32 = -24000;

pub fn background_test_mode() -> bool {
    std::env::var_os("LUMA_TEST_BACKGROUND").is_some_and(|v| v == "1")
}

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

fn belongs_to(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) != 0 && owner == pid }
}

pub fn find_process_windows(pid: u32) -> Vec<isize> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDesktopWindows(hdesktop: *mut c_void, lpfn: WNDENUMPROC, lparam: LPARAM) -> BOOL;
    }
    struct Search {
        pid: u32,
        primary: Vec<isize>,
        fallback: Vec<isize>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            if belongs_to(hwnd, search.pid)
                && IsWindowVisible(hwnd).as_bool()
                && GetWindow(hwnd, GW_OWNER).is_err()
            {
                let mut rect = RECT::default();
                let sized = GetWindowRect(hwnd, &mut rect).is_ok()
                    && (rect.right - rect.left) >= 120
                    && (rect.bottom - rect.top) >= 80;
                if sized {
                    search.primary.push(hwnd.0 as isize);
                } else {
                    search.fallback.push(hwnd.0 as isize);
                }
            }
        }
        BOOL(1)
    }
    let mut search = Search {
        pid,
        primary: Vec::new(),
        fallback: Vec::new(),
    };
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
    unsafe {
        GetWindowRect(HWND(raw as _), &mut rect)
            .ok()
            .map(|()| (rect.left, rect.top, rect.right, rect.bottom))
    }
}

fn process_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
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

/// Waits up to `timeout_ms` for `pid` to exit cleanly; terminates it if still running so user-data-dir locks are released.
pub fn wait_or_terminate_pid(pid: u32, timeout_ms: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        let Ok(handle) = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        ) else {
            return;
        };
        let mut code = 0u32;
        if GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32 {
            let wait_res = WaitForSingleObject(handle, timeout_ms);
            if wait_res.0 != 0 {
                let _ = TerminateProcess(handle, 0);
                let _ = WaitForSingleObject(handle, 1500);
            }
        }
        let _ = CloseHandle(handle);
    }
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
    let on_hidden_desktop = bg && ensure_background_desktop_info().is_some();
    let work = primary_work_area();
    // On dedicated hidden desktop `WinSta0\LumaBrowseBg`, primary work-area coords are already isolated
    // from the user's interactive desktop with 0 foreground activations and avoid OS offscreen clamping.
    let origin_x = if bg && !on_hidden_desktop {
        OFFSCREEN
    } else {
        work.left
    };
    let origin_y = if bg && !on_hidden_desktop {
        OFFSCREEN
    } else {
        work.top
    };
    let area_w = (work.right - work.left).max(800);
    let area_h = (work.bottom - work.top).max(600);
    let n = pids.len();
    let mut moved = 0usize;

    for (idx, &pid) in pids.iter().enumerate() {
        let Some(raw) = find_process_windows(pid).into_iter().next() else {
            continue;
        };
        let (x, y, w, h) = match mode {
            "vertical" => {
                let w = area_w / n as i32;
                (origin_x + idx as i32 * w, origin_y, w, area_h)
            }
            "split" => {
                // Side-by-side vertical split columns (up to 4 columns if wide enough)
                let max_cols = (area_w / 460).clamp(2, 4) as usize;
                let cols = n.min(max_cols).max(1) as i32;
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

use crate::core::RecoverLock;
#[derive(Clone, Copy, PartialEq, Eq)]
struct ClipboardStamp {
    sequence: u32,
    hash: [u8; 32],
    units: usize,
}
impl ClipboardStamp {
    fn new(sequence: u32, wide: &[u16]) -> Self {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        for u in wide {
            digest.update(u.to_le_bytes())
        }
        Self {
            sequence,
            hash: digest.finalize().into(),
            units: wide.len(),
        }
    }
}
static SENSITIVE: std::sync::Mutex<Option<ClipboardStamp>> = std::sync::Mutex::new(None);

#[link(name = "user32")]
unsafe extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
}

// Compare sequence and content under the same clipboard lock as EmptyClipboard.
fn clear_owned(stamp: ClipboardStamp) -> bool {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn EmptyClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalSize(mem: *mut c_void) -> usize;
    }
    // SAFETY: CF_UNICODETEXT is borrowed only while locked. Bound the slice
    // by both the original allocation and the current GlobalSize.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = if GetClipboardSequenceNumber() != stamp.sequence {
            true
        } else {
            let mem = GetClipboardData(13);
            if mem.is_null() || GlobalSize(mem) / 2 < stamp.units {
                false
            } else {
                let ptr = GlobalLock(mem).cast::<u16>();
                if ptr.is_null() {
                    false
                } else {
                    let actual = ClipboardStamp::new(
                        GetClipboardSequenceNumber(),
                        std::slice::from_raw_parts(ptr, stamp.units),
                    );
                    GlobalUnlock(mem);
                    actual != stamp || EmptyClipboard() != 0
                }
            }
        };
        CloseClipboard();
        ok
    }
}
fn expire(stamp: ClipboardStamp) {
    for _ in 0..10 {
        if *SENSITIVE.lock().or_recover() != Some(stamp) {
            return;
        }
        if clear_owned(stamp) {
            let mut active = SENSITIVE.lock().or_recover();
            if *active == Some(stamp) {
                *active = None
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
pub fn clear_sensitive_clipboard() {
    let stamp = *SENSITIVE.lock().or_recover();
    if let Some(stamp) = stamp {
        expire(stamp)
    }
}
pub fn set_sensitive_clipboard(text: &str) -> Result<()> {
    let stamp = write_clipboard(text, true)?;
    let seconds = std::env::var("LUMA_CLIPBOARD_TTL_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(5, 600);
    if let Err(e) = std::thread::Builder::new()
        .name("clipboard-expiry".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            expire(stamp)
        })
    {
        expire(stamp);
        return Err(e.into());
    }
    Ok(())
}
pub fn set_clipboard_text(text: &str) -> Result<()> {
    write_clipboard(text, false).map(|_| ())
}
fn write_clipboard(text: &str, sensitive: bool) -> Result<ClipboardStamp> {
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
    let wide = zeroize::Zeroizing::new(
        text.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>(),
    );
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
            let ptr = GlobalLock(hmem).cast::<u16>();
            if !ptr.is_null() {
                use zeroize::Zeroize;
                std::slice::from_raw_parts_mut(ptr, wide.len()).zeroize();
                GlobalUnlock(hmem);
            }
            GlobalFree(hmem);
            CloseClipboard();
            return Err("写入系统剪贴板失败".into());
        }
        let stamp = ClipboardStamp::new(GetClipboardSequenceNumber(), &wide);
        *SENSITIVE.lock().or_recover() = sensitive.then_some(stamp);
        CloseClipboard();
        Ok(stamp)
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
            unsafe {
                let _ = CloseHandle(HANDLE(*handle as _));
            }
            *handle = 0;
        }
    }
}

fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"'))
    {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

fn ensure_background_desktop_info() -> Option<(isize, String)> {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(
            lpsz_desktop: *const u16,
            lpsz_device: *const u16,
            p_devmode: *const c_void,
            dw_flags: u32,
            dw_desired_access: u32,
            lpsa: *const c_void,
        ) -> *mut c_void;
    }
    const GENERIC_ALL: u32 = 0x1000_0000;
    static BG_DESK: OnceLock<Option<(isize, String)>> = OnceLock::new();
    BG_DESK
        .get_or_init(|| {
            let name = "LumaBrowseBg";
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let h = unsafe {
                CreateDesktopW(
                    wide.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    GENERIC_ALL,
                    std::ptr::null(),
                )
            };
            if h.is_null() {
                None
            } else {
                Some((h as isize, format!("WinSta0\\{name}")))
            }
        })
        .clone()
}

fn ensure_background_desktop() -> Option<String> {
    ensure_background_desktop_info().map(|(_, full)| full)
}

fn build_unicode_env_block(overrides: &[(String, String)]) -> Vec<u16> {
    let mut entries: Vec<(String, String)> = std::env::vars().collect();
    for (k, v) in overrides {
        if let Some(pos) = entries
            .iter()
            .position(|(ek, _)| ek.eq_ignore_ascii_case(k))
        {
            entries[pos] = (k.clone(), v.clone());
        } else {
            entries.push((k.clone(), v.clone()));
        }
    }
    entries.sort_by_key(|a| a.0.to_ascii_uppercase());
    let mut block = Vec::new();
    for (k, v) in entries {
        block.extend(k.encode_utf16());
        block.push(b'=' as u16);
        block.extend(v.encode_utf16());
        block.push(0);
    }
    block.push(0);
    block
}

/// Spawns an external headed browser process on the dedicated hidden Win32 desktop (`WinSta0\LumaBrowseBg`)
/// with optional custom environment variables and strictly 0 foreground activations on the interactive desktop.
pub fn spawn_no_activate_with_env(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
) -> Result<BrowserProcess> {
    let mut cmdline = quote_windows_arg(&exe.to_string_lossy());
    for a in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(a));
    }
    let mut cmd_wide: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
    let app_wide: Vec<u16> = exe
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut desktop_wide: Option<Vec<u16>> =
        ensure_background_desktop().map(|d| d.encode_utf16().chain(std::iter::once(0)).collect());
    let env_block = if env_overrides.is_empty() {
        None
    } else {
        Some(build_unicode_env_block(env_overrides))
    };
    let flags = if env_block.is_some() {
        CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT
    } else {
        CREATE_NEW_PROCESS_GROUP
    };
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop_wide
            .as_mut()
            .map(|v| PWSTR(v.as_mut_ptr()))
            .unwrap_or(PWSTR::null()),
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            windows::core::PCWSTR(app_wide.as_ptr()),
            Some(PWSTR(cmd_wide.as_mut_ptr())),
            None,
            None,
            inherit_handles,
            flags,
            env_block.as_ref().map(|b| b.as_ptr().cast()),
            None,
            &si,
            &mut pi,
        )?;
        let _ = CloseHandle(pi.hThread);
    }
    Ok(BrowserProcess::Win32 {
        handle: pi.hProcess.0 as isize,
        pid: pi.dwProcessId,
    })
}

/// Spawns an external browser process in `Stealth` mode:
/// - Under `LUMA_TEST_BACKGROUND=1`, uses the isolated hidden desktop (`WinSta0\LumaBrowseBg`, 0 focus steals).
/// - On an interactive desktop, spawns on the current desktop with `SW_SHOWNOACTIVATE` (paired with
///   offscreen `--window-position`), allowing instant 0ms `Stealth ⇄ Visible` switching without restart.
pub fn spawn_stealth_with_env(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
) -> Result<BrowserProcess> {
    if background_test_mode() {
        return spawn_no_activate_with_env(exe, args, inherit_handles, env_overrides);
    }
    let mut cmdline = quote_windows_arg(&exe.to_string_lossy());
    for a in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(a));
    }
    let mut cmd_wide: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
    let app_wide: Vec<u16> = exe
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let env_block = if env_overrides.is_empty() {
        None
    } else {
        Some(build_unicode_env_block(env_overrides))
    };
    let flags = if env_block.is_some() {
        CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT
    } else {
        CREATE_NEW_PROCESS_GROUP
    };
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            windows::core::PCWSTR(app_wide.as_ptr()),
            Some(PWSTR(cmd_wide.as_mut_ptr())),
            None,
            None,
            inherit_handles,
            flags,
            env_block.as_ref().map(|b| b.as_ptr().cast()),
            None,
            &si,
            &mut pi,
        )?;
        let _ = CloseHandle(pi.hThread);
    }
    Ok(BrowserProcess::Win32 {
        handle: pi.hProcess.0 as isize,
        pid: pi.dwProcessId,
    })
}

/// Spawns a headless browser process with `CREATE_NO_WINDOW` (0 console flash, 0 focus activations).
pub fn spawn_headless_with_env(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
    env_overrides: &[(String, String)],
) -> Result<BrowserProcess> {
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;
    let mut cmdline = quote_windows_arg(&exe.to_string_lossy());
    for a in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(a));
    }
    let mut cmd_wide: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
    let app_wide: Vec<u16> = exe
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let env_block = if env_overrides.is_empty() {
        None
    } else {
        Some(build_unicode_env_block(env_overrides))
    };
    let flags = if env_block.is_some() {
        CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT
    } else {
        CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
    };
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_HIDE.0 as u16,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            windows::core::PCWSTR(app_wide.as_ptr()),
            Some(PWSTR(cmd_wide.as_mut_ptr())),
            None,
            None,
            inherit_handles,
            flags,
            env_block.as_ref().map(|b| b.as_ptr().cast()),
            None,
            &si,
            &mut pi,
        )?;
        let _ = CloseHandle(pi.hThread);
    }
    Ok(BrowserProcess::Win32 {
        handle: pi.hProcess.0 as isize,
        pid: pi.dwProcessId,
    })
}

static SAVED_STEALTH_RECTS: std::sync::Mutex<std::collections::BTreeMap<u32, RECT>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Hides a running browser window off-taskbar & cloaked while keeping its Chromium compositor alive
/// for instant 0ms `Stealth ⇄ Visible` switching and live CDP screencast observation.
pub fn hide_process_windows_stealth(pid: u32) -> bool {
    let windows = find_process_windows(pid);
    if windows.is_empty() {
        return false;
    }
    let mut hid = false;
    for raw in windows {
        let hwnd = HWND(raw as _);
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok()
                && rect.left > OFFSCREEN / 2
                && (rect.right - rect.left) >= 200
                && (rect.bottom - rect.top) >= 150
            {
                SAVED_STEALTH_RECTS.lock().or_recover().insert(pid, rect);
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
pub fn show_process_windows_visible(pid: u32) -> bool {
    let windows = find_process_windows(pid);
    if windows.is_empty() {
        return false;
    }
    let saved = SAVED_STEALTH_RECTS.lock().or_recover().remove(&pid);
    let bg = background_test_mode();
    let work = primary_work_area();
    let work_w = (work.right - work.left).max(800);
    let work_h = (work.bottom - work.top).max(600);

    let mut shown = false;
    for raw in windows {
        let hwnd = HWND(raw as _);
        unsafe {
            let mut rect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rect);
            let cur_w = (rect.right - rect.left).clamp(640, work_w);
            let cur_h = (rect.bottom - rect.top).clamp(480, work_h);
            let (x, y, w, h) = if let Some(s) = saved {
                (
                    s.left,
                    s.top,
                    (s.right - s.left).max(320),
                    (s.bottom - s.top).max(240),
                )
            } else if rect.left <= OFFSCREEN / 2 || rect.top <= OFFSCREEN / 2 {
                (
                    work.left + ((work_w - cur_w) / 2).max(0),
                    work.top + ((work_h - cur_h) / 2).max(0),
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

/// Spawns an external headed Chromium/Fingerprint-Chromium process without foreground activation.
pub fn spawn_no_activate(
    exe: &Path,
    args: &[String],
    inherit_handles: bool,
) -> Result<BrowserProcess> {
    spawn_no_activate_with_env(exe, args, inherit_handles, &[])
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;
    #[test]
    fn subsequent_copy_kept_even_for_identical_text() {
        let old = ClipboardStamp::new(1, &[42, 0]);
        assert!(old == ClipboardStamp::new(1, &[42, 0]));
        assert!(old != ClipboardStamp::new(1, &[43, 0]));
        assert!(old != ClipboardStamp::new(2, &[42, 0]));
    }
}
