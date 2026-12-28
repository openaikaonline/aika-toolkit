//! WndProc subclass instrumentation.
//!
//! Finds the game window by class name (`"AikaClient Window"`, confirmed in
//! the decompiled client) and subclasses its window procedure to publish
//! `window.message` (and `input.key` for keyboard messages) before chaining
//! to the original procedure. The original procedure is always called with
//! the untouched arguments, and `shutdown` restores it exactly.

use super::{InstrumentationContext, Instrumentor};
use crate::error::{ErrorKind, ScriptError};
use crate::event::{Event, EventBus, EventId, EventPayload};
use crate::logging::Logger;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, EnumWindows, GetClassNameW, GetWindowThreadProcessId, KillTimer, SetTimer,
    WM_ACTIVATE, WM_CLOSE, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
};
#[cfg(target_pointer_width = "32")]
use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowLongW, GWL_WNDPROC};

/// Window class of the game window (from the decompiled client).
pub const GAME_WINDOW_CLASS: &str = "AikaClient Window";

/// Pointer-width aware `SetWindowLong`: the 32-bit client uses the W variant,
/// while 64-bit hosts (tests) need the Ptr variant to keep full pointers.
#[cfg(target_pointer_width = "32")]
unsafe fn set_wndproc(hwnd: HWND, new: isize) -> isize {
    SetWindowLongW(hwnd, GWL_WNDPROC, new as i32) as isize
}

#[cfg(target_pointer_width = "64")]
unsafe fn set_wndproc(hwnd: HWND, new: isize) -> isize {
    windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
        hwnd,
        windows_sys::Win32::UI::WindowsAndMessaging::GWLP_WNDPROC,
        new,
    )
}
struct HookState {
    bus: Option<Arc<EventBus>>,
    hwnd: HWND,
    original_proc: isize,
}

// SAFETY: the Win32 handle and the original procedure address are plain
// pointer-sized values. All access is serialized by the mutex; the bus is
// Sync. The subclass proc only reads the state briefly and never holds the
// lock while calling into the original procedure.
unsafe impl Send for HookState {}

static HOOK: Mutex<Option<HookState>> = Mutex::new(None);
static WIN_LOGGER: Mutex<Option<Logger>> = Mutex::new(None);

/// Log one UI command line (application-defined messages only).
fn log_win(message: impl AsRef<str>) {
    if let Some(logger) = WIN_LOGGER.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        logger.info("win", message);
    }
}

/// Instrumentor owning the subclass.
#[derive(Default)]
pub struct WindowInstrumentor;

impl WindowInstrumentor {
    pub fn new() -> Self {
        Self
    }
}

/// Timer id used to pump the runtime from the game's message loop.
const PUMP_TIMER_ID: usize = 0xA1;
const PUMP_TIMER_MS: u32 = 16;

/// Pump the runtime on the thread that owns the window (the game main
/// thread). Dispatch never nests: the bus ignores re-entrant pumps.
fn pump_runtime() {
    if let Some(runtime) = crate::runtime::running() {
        runtime.pump(std::time::Duration::from_millis(2));
    }
}

