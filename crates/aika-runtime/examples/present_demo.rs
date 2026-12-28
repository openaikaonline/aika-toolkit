//! Reproducible demonstration of the full `PresentInstrumentor` lifecycle on
//! a real D3D9 device.
//!
//! Creates a hidden window and a real HAL device through `d3d9.dll`, starts
//! the instrumentor through the `InstrumentationRegistry`, hands the device
//! over, presents frames, revokes, reinstalls and shuts down - asserting the
//! published `frame.present` events at every step. This is the "controlled
//! D3D9 demo application" of the gap analysis: it validates the mechanism end
//! to end in a process owned by this project - never in the game client.
//!
//! Run: `cargo run -p aika-runtime --example present_demo`

#[cfg(windows)]
mod imp {
    use aika_runtime::event::{register_standard_events, EventBus, EventId};
    use aika_runtime::instrumentation::present::{
        presents_count, DeviceSource, PresentInstrumentor,
    };
    use aika_runtime::instrumentation::{InstrumentationContext, InstrumentationRegistry};
    use aika_runtime::logging::Logger;
    use aika_runtime::observer::{CallbackKind, CallbackResult, Filter, Subscriber};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, CW_USEDEFAULT, WNDCLASSW,
        WS_OVERLAPPEDWINDOW,
    };

    /// `D3D_SDK_VERSION` for the Direct3D 9 runtime (d3d9.h).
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

    /// `D3DPRESENT_PARAMETERS` from d3d9types.h (14 fields, no display mode).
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

    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;

    fn vtable_entry(object: *mut c_void, index: usize) -> usize {
        unsafe {
            let vtable = *(object as *mut *mut usize);
            *vtable.add(index)
        }
    }

    fn check(label: &str, condition: bool) {
        println!("[{}] {label}", if condition { "PASS" } else { "FAIL" });
        assert!(condition, "{label}");
    }

    pub fn main() {
        let class_name: Vec<u16> = "AikaPresentDemo\0".encode_utf16().collect();
        let title: Vec<u16> = "present demo\0".encode_utf16().collect();
        unsafe {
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
                640,
                480,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                wc.hInstance,
                std::ptr::null_mut(),
            );
            assert!(!hwnd.is_null(), "CreateWindowExW failed");

            let d3d9 = Direct3DCreate9(D3D_SDK_VERSION);
            assert!(
                !d3d9.is_null(),
                "Direct3DCreate9 failed (d3d9.dll missing?)"
            );

            let mut params = PresentParameters {
                back_buffer_width: 640,
                back_buffer_height: 480,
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
            assert!(!device.is_null());

            // Event bus with a Rust subscriber counting frame.present events.
            let bus = Arc::new(EventBus::new(Default::default()));
            register_standard_events(&bus).expect("catalog");
            let seen = Arc::new(AtomicUsize::new(0));
            let seen_cb = Arc::clone(&seen);
            bus.subscribe(
                &EventId::new("frame.present"),
                Subscriber {
                    priority: 0,
                    once: false,
                    filter: Filter::All,
                    affinity: aika_runtime::event::Affinity::Main,
                    callback: CallbackKind::Rust(Arc::new(move |_| {
                        seen_cb.fetch_add(1, Ordering::SeqCst);
                        CallbackResult::Continue
                    })),
                    owner: None,
                },
            )
            .expect("subscribe");
            let context = InstrumentationContext {
                bus: Arc::clone(&bus),
                logger: Logger::default(),
            };

            // 1. Start through the registry; no device yet -> not hooked.
            let mut registry = InstrumentationRegistry::new();
            registry
                .start(Box::new(PresentInstrumentor::new()), &context)
                .expect("instrumentor starts");
            check(
                "init without device leaves the hook uninstalled",
                !PresentInstrumentor::is_hooked(),
            );

            // 2. Hand the device over and present three frames.
            let generation =
                PresentInstrumentor::provide_device(device, DeviceSource::CreatedByHost)
                    .expect("device provided");
            check(
                "provide_device installs the hook",
                PresentInstrumentor::is_hooked(),
            );
            let present: PresentFn = std::mem::transmute(vtable_entry(device, 17));
            let before = presents_count();
            for _ in 0..3 {
                present(
                    device,
                    std::ptr::null(),
                    std::ptr::null(),
                    hwnd as isize,
                    std::ptr::null(),
                );
                bus.pump_main(std::time::Duration::from_millis(20));
            }
            check(
                "three frame.present events received",
                seen.load(Ordering::SeqCst) == 3,
            );
            check(
                "presentation metric counts the calls",
                presents_count() == before + 3,
            );

            // 3. Duplicate provide is rejected.
            check(
                "duplicate provide_device is rejected",
                PresentInstrumentor::provide_device(device, DeviceSource::HandedOver).is_err(),
            );

            // 4. Revoke restores the vtable.
            PresentInstrumentor::revoke_device(generation).expect("revoke");
            check(
                "revoke_device removes the hook",
                !PresentInstrumentor::is_hooked(),
            );
            let present_after: PresentFn = std::mem::transmute(vtable_entry(device, 17));
            present_after(
                device,
                std::ptr::null(),
                std::ptr::null(),
                hwnd as isize,
                std::ptr::null(),
            );
            bus.pump_main(std::time::Duration::from_millis(20));
            check("no events after revoke", seen.load(Ordering::SeqCst) == 3);

            // 5. Reinstall with a fresh generation.
            let generation2 = PresentInstrumentor::provide_device(device, DeviceSource::HandedOver)
                .expect("reinstall");
            check("reinstall uses a new generation", generation2 != generation);
            present(
                device,
                std::ptr::null(),
                std::ptr::null(),
                hwnd as isize,
                std::ptr::null(),
            );
            bus.pump_main(std::time::Duration::from_millis(20));
            check(
                "event received after reinstall",
                seen.load(Ordering::SeqCst) == 4,
            );

            // 6. Shutdown removes the hook while the device is still alive.
            registry.stop_all();
            check(
                "shutdown removes the hook",
                !PresentInstrumentor::is_hooked(),
            );
            let present_final: PresentFn = std::mem::transmute(vtable_entry(device, 17));
            present_final(
                device,
                std::ptr::null(),
                std::ptr::null(),
                hwnd as isize,
                std::ptr::null(),
            );
            bus.pump_main(std::time::Duration::from_millis(20));
            check("no events after shutdown", seen.load(Ordering::SeqCst) == 4);

            // 7. Lifetime: the device is released only after the hook is gone.
            let release: ReleaseFn = std::mem::transmute(vtable_entry(device, 2));
            release(device);
            release(d3d9);
            DestroyWindow(hwnd);
        }
        println!("PRESENT DEMO PASSED");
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
