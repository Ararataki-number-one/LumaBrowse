//! WebView2 visibility and memory policy shared by the window commands and native shell.
use crate::browser::{self, win32_layout};
use crate::core::context::AppState;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tauri::{Emitter, Manager};

// Odd tickets are hidden. A restore followed by another minimize must cancel
// the older trim just as reliably as a restore on its own.
struct Visibility(AtomicU64);
static VISIBILITY: Visibility = Visibility(AtomicU64::new(0));

impl Visibility {
    fn transition(&self, hidden: bool) -> Option<u64> {
        let mut old = self.0.load(Ordering::Acquire);
        loop {
            if (old & 1 != 0) == hidden {
                return None;
            }
            let next = old.wrapping_add(1);
            match self
                .0
                .compare_exchange_weak(old, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return Some(next),
                Err(current) => old = current,
            }
        }
    }

    fn current(&self, ticket: u64) -> bool {
        self.0.load(Ordering::Acquire) == ticket
    }
}

pub(crate) fn hidden_ticket() -> Option<u64> {
    let generation = VISIBILITY.0.load(Ordering::Acquire);
    (generation & 1 != 0).then_some(generation)
}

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
    let Some(ticket) = VISIBILITY.transition(background) else {
        return;
    };
    // Native iconification is authoritative even if an attached debugger
    // keeps the page lifecycle visible.
    if let Some(state) = window.try_state::<Arc<AppState>>() {
        state.set_manager_hidden(background);
    }
    let _ = window.emit("manager-background", background);
    let _ = window.with_webview(move |view| {
        if !VISIBILITY.current(ticket) {
            return;
        }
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
    if background
        && !win32_layout::background_test_mode()
        && let Some(state) = window.try_state::<Arc<AppState>>()
    {
        let owner = Arc::downgrade(state.inner());
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
            if !VISIBILITY.current(ticket) {
                return;
            }
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(state) = owner.upgrade() {
                    browser::memory::trim_manager_if(|| {
                        VISIBILITY.current(ticket)
                            && state.manager_hidden.load(Ordering::Acquire)
                            && !state.force_quit.load(Ordering::Acquire)
                    });
                }
            })
            .await;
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
    let Some(state) = window.try_state::<Arc<AppState>>() else {
        return;
    };
    let epoch = state.focus_epoch.load(Ordering::Acquire);
    let owner = Arc::downgrade(state.inner());
    let _ = window.with_webview(move |view| {
        let Some(state) = owner.upgrade() else { return };
        if state.focus_epoch.load(Ordering::Acquire) != epoch
            || state.manager_focused.load(Ordering::Acquire) == low
            || state.manager_hidden.load(Ordering::Acquire)
            || state.force_quit.load(Ordering::Acquire)
        {
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_trim_and_visibility_callback_cannot_touch_restored_manager() {
        let visibility = Visibility(AtomicU64::new(0));
        assert!(visibility.transition(false).is_none());
        let first = visibility.transition(true).unwrap();
        assert!(visibility.current(first));
        assert!(visibility.transition(true).is_none());
        let restored = visibility.transition(false).unwrap();
        assert!(!visibility.current(first));
        let later = visibility.transition(true).unwrap();
        assert!(visibility.current(later));
        assert!(!visibility.current(first) && !visibility.current(restored));
    }
}
