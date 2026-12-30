//! Restrict inherited handles to this launch's two child pipe ends.
use crate::core::Result;
use std::{
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle},
    ptr,
};
use windows::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation},
    System::Threading::{
        LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTUPINFOEXW,
        STARTUPINFOW,
    },
};

// SAFETY: These kernel32 functions use the Windows ABI, DWORD flags and
// pointer-width SIZE_T lengths. The opaque list storage belongs to the caller.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        count: u32,
        flags: u32,
        bytes: *mut usize,
    ) -> i32;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *const c_void,
        bytes: usize,
        previous: *mut c_void,
        returned: *mut usize,
    ) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
}

// Own the aligned allocation and borrow both the handle values and their
// owners. Neither array may move while the attribute list refers to it.
struct HandleList<'a> {
    storage: Vec<u128>,
    handles: &'a [HANDLE; 2],
    enabled: usize,
}

impl Drop for HandleList<'_> {
    fn drop(&mut self) {
        // SAFETY: All handles in this prefix are live child pipe ends marked by
        // this call. Delete only the initialized list, before freeing storage.
        unsafe {
            for handle in &self.handles[..self.enabled] {
                let _ = SetHandleInformation(*handle, HANDLE_FLAG_INHERIT.0, Default::default());
            }
            DeleteProcThreadAttributeList(self.storage.as_mut_ptr().cast());
        }
    }
}

pub(super) fn with_pair<T>(
    pair: [BorrowedHandle<'_>; 2],
    mut startup: STARTUPINFOW,
    create: impl FnOnce(*const STARTUPINFOW) -> Result<T>,
) -> Result<T> {
    let handles = pair.map(|end| HANDLE(end.as_raw_handle()));
    let mut bytes = 0usize;
    // SAFETY: Null is the documented size query. Only the live SIZE_T out
    // parameter is written. No list exists yet on this path.
    unsafe {
        InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut bytes);
    }
    if bytes == 0 || bytes > 1024 * 1024 {
        return Err("无法分配浏览器句柄清单".into());
    }
    let mut storage = vec![0u128; bytes.div_ceil(size_of::<u128>())];
    let raw = storage.as_mut_ptr().cast::<c_void>();
    // SAFETY: The initialized allocation spans at least the reported number
    // of bytes and is aligned for pointer-sized members. It is never resized.
    if unsafe { InitializeProcThreadAttributeList(raw, 1, 0, &mut bytes) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut guard = HandleList {
        storage,
        handles: &handles,
        enabled: 0,
    };
    for handle in handles {
        // SAFETY: Fresh child ends are borrowed through this synchronous call.
        // The guard restores every changed flag on success or an early error.
        unsafe {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
        guard.enabled += 1;
    }
    // SAFETY: This attribute accepts exactly an array of HANDLEs, sized in bytes.
    // The list, values and borrowed pipe handles outlive the synchronous spawn.
    if unsafe {
        UpdateProcThreadAttribute(
            raw,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast(),
            std::mem::size_of_val(&handles),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    startup.cb = size_of::<STARTUPINFOEXW>() as u32;
    let extended = STARTUPINFOEXW {
        StartupInfo: startup,
        lpAttributeList: LPPROC_THREAD_ATTRIBUTE_LIST(raw),
    };
    create(ptr::from_ref(&extended).cast())
}
