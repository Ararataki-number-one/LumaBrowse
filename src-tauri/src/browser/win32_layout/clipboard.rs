//! Unicode clipboard ownership and expiry of sensitive entries.
use crate::core::{RecoverLock, vault::Result};
use std::ffi::c_void;

const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;

// SAFETY: The system ABI uses borrowed clipboard handles. Only a successful SetClipboardData transfers ownership.
#[link(name = "user32")]
unsafe extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
    fn OpenClipboard(owner: *mut c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(format: u32) -> *mut c_void;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
}

// SAFETY: The kernel32 declarations use pointer-width HGLOBAL and SIZE_T, plus Win32 UINT and BOOL.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalLock(mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(mem: *mut c_void) -> i32;
    fn GlobalSize(mem: *mut c_void) -> usize;
    fn GlobalFree(mem: *mut c_void) -> *mut c_void;
}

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

struct Clipboard;
impl Clipboard {
    fn open() -> Result<Self> {
        // SAFETY: A null owner requests a thread-owned open. Drop pairs each
        // successful call with CloseClipboard on the same thread.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return Err("无法打开系统剪贴板".into());
        }
        Ok(Self)
    }

    fn sequence(&self) -> u32 {
        // SAFETY: The clipboard is open on this thread for this scalar query.
        unsafe { GetClipboardSequenceNumber() }
    }

    fn empty(&self) -> bool {
        // SAFETY: The current thread holds the clipboard and no data lock is live.
        unsafe { EmptyClipboard() != 0 }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: The guard was constructed only after a successful OpenClipboard.
        unsafe {
            CloseClipboard();
        }
    }
}

struct LockedText {
    allocation: *mut c_void,
    ptr: *mut u16,
}
impl LockedText {
    fn lock(allocation: *mut c_void, units: usize) -> Option<Self> {
        let bytes = units.checked_mul(size_of::<u16>())?;
        if allocation.is_null() || bytes == 0 || bytes > isize::MAX as usize {
            return None;
        }
        // SAFETY: The handle is either our live allocation or borrowed under
        // OpenClipboard. Check capacity before forming any Rust slice.
        let ptr = unsafe {
            if GlobalSize(allocation) < bytes {
                return None;
            }
            GlobalLock(allocation).cast::<u16>()
        };
        if ptr.is_null() {
            return None;
        }
        let guard = Self { allocation, ptr };
        ptr.is_aligned().then_some(guard)
    }
}

impl Drop for LockedText {
    fn drop(&mut self) {
        // SAFETY: The guard represents exactly one successful GlobalLock.
        unsafe {
            GlobalUnlock(self.allocation);
        }
    }
}

struct PreparedText {
    handle: *mut c_void,
    initialized: usize,
}

impl PreparedText {
    fn new(wide: &[u16]) -> Result<Self> {
        let bytes = wide
            .len()
            .checked_mul(size_of::<u16>())
            .ok_or("剪贴板内容过大")?;
        // SAFETY: GlobalAlloc takes a byte count and returns an owned movable block.
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
        if handle.is_null() {
            return Err("无法分配剪贴板内存".into());
        }
        let mut text = Self {
            handle,
            initialized: 0,
        };
        let locked = LockedText::lock(handle, wide.len()).ok_or("无法锁定剪贴板内存")?;
        // SAFETY: The checked, aligned destination spans the full input slice
        // and lives in a distinct allocation until the lock is released.
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), locked.ptr, wide.len());
        }
        text.initialized = wide.len();
        Ok(text)
    }

    fn transfer(mut self, clipboard: &Clipboard) -> Result<()> {
        if !clipboard.empty() {
            return Err("无法清空系统剪贴板".into());
        }
        // SAFETY: The unlocked HGLOBAL contains terminated Unicode text.
        // Only successful transfer gives the OS responsibility for freeing it.
        if unsafe { SetClipboardData(CF_UNICODETEXT, self.handle) }.is_null() {
            return Err("写入系统剪贴板失败".into());
        }
        self.handle = std::ptr::null_mut();
        Ok(())
    }
}

impl Drop for PreparedText {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        if let Some(locked) = LockedText::lock(self.handle, self.initialized) {
            use zeroize::Zeroize;
            // SAFETY: Only initialized units are wiped, within the checked locked allocation.
            unsafe {
                std::slice::from_raw_parts_mut(locked.ptr, self.initialized).zeroize();
            }
        }
        // SAFETY: Transfer did not succeed and all locks have been released.
        unsafe {
            GlobalFree(self.handle);
        }
    }
}

