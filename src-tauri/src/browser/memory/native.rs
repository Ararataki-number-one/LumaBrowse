//! Read-only, optional process metadata. The old Toolhelp path remains available
//! on Windows versions that do not implement SystemBasicProcessInformation.
use super::os::Process;
use std::ffi::c_void;
use std::sync::LazyLock;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{s, w};
use zeroize::Zeroizing;

// SAFETY: NTSTATUS is i32, lengths are ULONG and buffers are caller-owned.
type QuerySystem = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
// SAFETY: Only the matching ntdll process-query export receives a live query handle.
type QueryProcess = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
// SAFETY: This FARPROC type is only used for conversion, never for invocation.
type Export = unsafe extern "system" fn() -> isize;
const LENGTH_MISMATCH: i32 = 0xc0000004u32 as i32;
const BUFFER_TOO_SMALL: i32 = 0xc0000023u32 as i32;
const BASIC_PROCESSES: u32 = 252;
const PROCESS_COMMAND_LINE: u32 = 60;

static QUERY_SYSTEM: LazyLock<Option<QuerySystem>> = LazyLock::new(|| {
    // SAFETY: ntdll is loaded for the process lifetime. The exported function
    // has the NTAPI calling convention and four parameters specified above.
    unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let proc = GetProcAddress(module, s!("NtQuerySystemInformation"))?;
        Some(std::mem::transmute::<Export, QuerySystem>(proc))
    }
});

static QUERY_PROCESS: LazyLock<Option<QueryProcess>> = LazyLock::new(|| {
    // SAFETY: The module stays loaded. Use only the named five-argument NTAPI
    // export. An absent symbol disables role detection, not memory accounting.
    unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let proc = GetProcAddress(module, s!("NtQueryInformationProcess"))?;
        Some(std::mem::transmute::<Export, QueryProcess>(proc))
    }
});

// Store the kernel response in aligned, initialized memory. Retry bounded size
// changes if more processes appeared between the two calls.
fn read_into(
    buf: &mut Vec<u64>,
    limit: usize,
    mut query: impl FnMut(*mut c_void, u32, &mut u32) -> i32,
) -> Option<usize> {
    for _ in 0..4 {
        let mut count = 0u32;
        let size = buf.len().checked_mul(8)?;
        let status = query(buf.as_mut_ptr().cast(), size.try_into().ok()?, &mut count);
        let count = count as usize;
        if status == 0 {
            return (count > 0 && count <= size).then_some(count);
        }
        if !matches!(status, LENGTH_MISMATCH | BUFFER_TOO_SMALL) || count > limit || size >= limit {
            return None;
        }
        let need = count.max(size * 2).min(limit).div_ceil(8);
        buf.try_reserve_exact(need - buf.len()).ok()?;
        buf.resize(need, 0);
    }
    None
}

pub(super) fn process_list() -> Option<Vec<Process>> {
    if usize::BITS != 64 {
        return None;
    }
    let query = (*QUERY_SYSTEM)?;
    let mut buf = vec![0u64; 8192];
    let bytes = read_into(&mut buf, 8 * 1024 * 1024, |ptr, len, count| {
        // SAFETY: ptr denotes len writable bytes for the duration of this call.
        unsafe { query(BASIC_PROCESSES, ptr, len, count) }
    })?;
    parse_processes(&buf, bytes)
}

// x64 SYSTEM_BASICPROCESS_INFORMATION: NextEntryOffset (ULONG), padding,
// two pointer-sized IDs, SequenceNumber and UNICODE_STRING. Never follow the
// image pointer. If the layout changes, use the supported Toolhelp fallback.
fn parse_processes(buf: &[u64], bytes: usize) -> Option<Vec<Process>> {
    let mut rows = Vec::with_capacity((bytes / 72).min(4096));
    let mut pos = 0usize;
    loop {
        let remaining = bytes.checked_sub(pos)?;
        if remaining < 48 {
            return None;
        }
        let start = pos / 8;
        let row = buf.get(start..start + 6)?;
        let next = row[0] as u32 as usize;
        let pid = u32::try_from(row[1]).ok()?;
        if pid != 0 {
            rows.push(Process {
                pid,
                parent: u32::try_from(row[2]).ok()?,
                sequence: row[3],
            });
        }
        if next == 0 {
            break;
        }
        if next < 48 || !next.is_multiple_of(8) || next >= remaining {
            return None;
        }
        pos = pos.checked_add(next)?;
    }
    rows.iter()
        .any(|p| p.pid == std::process::id())
        .then_some(rows)
}

