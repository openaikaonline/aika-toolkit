//! Integration harness for the DINPUT8 proxy.
//!
//! Usage: `proxy_smoke <dir-containing-dinput8-and-aika_runtime-dlls>`
//!
//! Loads the proxy, resolves `DirectInput8Create`, performs a real call and
//! verifies both the forwarded result and the runtime side effects (log file
//! created in the same directory). This exercises the exact loading chain the
//! game uses without running the game.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // IID_IDirectInput8A, from the Windows SDK dinput.h.
    const IID_DIRECTINPUT8A: Guid = Guid {
        data1: 0xBF79_8030,
        data2: 0x483A,
        data3: 0x4DA2,
        data4: [0xAA, 0x99, 0x5D, 0x64, 0xED, 0x36, 0x97, 0x00],
    };

    const DIRECTINPUT_VERSION: u32 = 0x0800;

    type DirectInput8CreateFn = unsafe extern "system" fn(
        hinst: usize,
        dw_version: u32,
        riidltf: *const c_void,
        ppv_out: *mut *mut c_void,
        punk_outer: *mut c_void,
    ) -> i32;

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn main() -> std::process::ExitCode {
        let args: Vec<String> = std::env::args().collect();
        let Some(dir) = args.get(1) else {
            eprintln!("usage: proxy_smoke <dir-with-dlls>");
            return std::process::ExitCode::from(2);
        };
        let proxy_path = std::path::Path::new(dir).join("dinput8.dll");
        if !proxy_path.exists() {
            eprintln!("FAIL: proxy not found at {}", proxy_path.display());
            return std::process::ExitCode::from(2);
        }

        let wide = to_wide(&proxy_path.to_string_lossy());
        let module =
            unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide.as_ptr()) };
        if module == unsafe { std::mem::zeroed() } {
            eprintln!("FAIL: LoadLibraryW({}) failed", proxy_path.display());
            return std::process::ExitCode::from(1);
        }
        println!("PASS load: {}", proxy_path.display());

        let Some(proc) = (unsafe {
            windows_sys::Win32::System::LibraryLoader::GetProcAddress(
                module,
                c"DirectInput8Create".as_ptr() as *const u8,
            )
        }) else {
            eprintln!("FAIL: DirectInput8Create not exported");
            return std::process::ExitCode::from(1);
        };
        let create: DirectInput8CreateFn = unsafe { std::mem::transmute(proc) };
        println!("PASS export: DirectInput8Create resolved");

        let hinst = unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null())
        };
        let mut out: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            create(
                hinst as usize,
                DIRECTINPUT_VERSION,
                &IID_DIRECTINPUT8A as *const Guid as *const c_void,
                &mut out,
                std::ptr::null_mut(),
            )
        };
        if hr != 0 {
            eprintln!("FAIL: DirectInput8Create returned HRESULT 0x{hr:08X}");
            return std::process::ExitCode::from(1);
        }
        if out.is_null() {
            eprintln!("FAIL: DirectInput8Create returned a null interface");
            return std::process::ExitCode::from(1);
        }
        println!("PASS forward: real DirectInput8 returned an interface");

        let log = std::path::Path::new(dir)
            .join("aika-runtime-data")
            .join("logs")
            .join("aika-runtime.log");
        if !log.exists() {
            eprintln!("FAIL: runtime log not created at {}", log.display());
            return std::process::ExitCode::from(1);
        }
        let contents = std::fs::read_to_string(&log).unwrap_or_default();
        if !contents.contains("AIKA Runtime") {
            eprintln!("FAIL: runtime log does not contain the boot marker");
            return std::process::ExitCode::from(1);
        }
        println!(
            "PASS runtime: booted lazily and logged to {}",
            log.display()
        );
        std::process::ExitCode::SUCCESS
    }
}

#[cfg(windows)]
pub fn main() -> std::process::ExitCode {
    imp::main()
}

#[cfg(not(windows))]
pub fn main() -> std::process::ExitCode {
    eprintln!("proxy_smoke is only supported on Windows");
    std::process::ExitCode::from(2)
}
