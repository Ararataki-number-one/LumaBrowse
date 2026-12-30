//! Primary monitor work area and browser window placement.
use super::{
    desktop::{OFFSCREEN, background_test_mode, ensure_background_desktop_info},
    ownership::BoundBrowser,
    windows_by_pid::{belongs_to, find_process_windows},
};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
    UI::WindowsAndMessaging::{
        SW_RESTORE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    },
};

pub fn primary_work_area() -> RECT {
    // SAFETY: The input point and fallback flag are passed by value. The returned monitor is borrowed.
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
    // SAFETY: MONITORINFO has the exact cbSize and remains writable until GetMonitorInfoW returns.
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
    if pids.is_empty() || pids.len() > i32::MAX as usize {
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
    let area_w = work.right.saturating_sub(work.left).max(800);
    let area_h = work.bottom.saturating_sub(work.top).max(600);
    let n = pids.len();
    let mut moved = 0usize;

    for (idx, &pid) in pids.iter().enumerate() {
        let Some(browser) = BoundBrowser::active(pid) else {
            continue;
        };
        let Some(raw) = find_process_windows(pid).into_iter().next() else {
            continue;
        };
        let (x, y, w, h) = match mode {
            "vertical" => {
                let w = area_w / n as i32;
                (origin_x.saturating_add(idx as i32 * w), origin_y, w, area_h)
            }
            "split" => {
                // Side-by-side vertical split columns (up to 4 columns if wide enough)
                let max_cols = (area_w / 460).clamp(2, 4) as usize;
                let cols = n.min(max_cols).max(1) as i32;
                let rows = n.div_ceil(cols as usize) as i32;
                let col = (idx as i32) % cols;
                let row = (idx as i32) / cols;
                let cell_w = area_w / cols;
                let cell_h = area_h / rows.max(1);
                (
                    origin_x.saturating_add(col * cell_w),
                    origin_y.saturating_add(row * cell_h),
                    cell_w,
                    cell_h,
                )
            }
            "cascade" => {
                let step = 36;
                let w = ((area_w as f64) * 0.72) as i32;
                let h = ((area_h as f64) * 0.78) as i32;
                let offset = (idx as i32 % 8) * step;
                (
                    origin_x.saturating_add(offset),
                    origin_y.saturating_add(offset),
                    w,
                    h,
                )
            }
            _ => {
                // grid
                let cols = (n as f64).sqrt().ceil() as i32;
                let rows = n.div_ceil(cols.max(1) as usize) as i32;
                let col = (idx as i32) % cols.max(1);
                let row = (idx as i32) / cols.max(1);
                let cell_w = area_w / cols.max(1);
                let cell_h = area_h / rows.max(1);
                (
                    origin_x.saturating_add(col * cell_w),
                    origin_y.saturating_add(row * cell_h),
                    cell_w,
                    cell_h,
                )
            }
        };
        let hwnd = HWND(raw as _);
        if !browser.running() || !belongs_to(hwnd, pid) {
            continue;
        }
        let flags = if bg {
            SWP_NOACTIVATE | SWP_NOZORDER
        } else {
            SWP_NOZORDER
        };
        // SAFETY: The enumerated HWND and coordinates are values. No callback or pointer outlives this call.
        unsafe {
            let _ = ShowWindow(hwnd, if bg { SW_SHOWNOACTIVATE } else { SW_RESTORE });
            if SetWindowPos(hwnd, None, x, y, w, h, flags).is_ok() {
                moved += 1;
            }
        }
    }
    moved
}