// Compare sequence and content under the same clipboard lock as EmptyClipboard.
fn clear_owned(stamp: ClipboardStamp) -> bool {
    let Ok(clipboard) = Clipboard::open() else {
        return false;
    };
    if clipboard.sequence() != stamp.sequence {
        return true;
    }
    // SAFETY: The borrowed CF_UNICODETEXT handle remains valid until the
    // clipboard is closed or emptied. We never free a borrowed handle.
    let mem = unsafe { GetClipboardData(CF_UNICODETEXT) };
    let Some(locked) = LockedText::lock(mem, stamp.units) else {
        return false;
    };
    // SAFETY: The checked lock covers stamp.units complete UTF-16 units.
    let wide = unsafe { std::slice::from_raw_parts(locked.ptr, stamp.units) };
    let actual = ClipboardStamp::new(clipboard.sequence(), wide);
    drop(locked);
    actual != stamp || clipboard.empty()
}

use std::{
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

struct Expiry {
    pending: Option<(ClipboardStamp, Instant)>,
    worker: bool,
}

impl Expiry {
    fn finish(&mut self, stamp: ClipboardStamp, cleared: bool) {
        if self.pending.is_some_and(|(current, _)| current == stamp) {
            self.pending = (!cleared).then(|| (stamp, Instant::now() + Duration::from_secs(1)));
        }
    }
}

static EXPIRY: Mutex<Expiry> = Mutex::new(Expiry {
    pending: None,
    worker: false,
});
static CHANGED: Condvar = Condvar::new();

// At most one timer is needed: the OS clipboard can only own one current copy.
fn expiry_worker() {
    loop {
        let mut state = EXPIRY.lock().or_recover();
        let Some((stamp, deadline)) = state.pending else {
            state.worker = false;
            return;
        };
        if let Some(delay) = deadline.checked_duration_since(Instant::now()) {
            drop(CHANGED.wait_timeout(state, delay).or_recover());
            continue;
        }
        drop(state);
        let cleared = clear_owned(stamp);
        EXPIRY.lock().or_recover().finish(stamp, cleared);
    }
}

fn schedule(stamp: ClipboardStamp, ttl: Option<Duration>) -> Result<()> {
    let mut state = EXPIRY.lock().or_recover();
    state.pending = ttl.map(|delay| (stamp, Instant::now() + delay));
    if state.worker {
        CHANGED.notify_one();
    } else if state.pending.is_some() {
        if let Err(error) = std::thread::Builder::new()
            .name("clipboard-expiry".into())
            .spawn(expiry_worker)
        {
            state.pending = None;
            return Err(error.into());
        }
        state.worker = true;
    }
    Ok(())
}

pub fn clear_sensitive_clipboard() {
    let stamp = EXPIRY.lock().or_recover().pending.map(|(value, _)| value);
    if let Some(stamp) = stamp {
        for _ in 0..10 {
            if clear_owned(stamp) {
                EXPIRY.lock().or_recover().finish(stamp, true);
                CHANGED.notify_one();
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

pub fn set_sensitive_clipboard(text: &str) -> Result<()> {
    let seconds = std::env::var("LUMA_CLIPBOARD_TTL_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(5, 600);
    write_clipboard(text, Some(Duration::from_secs(seconds)))
}

pub fn set_clipboard_text(text: &str) -> Result<()> {
    write_clipboard(text, None)
}

fn write_clipboard(text: &str, ttl: Option<Duration>) -> Result<()> {
    let mut wide = zeroize::Zeroizing::new(Vec::<u16>::new());
    let units = text
        .encode_utf16()
        .count()
        .checked_add(1)
        .ok_or("剪贴板内容过大")?;
    wide.try_reserve_exact(units)?;
    wide.extend(text.encode_utf16().chain(std::iter::once(0)));
    // Prepare before EmptyClipboard: allocation failures leave the prior copy intact.
    let prepared = PreparedText::new(&wide)?;
    let clipboard = Clipboard::open()?;
    prepared.transfer(&clipboard)?;
    let stamp = ClipboardStamp::new(clipboard.sequence(), &wide);
    if let Err(error) = schedule(stamp, ttl) {
        clipboard.empty();
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