fn window_payload(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> EventPayload {
    EventPayload::Window {
        hwnd: hwnd as isize,
        msg,
        wparam,
        lparam,
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let (bus, original) = {
        let hook = HOOK.lock().unwrap_or_else(|e| e.into_inner());
        match hook.as_ref() {
            Some(state) => (state.bus.clone(), state.original_proc),
            None => (None, 0),
        }
    };
    if let Some(bus) = bus {
        let payload = window_payload(hwnd, msg, wparam, lparam);
        // WM_TIMER is the pump heartbeat; do not flood the message stream.
        if msg != WM_TIMER {
            // Application-defined messages carry the UI command ids in wparam
            // (WM_COMMAND and WM_USER and above); log them for the login flow.
            if msg == 0x0111 || msg >= 0x0400 {
                log_win(format!(
                    "window msg=0x{msg:04X} wparam=0x{wparam:X} lparam=0x{lparam:X}"
                ));
            }
            bus.publish(Event::new(EventId::new("window.message"), payload.clone()));
        }
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                bus.publish(Event::new(EventId::new("input.key"), payload.clone()));
                bus.publish(Event::new(EventId::new("input.key_down"), payload.clone()));
            }
            WM_KEYUP | WM_SYSKEYUP => {
                bus.publish(Event::new(EventId::new("input.key"), payload.clone()));
                bus.publish(Event::new(EventId::new("input.key_up"), payload.clone()));
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL => {
                bus.publish(Event::new(EventId::new("input.mouse"), payload.clone()));
            }
            WM_ACTIVATE => {
                bus.publish(Event::new(EventId::new("window.focus"), payload));
            }
            WM_SIZE => {
                bus.publish(Event::new(EventId::new("window.resize"), payload));
            }
            WM_CLOSE => {
                bus.publish(Event::new(EventId::new("window.close"), payload));
            }
            _ => {}
        }
        pump_runtime();
    }
    match original {
        0 => 0,
        original => {
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(original);
            CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
        }
    }
}

struct EnumContext {
    class_name: Vec<u16>,
    found: HWND,
}

unsafe extern "system" fn enum_callback(
    hwnd: HWND,
    lparam: LPARAM,
) -> windows_sys::Win32::Foundation::BOOL {
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != std::process::id() {
        return 1;
    }
    let context = &mut *(lparam as *mut EnumContext);
    let mut buffer = [0u16; 128];
    let len = GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    if len > 0 {
        let class = &buffer[..len as usize];
        if class == context.class_name.as_slice() {
            context.found = hwnd;
            return 0; // stop enumeration
        }
    }
    1
}

/// Locate the game window by class name.
pub fn find_window_by_class(class_name: &str) -> Option<HWND> {
    let mut context = EnumContext {
        class_name: class_name.encode_utf16().collect(),
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(
            Some(enum_callback),
            &mut context as *mut EnumContext as LPARAM,
        );
    }
    (!context.found.is_null()).then_some(context.found)
}

impl WindowInstrumentor {
    /// Subclass the window of a specific class (tests, alternate deployments).
    pub fn init_for_class(
        &mut self,
        context: &InstrumentationContext,
        class_name: &str,
    ) -> Result<(), ScriptError> {
        let hwnd = find_window_by_class(class_name).ok_or_else(|| {
            ScriptError::new(
                ErrorKind::Instrumentation,
                format!("window class {class_name:?} not found"),
            )
        })?;
        let mut hook = HOOK.lock().unwrap_or_else(|e| e.into_inner());
        if hook.is_some() {
            return Err(ScriptError::new(
                ErrorKind::Instrumentation,
                "window already subclassed",
            ));
        }
        let detour_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            subclass_proc;
        let detour = detour_fn as usize as isize;
        let original = unsafe { set_wndproc(hwnd, detour) };
        if original == 0 {
            let error = unsafe { windows_sys::Win32::Foundation::GetLastError() };
            return Err(ScriptError::new(
                ErrorKind::Instrumentation,
                format!("SetWindowLongPtr failed to install the subclass (error {error})"),
            ));
        }
        unsafe {
            SetTimer(hwnd, PUMP_TIMER_ID, PUMP_TIMER_MS, None);
        }
        *WIN_LOGGER.lock().unwrap_or_else(|e| e.into_inner()) = Some(context.logger.clone());
        *hook = Some(HookState {
            bus: Some(Arc::clone(&context.bus)),
            hwnd,
            original_proc: original,
        });
        Ok(())
    }
}

impl Instrumentor for WindowInstrumentor {
    fn id(&self) -> &'static str {
        "window"
    }

    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
        self.init_for_class(context, GAME_WINDOW_CLASS)
    }

    fn shutdown(&mut self) {
        let mut hook = HOOK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = hook.take() {
            unsafe {
                KillTimer(state.hwnd, PUMP_TIMER_ID);
                set_wndproc(state.hwnd, state.original_proc);
            }
        }
        *WIN_LOGGER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Whether a subclass is currently installed (used by tests and diagnostics).
pub fn is_subclassed() -> bool {
    HOOK.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Original procedure of the subclassed window, if any (diagnostics).
pub fn original_proc() -> Option<isize> {
    HOOK.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|state| state.original_proc)
}

#[allow(dead_code)]
fn _silence_unused(_: &Mutex<()>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventBus};
    use crate::logging::Logger;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_CLASS_ALREADY_EXISTS};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SendMessageW, WM_KEYDOWN,
        WM_USER, WNDCLASSW,
    };

    struct TestWindow(HWND);

    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    fn create_game_like_window(class: &str) -> TestWindow {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class_name: Vec<u16> = class.encode_utf16().chain(std::iter::once(0)).collect();
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = instance;
            wc.lpszClassName = class_name.as_ptr();
            let atom = RegisterClassW(&wc);
            if atom == 0 {
                assert_eq!(
                    GetLastError(),
                    ERROR_CLASS_ALREADY_EXISTS,
                    "RegisterClassW failed"
                );
            }
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                0,
                0,
                0,
                100,
                100,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "CreateWindowExW failed");
            TestWindow(hwnd)
        }
    }

    #[test]
    fn subclasses_and_restores_the_game_window() {
        // Unique class: never touch the real game window, even if it runs.
        let class = format!("AikaClient Window Test {}", std::process::id());
        let window = create_game_like_window(&class);
        let bus = Arc::new(EventBus::new(Default::default()));
        register_standard_events(&bus).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        for id in ["window.message", "input.key"] {
            let seen = Arc::clone(&seen);
            bus.subscribe(
                &EventId::new(id),
                crate::observer::Subscriber {
                    priority: 0,
                    once: false,
                    filter: crate::observer::Filter::All,
                    affinity: crate::event::Affinity::Main,
                    callback: crate::observer::CallbackKind::Rust(Arc::new(move |event| {
                        seen.lock().unwrap().push(event.id.to_string());
                        crate::observer::CallbackResult::Continue
                    })),
                    owner: None,
                },
            )
            .unwrap();
        }
        let context = InstrumentationContext {
            bus: Arc::clone(&bus),
            logger: Logger::default(),
        };
        let mut instrumentor = WindowInstrumentor::new();
        instrumentor
            .init_for_class(&context, &class)
            .expect("subclass installed");
        assert!(is_subclassed());

        unsafe {
            SendMessageW(window.0, WM_USER + 7, 11, 22);
            SendMessageW(window.0, WM_KEYDOWN, 0x41, 0);
        }
        bus.pump_main(std::time::Duration::from_millis(20));
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["window.message", "window.message", "input.key"]
        );

        instrumentor.shutdown();
        assert!(!is_subclassed());
        unsafe {
            SendMessageW(window.0, WM_USER + 7, 0, 0);
        }
        bus.pump_main(std::time::Duration::from_millis(20));
        assert_eq!(seen.lock().unwrap().len(), 3, "no events after restore");
    }
}
