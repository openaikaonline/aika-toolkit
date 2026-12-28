//! Conventional `d3d9` proxy.
//!
//! The AIKA client imports exactly one function from D3D9
//! (`Direct3DCreate9`). This DLL forwards it to the real system DLL, boots
//! `aika_runtime.dll` from the same directory (lazily, outside the loader
//! lock), and hooks `IDirect3D9::CreateDevice` on the returned interface so
//! the runtime receives the game's real `IDirect3DDevice9` through
//! `aika_runtime_provide_device`.
//!
//! The proxy never owns the device: it does not call `AddRef`/`Release`, the
//! device stays the game's COM object, and the runtime only keeps a raw
//! pointer under its documented `revoke-before-release` contract.
//!
//! No manual mapping, no reflective loading: this is the documented Windows
//! DLL search order doing its job.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::OnceLock;
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GetProcAddress, LoadLibraryW,
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_EXECUTE_READWRITE};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    const RUNTIME_DLL: &str = "aika_runtime.dll";

    /// Index of `CreateDevice` in the `IDirect3D9` vtable (IUnknown + 13 methods).
    const CREATE_DEVICE_VTABLE_INDEX: usize = 16;

    type Direct3DCreate9Fn = unsafe extern "system" fn(u32) -> *mut c_void;
    type RuntimeInitFn = unsafe extern "C" fn() -> i32;
    type ProvideDeviceFn = unsafe extern "C" fn(*mut c_void) -> i32;

    type CreateDeviceFn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        isize,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> i32;

    static REAL_FN: OnceLock<Option<Direct3DCreate9Fn>> = OnceLock::new();
    static CREATE_DEVICE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    static CREATE_DEVICE_HOOKED: OnceLock<bool> = OnceLock::new();

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Directory containing this proxy DLL.
    fn own_module_dir() -> Option<std::path::PathBuf> {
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

    /// Boot `aika_runtime.dll` at most once (outside the loader lock).
    fn ensure_runtime() -> Option<*mut c_void> {
        static RUNTIME_MODULE: OnceLock<usize> = OnceLock::new();
        let module = *RUNTIME_MODULE.get_or_init(|| {
            let Some(dir) = own_module_dir() else {
                return 0;
            };
            let wide = to_wide(&dir.join(RUNTIME_DLL).to_string_lossy());
            let module = unsafe { LoadLibraryW(wide.as_ptr()) };
            if module == unsafe { std::mem::zeroed() } {
                return 0;
            }
            let Some(init_ptr) =
                (unsafe { GetProcAddress(module, c"aika_runtime_init".as_ptr() as *const u8) })
            else {
                return 0;
            };
            let init: RuntimeInitFn = unsafe { std::mem::transmute(init_ptr) };
            // STATUS_OK or STATUS_ALREADY_RUNNING are both fine: one runtime only.
            if matches!(unsafe { init() }, 0 | 3) {
                module as usize
            } else {
                0
            }
        });
        if module == 0 {
            None
        } else {
            Some(module as *mut c_void)
        }
    }

    fn provide_device_to_runtime(device: *mut c_void) {
        let Some(module) = ensure_runtime() else {
            return;
        };
        let Some(proc) = (unsafe {
            GetProcAddress(module, c"aika_runtime_provide_device".as_ptr() as *const u8)
        }) else {
            return;
        };
        let provide: ProvideDeviceFn = unsafe { std::mem::transmute(proc) };
        let _ = unsafe { provide(device) };
    }

    unsafe extern "system" fn create_device_detour(
        this: *mut c_void,
        adapter: u32,
        device_type: u32,
        focus_window: isize,
        behavior_flags: u32,
        params: *mut c_void,
        returned_device: *mut *mut c_void,
    ) -> i32 {
        let original: CreateDeviceFn =
            std::mem::transmute(CREATE_DEVICE_ORIGINAL.load(Ordering::SeqCst));
        let hr = original(
            this,
            adapter,
            device_type,
            focus_window,
            behavior_flags,
            params,
            returned_device,
        );
        if hr >= 0 && !returned_device.is_null() {
            let device = *returned_device;
            if !device.is_null() {
                provide_device_to_runtime(device);
            }
        }
        hr
    }

    /// Hook `IDirect3D9::CreateDevice` once on the shared vtable.
    fn hook_create_device(d3d9: *mut c_void) {
        if *CREATE_DEVICE_HOOKED.get_or_init(|| {
            if d3d9.is_null() {
                return false;
            }
            let vtable = unsafe { *(d3d9 as *mut *mut usize) };
            if vtable.is_null() {
                return false;
            }
            let slot = unsafe { vtable.add(CREATE_DEVICE_VTABLE_INDEX) };
            let original = unsafe { *slot };
            if original == 0 {
                return false;
            }
            CREATE_DEVICE_ORIGINAL.store(original, Ordering::SeqCst);
            let detour: CreateDeviceFn = create_device_detour;
            let mut old_protection: u32 = 0;
            let ok = unsafe {
                VirtualProtect(
                    slot as *const c_void,
                    std::mem::size_of::<usize>(),
                    PAGE_EXECUTE_READWRITE,
                    &mut old_protection,
                )
            };
            if ok == 0 {
                return false;
            }
            unsafe { *slot = detour as usize };
            let mut restored: u32 = 0;
            unsafe {
                VirtualProtect(
                    slot as *const c_void,
                    std::mem::size_of::<usize>(),
                    old_protection,
                    &mut restored,
                )
            };
            true
        }) {}
    }

    fn real_d3d9() -> Option<Direct3DCreate9Fn> {
        *REAL_FN.get_or_init(|| unsafe {
            let mut sys_dir = [0u16; 260];
            let len = GetSystemDirectoryW(sys_dir.as_mut_ptr(), sys_dir.len() as u32);
            if len == 0 || len as usize >= sys_dir.len() {
                return None;
            }
            let mut full_path: Vec<u16> = sys_dir[..len as usize].to_vec();
            full_path.extend("\\d3d9.dll".encode_utf16());
            full_path.push(0);
            let module = LoadLibraryW(full_path.as_ptr());
            if module == std::mem::zeroed() {
                return None;
            }
            let proc = GetProcAddress(module, c"Direct3DCreate9".as_ptr() as *const u8)?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Direct3DCreate9Fn,
            >(proc))
        })
    }

    /// Exported under the exact name the game imports.
    ///
    /// # Safety
    /// Mirrors the D3D9 contract: `sdk_version` must be `D3D_SDK_VERSION`.
    #[no_mangle]
    pub unsafe extern "system" fn Direct3DCreate9(sdk_version: u32) -> *mut c_void {
        let Some(real) = real_d3d9() else {
            return std::ptr::null_mut();
        };
        let d3d9 = real(sdk_version);
        if !d3d9.is_null() {
            hook_create_device(d3d9);
        }
        d3d9
    }
}

#[cfg(windows)]
pub use imp::Direct3DCreate9;
