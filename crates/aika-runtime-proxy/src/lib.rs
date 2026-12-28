//! Conventional `dinput8.dll` proxy.
//!
//! The game imports exactly one function from DINPUT8 (`DirectInput8Create`).
//! This DLL forwards that call to the real system DLL and, on the first call,
//! boots `aika_runtime.dll` from the same directory. If anything fails the
//! proxy stays transparent: the game keeps working exactly as without it, and
//! deleting `dinput8.dll` fully reverts the change.
//!
//! No manual mapping, no reflective loading: this is the documented Windows
//! DLL search order doing its job.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    const E_FAIL: i32 = 0x80004005u32 as i32;

    /// File name of the runtime module as produced by the `aika-runtime` crate.
    const RUNTIME_DLL: &str = "aika_runtime.dll";

    /// ABI-compatible shape of `DirectInput8Create`. Handles are pointer-sized
    /// integers on Win32, which covers every windows-sys handle representation.
    type DirectInput8CreateFn = unsafe extern "system" fn(
        hinst: usize,
        dw_version: u32,
        riidltf: *const c_void,
        ppv_out: *mut *mut c_void,
        punk_outer: *mut c_void,
    ) -> i32;

    type RuntimeInitFn = unsafe extern "C" fn() -> i32;

    static REAL_FN: OnceLock<Option<DirectInput8CreateFn>> = OnceLock::new();
    static RUNTIME_BOOTED: OnceLock<bool> = OnceLock::new();

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Directory containing this proxy DLL.
    fn own_module_dir() -> Option<std::path::PathBuf> {
        use windows_sys::Win32::System::LibraryLoader::{
            GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        };

        let address = own_module_dir as *const () as *const u16;
        let mut module = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                address,
                &mut module,
            )
        };
        if ok == 0 {
            return None;
        }
        let mut buffer = [0u16; 260];
        let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
        if len == 0 || len as usize >= buffer.len() {
            return None;
        }
        let full = std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]));
        full.parent().map(|p| p.to_path_buf())
    }

    /// Boot `aika_runtime.dll` at most once. Runs outside the loader lock because
    /// it is triggered by an exported call, not by `DllMain`.
    fn ensure_runtime() -> bool {
        *RUNTIME_BOOTED.get_or_init(|| {
            let Some(dir) = own_module_dir() else {
                return false;
            };
            let runtime_path = dir.join(RUNTIME_DLL);
            let wide = to_wide(&runtime_path.to_string_lossy());
            let module =
                unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide.as_ptr()) };
            if module == unsafe { std::mem::zeroed() } {
                return false;
            }
            let proc = unsafe {
                windows_sys::Win32::System::LibraryLoader::GetProcAddress(
                    module,
                    c"aika_runtime_init".as_ptr() as *const u8,
                )
            };
            let Some(init_ptr) = proc else { return false };
            let init: RuntimeInitFn = unsafe { std::mem::transmute(init_ptr) };
            unsafe { init() == 0 }
        })
    }

    fn real_dinput8() -> Option<DirectInput8CreateFn> {
        *REAL_FN.get_or_init(|| unsafe {
            use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
            use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

            // Load the system DLL by full path. Loading by base name would return
            // this very proxy, because the loader resolves already-loaded module
            // names before applying any search flags.
            let mut sys_dir = [0u16; 260];
            let len = GetSystemDirectoryW(sys_dir.as_mut_ptr(), sys_dir.len() as u32);
            if len == 0 || len as usize >= sys_dir.len() {
                return None;
            }
            let mut full_path: Vec<u16> = sys_dir[..len as usize].to_vec();
            full_path.extend("\\dinput8.dll".encode_utf16());
            full_path.push(0);

            let module = LoadLibraryW(full_path.as_ptr());
            if module == std::mem::zeroed() {
                return None;
            }
            let proc = GetProcAddress(module, c"DirectInput8Create".as_ptr() as *const u8)?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                DirectInput8CreateFn,
            >(proc))
        })
    }

    /// Exported under the exact name the game imports.
    ///
    /// # Safety
    /// Mirrors the DINPUT8 contract: `riidltf` must point to a valid interface id
    /// and `ppv_out` to a writable pointer.
    #[no_mangle]
    pub unsafe extern "system" fn DirectInput8Create(
        hinst: usize,
        dw_version: u32,
        riidltf: *const c_void,
        ppv_out: *mut *mut c_void,
        punk_outer: *mut c_void,
    ) -> i32 {
        let _ = ensure_runtime();
        match real_dinput8() {
            Some(real) => real(hinst, dw_version, riidltf, ppv_out, punk_outer),
            None => E_FAIL,
        }
    }
}

#[cfg(windows)]
pub use imp::DirectInput8Create;
