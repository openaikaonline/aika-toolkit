//! Boots a full runtime (Lua + IPC) and drives the `PresentInstrumentor`
//! through its whole lifecycle on a real D3D9 device, so every phase can be
//! tailed through the MCP adapter or the host CLI.
//!
//! Timeline (seconds since start):
//!   0..8   hooked   - presenting, `frame.present` is published
//!   8..13  revoked  - device revoked, presenting without the hook
//!  13..18  hooked   - device provided again (new generation)
//!  18..22  dropped  - the runtime is dropped (registry shutdown); presenting
//!                     continues, no more events
//!
//! Run: `cargo run -p aika-runtime --example present_runtime_demo`
//! Then: `aika-runtime-host --pid <pid> events tail --pattern frame.present`

#[cfg(windows)]
mod imp {
    use aika_runtime::config::RuntimeConfig;
    use aika_runtime::instrumentation::present::{
        presents_count, DeviceSource, PresentInstrumentor,
    };
    use aika_runtime::runtime::Runtime;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, RegisterClassW, CW_USEDEFAULT, WNDCLASSW,
        WS_OVERLAPPEDWINDOW,
    };

    const D3D_SDK_VERSION: u32 = 32;

    #[link(name = "d3d9")]
    extern "system" {
        fn Direct3DCreate9(sdk_version: u32) -> *mut c_void;
    }

    const D3DADAPTER_DEFAULT: u32 = 0;
    const D3DDEVTYPE_HAL: u32 = 1;
    const D3DCREATE_SOFTWARE_VERTEXPROCESSING: u32 = 0x20;
    const D3DSWAPEFFECT_DISCARD: u32 = 1;
    const D3DFMT_X8R8G8B8: u32 = 22;
    const D3DERR_OK: i32 = 0;

    #[repr(C)]
    #[derive(Default)]
    struct PresentParameters {
        back_buffer_width: u32,
        back_buffer_height: u32,
        back_buffer_format: u32,
        back_buffer_count: u32,
        multisample_type: u32,
        multisample_quality: u32,
        swap_effect: u32,
        device_window: isize,
        windowed: i32,
        enable_auto_depth_stencil: i32,
        auto_depth_stencil_format: u32,
        flags: u32,
        fullscreen_refresh_rate: u32,
        presentation_interval: u32,
    }

    type CreateDeviceFn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        isize,
        u32,
        *mut PresentParameters,
        *mut *mut c_void,
    ) -> i32;

    type PresentFn = unsafe extern "system" fn(
        *mut c_void,
        *const c_void,
        *const c_void,
        isize,
        *const c_void,
    ) -> i32;

    fn vtable_entry(object: *mut c_void, index: usize) -> usize {
        unsafe {
            let vtable = *(object as *mut *mut usize);
            *vtable.add(index)
        }
    }

    pub fn main() {
        let dir = std::env::temp_dir().join("aika-present-runtime-demo");
        std::fs::create_dir_all(&dir).expect("create data dir");
        let mut config = RuntimeConfig::default();
        config.instrumentation.frame = true;
        let runtime = Runtime::boot(dir, config).expect("runtime boots");
        let pid = std::process::id();
        println!("runtime pid={pid}");

        unsafe {
            let class_name: Vec<u16> = "AikaPresentRuntimeDemo\0".encode_utf16().collect();
            let title: Vec<u16> = "present runtime demo\0".encode_utf16().collect();
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(DefWindowProcW),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            assert_ne!(RegisterClassW(&wc), 0, "RegisterClassW failed");
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                320,
                240,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                wc.hInstance,
                std::ptr::null_mut(),
            );
            assert!(!hwnd.is_null(), "CreateWindowExW failed");

            let d3d9 = Direct3DCreate9(D3D_SDK_VERSION);
            assert!(!d3d9.is_null(), "Direct3DCreate9 failed");
            let mut params = PresentParameters {
                back_buffer_width: 320,
                back_buffer_height: 240,
                back_buffer_format: D3DFMT_X8R8G8B8,
                back_buffer_count: 1,
                swap_effect: D3DSWAPEFFECT_DISCARD,
                windowed: 1,
                device_window: hwnd as isize,
                ..Default::default()
            };
            let create_device: CreateDeviceFn = std::mem::transmute(vtable_entry(d3d9, 16));
            let mut device: *mut c_void = std::ptr::null_mut();
            let hr = create_device(
                d3d9,
                D3DADAPTER_DEFAULT,
                D3DDEVTYPE_HAL,
                hwnd as isize,
                D3DCREATE_SOFTWARE_VERTEXPROCESSING,
                &mut params,
                &mut device,
            );
            assert_eq!(hr, D3DERR_OK, "CreateDevice failed: 0x{hr:08X}");

            let generation =
                PresentInstrumentor::provide_device(device, DeviceSource::CreatedByHost)
                    .expect("device provided");
            println!("device provided (generation {generation})");

            let start = Instant::now();
            let mut runtime = Some(runtime);
            let mut last_report = Instant::now();
            let mut revoked = false;
            let mut reprovided = false;
            loop {
                let t = start.elapsed().as_secs_f32();
                if t >= 24.0 {
                    break;
                }
                // Re-read the slot every frame: after revoke/shutdown the vtable
                // holds the original Present again.
                let present: PresentFn = std::mem::transmute(vtable_entry(device, 17));
                present(
                    device,
                    std::ptr::null(),
                    std::ptr::null(),
                    hwnd as isize,
                    std::ptr::null(),
                );
                if let Some(rt) = &runtime {
                    rt.pump(Duration::from_millis(10));
                }
                if !revoked && t >= 8.0 {
                    PresentInstrumentor::revoke_device(generation).expect("revoke");
                    println!(
                        "T+{t:.0}s phase=revoked hooked={}",
                        PresentInstrumentor::is_hooked()
                    );
                    revoked = true;
                }
                if revoked && !reprovided && t >= 13.0 {
                    let g2 = PresentInstrumentor::provide_device(device, DeviceSource::HandedOver)
                        .expect("re-provide");
                    println!(
                        "T+{t:.0}s phase=reprovided generation={g2} hooked={}",
                        PresentInstrumentor::is_hooked()
                    );
                    reprovided = true;
                }
                if t >= 18.0 {
                    if let Some(rt) = runtime.take() {
                        drop(rt);
                        println!(
                            "T+{t:.0}s phase=dropped runtime_released hooked={}",
                            PresentInstrumentor::is_hooked()
                        );
                    }
                }
                if last_report.elapsed() >= Duration::from_secs(1) {
                    println!(
                        "T+{t:.0}s presents={} hooked={}",
                        presents_count(),
                        PresentInstrumentor::is_hooked()
                    );
                    last_report = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(16));
            }
            println!("final presents={}", presents_count());
        }
        println!("PRESENT RUNTIME DEMO FINISHED");
    }
}

#[cfg(windows)]
pub fn main() {
    imp::main();
}

#[cfg(not(windows))]
pub fn main() {
    eprintln!("this example requires Windows and Direct3D 9");
}
