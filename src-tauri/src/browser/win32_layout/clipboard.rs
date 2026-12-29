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
static SENSITIVE: std::sync::Mutex<Option<ClipboardStamp>> = std::sync::Mutex::new(None);

// Compare sequence and content under the same clipboard lock as EmptyClipboard.
fn clear_owned(stamp: ClipboardStamp) -> bool {
    // SAFETY: CF_UNICODETEXT is borrowed only while locked. Bound the slice
    // by both the original allocation and the current GlobalSize.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = if GetClipboardSequenceNumber() != stamp.sequence {
            true
        } else {
            let mem = GetClipboardData(CF_UNICODETEXT);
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
    let wide = zeroize::Zeroizing::new(
        text.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>(),
    );
    let byte_len = wide.len().checked_mul(2).ok_or("剪贴板内容过大")?;
    // SAFETY: The locked allocation holds wide.len() UTF-16 units. Transfer it only on SetClipboardData success.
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

#[cfg(test)]
mod tests;