/// Only called for a known browser in the manager's own tree, by the explicit
/// detail endpoint. Keep the string local, bounded, and zeroed after inspection.
pub(super) fn command_role(handle: HANDLE) -> Option<&'static str> {
    if usize::BITS != 64 {
        return None;
    }
    let query = (*QUERY_PROCESS)?;
    let mut buf = Zeroizing::new(vec![0u64; 512]);
    let count = read_into(&mut buf, 68 * 1024, |ptr, len, count| {
        // SAFETY: read-only handle lives through the call. ptr is a valid
        // aligned destination of len bytes and count points to a u32.
        unsafe { query(handle, PROCESS_COMMAND_LINE, ptr, len, count) }
    })?;
    let text = command_slice(&buf, count)?;
    Some(classify(text))
}

fn command_slice(buf: &[u64], count: usize) -> Option<&[u16]> {
    if count < 16 || count > std::mem::size_of_val(buf) {
        return None;
    }
    let len = buf[0] as u16 as usize;
    let max = (buf[0] >> 16) as u16 as usize;
    let offset = (buf[1] as usize).checked_sub(buf.as_ptr() as usize)?;
    if len == 0
        || len > max
        || !len.is_multiple_of(2)
        || offset < 16
        || !offset.is_multiple_of(2)
        || offset.checked_add(len)? > count
    {
        return None;
    }
    // SAFETY: the checked offset and length are aligned, entirely within the
    // initialized u64 allocation, and the result borrows that same allocation.
    Some(unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u16>().add(offset / 2), len / 2) })
}

fn classify(text: &[u16]) -> &'static str {
    let mut role = "main";
    for part in text.split(|c| matches!(c, 9 | 32)) {
        if part.first() != Some(&45) {
            continue;
        }
        if part
            .iter()
            .copied()
            .eq("--utility-sub-type=network.mojom.NetworkService".encode_utf16())
        {
            return "network";
        }
        if !part.iter().copied().take(7).eq("--type=".encode_utf16()) {
            continue;
        }
        role = ["gpu-process", "renderer", "utility"]
            .into_iter()
            .find(|name| part[7..].iter().copied().eq(name.encode_utf16()))
            .unwrap_or("other");
        if role == "gpu-process" {
            role = "gpu";
        }
    }
    role
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_local_roles_without_returning_arguments() {
        for (args, expected) in [
            (
                "--type=utility --utility-sub-type=network.mojom.NetworkService",
                "network",
            ),
            ("--type=utility --secret=fake", "utility"),
            ("--type=gpu-process", "gpu"),
            ("--type=renderer", "renderer"),
            ("--type=crashpad-handler", "other"),
            ("--user-data-dir=fake", "main"),
        ] {
            assert_eq!(classify(&args.encode_utf16().collect::<Vec<_>>()), expected);
        }
    }

    #[test]
    fn rejects_short_or_inconsistent_os_records() {
        let mut buf = [0u64; 8];
        buf[1] = u64::from(std::process::id());
        assert_eq!(parse_processes(&buf, 48).unwrap().len(), 1);
        assert!(parse_processes(&buf, 47).is_none());
        for offset in [1, 5, 40, 49, 64, u32::MAX] {
            buf[0] = u64::from(offset);
            assert!(parse_processes(&buf, 64).is_none());
        }
        buf[0] = 4 | (6 << 16);
        buf[1] = buf.as_ptr() as u64 + 16;
        assert_eq!(command_slice(&buf, 20).unwrap().len(), 2);
        assert!(command_slice(&buf, 19).is_none());
        buf[1] = u64::MAX;
        assert!(command_slice(&buf, 64).is_none());
    }
}
