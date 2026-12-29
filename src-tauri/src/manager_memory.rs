//! WebView2 visibility and memory policy shared by the window commands and native shell.
use crate::browser::{self, win32_layout};
use crate::core::context::AppState;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{Emitter, Manager};

// WebView2 may reclaim caches while the manager is minimized or in
// the tray. Older runtimes simply keep their default memory policy.
pub(crate) fn webview_memory(window: &tauri::WebviewWindow, background: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL, ICoreWebView2_19,
    };
    use windows::core::Interface;
    // Only the single manager WebView uses this policy. A resize while
    // already visible must not issue another COM call.
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if HIDDEN.swap(background, Ordering::Relaxed) == background {
        return;
    }
    // Native iconification is authoritative even if an attached debugger
    // keeps the page lifecycle visible.
    if let Some(state) = window.try_state::<Arc<AppState>>() {
        state.set_manager_hidden(background);
    }
    let _ = window.emit("manager-background", background);
    let _ = window.with_webview(move |view| {
        // SAFETY: Tauri runs the closure on the controller's owning thread.
        unsafe {
            // WM_SIZE alone does not update WebView2 visibility in Wry.
            // Hiding the controller pauses rendering and fires visibilitychange
            // before the renderer decides if it is safe to sleep.
            let _ = view.controller().SetIsVisible(!background);
            if let Ok(core) = view.controller().CoreWebView2()
                && let Ok(core) = core.cast::<ICoreWebView2_19>()
            {
                let _ = core.SetMemoryUsageTargetLevel(if background { LOW } else { NORMAL });
            }
        }
    });
    if background && !win32_layout::background_test_mode() {
        let _ = std::thread::Builder::new()
            .name("mgr-bg-trim".into())
            .spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(600));
                let _ = browser::memory::trim_manager_working_set();
            });
    }
}

/// Adjusts only WebView2 memory target level without toggling controller visibility so an
/// unfocused Manager window sitting behind a browser shrinks cleanly without white-flashing.
pub(crate) fn webview_memory_target_only(window: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL, ICoreWebView2_19,
    };
    use windows::core::Interface;
    let _ = window.with_webview(move |view| {
        // SAFETY: Tauri runs the closure on the controller's owning thread.
        unsafe {
            if let Ok(core) = view.controller().CoreWebView2()
                && let Ok(core) = core.cast::<ICoreWebView2_19>()
            {
                let _ = core.SetMemoryUsageTargetLevel(if low { LOW } else { NORMAL });
            }
        }
    });
}
