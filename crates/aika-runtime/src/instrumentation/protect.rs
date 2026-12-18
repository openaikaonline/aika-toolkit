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
