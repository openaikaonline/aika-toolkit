//! Platform helpers (module directory discovery).

use std::path::PathBuf;

/// Directory containing the current module (the runtime DLL when loaded into
/// the game, the test executable otherwise).
#[cfg(windows)]
pub fn module_dir() -> Option<PathBuf> {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };

    // Any address inside this module is enough to identify it.
    let address = module_dir as *const () as *const u16;
    let mut module: HMODULE = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            address,
            &mut module,
        )
    };
    if ok == 0 {
        return None;
    }
    let mut buffer = [0u16; 260];
    let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 {
        return None;
    }
    let full = PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]));
    full.parent().map(|p| p.to_path_buf())
}

#[cfg(not(windows))]
pub fn module_dir() -> Option<PathBuf> {
    std::env::current_dir().ok()
}
