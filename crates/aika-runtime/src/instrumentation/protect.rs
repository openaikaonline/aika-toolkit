//! Protection-aware pointer writes.
//!
//! IATs and COM vtables live in read-only sections; patching them requires
//! `VirtualProtect` around the write and restoring the previous protection.

use std::ffi::c_void;
use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_EXECUTE_READWRITE};

/// Replace `*slot` with `value`, temporarily making the page writable.
///
/// # Safety
/// `slot` must be a valid, aligned pointer into a committed region.
/// Returns the previous value, or `None` when the protection change fails.
pub unsafe fn write_pointer(slot: *mut usize, value: usize) -> Option<usize> {
    let mut old_protection: u32 = 0;
    if VirtualProtect(
        slot as *const c_void,
        std::mem::size_of::<usize>(),
        PAGE_EXECUTE_READWRITE,
        &mut old_protection,
    ) == 0
    {
        return None;
    }
    let previous = *slot;
    *slot = value;
    let mut restored: u32 = 0;
    VirtualProtect(
        slot as *const c_void,
        std::mem::size_of::<usize>(),
        old_protection,
        &mut restored,
    );
    Some(previous)
}

/// Overwrite `bytes.len()` bytes starting at `addr`, returning the original bytes.
///
/// # Safety
/// `addr` must point to a committed memory region of at least `bytes.len()` bytes.
#[allow(dead_code)]
pub unsafe fn write_bytes(addr: *mut u8, bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    let mut old_protection: u32 = 0;
    if VirtualProtect(
        addr as *const c_void,
        bytes.len(),
        PAGE_EXECUTE_READWRITE,
        &mut old_protection,
    ) == 0
    {
        return None;
    }
    let mut previous = vec![0u8; bytes.len()];
    std::ptr::copy_nonoverlapping(addr, previous.as_mut_ptr(), bytes.len());
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr, bytes.len());
    let mut restored: u32 = 0;
    VirtualProtect(
        addr as *const c_void,
        bytes.len(),
        old_protection,
        &mut restored,
    );
    Some(previous)
}
