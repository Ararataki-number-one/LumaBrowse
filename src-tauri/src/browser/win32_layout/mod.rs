//! Win32 desktop integration:
//! - Frameless Win11 rounded corners + DWM dark/light synchronization
//! - `LUMA_TEST_BACKGROUND=1` cloaked non-activating offscreen mode (0 foreground activations)
//! - DPI-aware Win32 browser window focus, close, and Grid / Cascade / Split layout arrangement
//! - Direct Win32 Unicode clipboard helper for secret copy without DOM exposure
mod arrange;
mod clipboard;
mod desktop;
mod environment;
mod manager;
mod ownership;
mod pipe_handles;
mod process;
mod spawn;
mod visibility;
mod windows_by_pid;

pub use arrange::{arrange_process_windows, primary_work_area};
pub use clipboard::{clear_sensitive_clipboard, set_clipboard_text, set_sensitive_clipboard};
pub use desktop::{OFFSCREEN, background_test_mode};
pub(crate) use environment::browser_command;
pub use manager::{
    apply_win11_style, apply_window_appearance, is_maximized, minimize_window, show_manager_window,
    toggle_maximize_window,
};
pub(crate) use ownership::BoundBrowser;
pub use ownership::wait_or_terminate_pid;
pub use process::BrowserProcess;
pub(crate) use spawn::{Mode as PipeMode, spawn_with_pipe};
pub use spawn::{
    spawn_headless_with_env, spawn_no_activate, spawn_no_activate_with_env, spawn_stealth_with_env,
};
pub use visibility::{hide_process_windows_stealth, show_process_windows_visible};
pub use windows_by_pid::{
    close_process_windows, find_process_windows, focus_process_window, foreground_window_pid,
    get_window_rect, wait_for_process_windows,
};
