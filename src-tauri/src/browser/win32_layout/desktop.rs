//! Process-wide background mode and the hidden desktop shared by test children.
pub const OFFSCREEN: i32 = -24000;

pub fn background_test_mode() -> bool {
    std::env::var_os("LUMA_TEST_BACKGROUND").is_some_and(|v| v == "1")
}

pub(super) fn ensure_background_desktop_info() -> Option<(isize, String)> {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    #[link(name = "user32")]
    // SAFETY: The declared system ABI uses a UTF-16 name, nullable configuration pointers and an HDESK result.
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
            // SAFETY: The terminated name spans the call. OnceLock keeps the desktop open for all enumerations and children.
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

pub(super) fn ensure_background_desktop() -> Option<String> {
    ensure_background_desktop_info().map(|(_, full)| full)
}
