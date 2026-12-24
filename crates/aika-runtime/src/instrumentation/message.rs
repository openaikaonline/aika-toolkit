//! UI message-queue observation through IAT hooks on the client's `USER32`
//! thunks.
//!
//! The AIKA client imports the ANSI variants (`PeekMessageA`, `GetMessageA`,
//! `DispatchMessageA` - confirmed in its import table), so those are the hooked
//! entries. Detours forward every call unchanged and publish `ui.message` only
//! for mouse button/wheel messages; keyboard traffic is deliberately never
//! recorded. Each event carries the message id, window handle, parameters and
//! the original call's result. The bus adds the sequence number and timestamp,
//! and the event source is the UI thread id, which correlates the message with
//! the network/http events captured on the same thread.
//!
//! Threading: the detours run on the UI thread. They only publish to the bus
//! (never call Lua), which is drained on the main thread by the runtime pump.

use super::iat::ImportHook;
use super::{InstrumentationContext, Instrumentor};
use crate::error::ScriptError;
use crate::event::{Event, EventBus, EventId, EventPayload, ThreadSource};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{BOOL, HWND, LRESULT};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MSG, PEEK_MESSAGE_REMOVE_TYPE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

type PeekFn = unsafe extern "system" fn(*mut MSG, HWND, u32, u32, PEEK_MESSAGE_REMOVE_TYPE) -> BOOL;
type GetFn = unsafe extern "system" fn(*mut MSG, HWND, u32, u32) -> BOOL;
type DispatchFn = unsafe extern "system" fn(*const MSG) -> LRESULT;

static BUS: Mutex<Option<Arc<EventBus>>> = Mutex::new(None);
static ORIGINAL_PEEK: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_GET: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_DISPATCH: AtomicUsize = AtomicUsize::new(0);
static FIRST_PEEK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Mouse messages recorded from the queue. Keyboard messages are never
/// published, by design.
fn is_mouse_message(msg: u32) -> bool {
    matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_MBUTTONDOWN
            | WM_MBUTTONUP
            | WM_MOUSEWHEEL
    )
}

/// Publish one `ui.message` event for a retrieved/dispatched mouse message.
/// Shared by the detours and the unit tests.
fn observe(func: &'static str, msg: &MSG, result: isize) {
    if !is_mouse_message(msg.message) {
        return;
    }
    let Some(bus) = BUS.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    let tid = unsafe { GetCurrentThreadId() };
    let text = format!(
        "func={func} tid={tid} hwnd=0x{:X} msg=0x{:04X} wparam=0x{:X} lparam=0x{:X} result={result}",
        msg.hwnd as usize, msg.message, msg.wParam, msg.lParam
    );
    bus.publish(
        Event::new(
            EventId::new("ui.message"),
            EventPayload::Text(Arc::from(text)),
        )
        .with_meta(1, ThreadSource::Worker(tid), 0),
    );
}

unsafe extern "system" fn peek_detour(
    msg: *mut MSG,
    hwnd: HWND,
    filter_min: u32,
    filter_max: u32,
    remove: PEEK_MESSAGE_REMOVE_TYPE,
) -> BOOL {
    super::log_first_invocation(&FIRST_PEEK, "user32 PeekMessageA");
    let original: PeekFn = std::mem::transmute(ORIGINAL_PEEK.load(Ordering::SeqCst));
    let result = original(msg, hwnd, filter_min, filter_max, remove);
    if result != 0 && !msg.is_null() {
        observe("PeekMessageA", &*msg, result as isize);
    }
    result
}

unsafe extern "system" fn get_detour(
    msg: *mut MSG,
    hwnd: HWND,
    filter_min: u32,
    filter_max: u32,
) -> BOOL {
    let original: GetFn = std::mem::transmute(ORIGINAL_GET.load(Ordering::SeqCst));
    let result = original(msg, hwnd, filter_min, filter_max);
    if result != 0 && !msg.is_null() {
        observe("GetMessageA", &*msg, result as isize);
    }
    result
}

unsafe extern "system" fn dispatch_detour(msg: *const MSG) -> LRESULT {
    let original: DispatchFn = std::mem::transmute(ORIGINAL_DISPATCH.load(Ordering::SeqCst));
    if msg.is_null() {
        return original(msg);
    }
    let snapshot = *msg;
    let result = original(msg);
    observe("DispatchMessageA", &snapshot, result);
    result
}

/// Hooks the USER32 message-queue thunks of the host module.
#[derive(Default)]
pub struct MessageInstrumentor {
    hooks: Vec<ImportHook>,
}

impl MessageInstrumentor {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Instrumentor for MessageInstrumentor {
    fn id(&self) -> &'static str {
        "message"
    }

    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
        use crate::error::ErrorKind;

        let module = crate::instrumentation::host_module();
        *BUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&context.bus));

        let install = |function: &str,
                       detour: usize,
                       sink: &AtomicUsize|
         -> Result<ImportHook, ScriptError> {
            match unsafe {
                ImportHook::install_with_original(module, "USER32.dll", function, detour, sink)
            } {
                Some(hook) => Ok(hook),
                None => Err(ScriptError::new(
                    ErrorKind::Instrumentation,
                    format!("USER32!{function} not found in the import table"),
                )),
            }
        };
        let peek_fn: PeekFn = peek_detour;
        let get_fn: GetFn = get_detour;
        let dispatch_fn: DispatchFn = dispatch_detour;
        let peek = install("PeekMessageA", peek_fn as usize, &ORIGINAL_PEEK)?;
        let get = install("GetMessageA", get_fn as usize, &ORIGINAL_GET)?;
        let dispatch = install("DispatchMessageA", dispatch_fn as usize, &ORIGINAL_DISPATCH)?;
        self.hooks = vec![peek, get, dispatch];

        context.logger.info(
            "instrumentation",
            "ui message observation active (PeekMessageA/GetMessageA/DispatchMessageA)",
        );
        Ok(())
    }

    fn shutdown(&mut self) {
        self.hooks.clear(); // ImportHook restores each IAT slot on drop
        *BUS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventBus};
    use crate::logging::Logger;
    use std::time::Duration;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageA, GetMessageA,
        PeekMessageA, PostMessageW, RegisterClassW, PM_REMOVE, WM_KEYDOWN, WM_USER, WNDCLASSW,
    };

    struct TestWindow(HWND);

    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    fn create_test_window(class: &str) -> TestWindow {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class_name: Vec<u16> = class.encode_utf16().chain(std::iter::once(0)).collect();
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = instance;
            wc.lpszClassName = class_name.as_ptr();
            assert_ne!(RegisterClassW(&wc), 0, "RegisterClassW failed");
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
    fn records_mouse_messages_and_ignores_keyboard() {
        // Unique class: never touch the real game window.
        let class = format!("AikaClient Message Test {}", std::process::id());
        let window = create_test_window(&class);
        let bus = Arc::new(EventBus::new(Default::default()));
        register_standard_events(&bus).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        bus.subscribe(
            &EventId::new("ui.message"),
            crate::observer::Subscriber {
                priority: 0,
                once: false,
                filter: crate::observer::Filter::All,
                affinity: crate::event::Affinity::Main,
                callback: crate::observer::CallbackKind::Rust(Arc::new(move |event| {
                    if let EventPayload::Text(text) = &event.payload {
                        sink.lock().unwrap().push(text.to_string());
                    }
                    crate::observer::CallbackResult::Continue
                })),
                owner: None,
            },
        )
        .unwrap();
        let context = InstrumentationContext {
            bus: Arc::clone(&bus),
            logger: Logger::default(),
        };
        let mut instrumentor = MessageInstrumentor::new();
        instrumentor.init(&context).expect("USER32 hooks installed");

        unsafe {
            PostMessageW(window.0, WM_LBUTTONDOWN, 1, 0x2000);
            let mut msg: MSG = std::mem::zeroed();
            // Filter by message: the window also queues setup messages.
            assert_ne!(
                PeekMessageA(
                    &mut msg,
                    window.0,
                    WM_LBUTTONDOWN,
                    WM_LBUTTONDOWN,
                    PM_REMOVE
                ),
                0
            );
            DispatchMessageA(&msg);

            PostMessageW(window.0, WM_USER + 9, 0, 0);
            // GetMessageA is exercised (with a pending message, so it does not
            // block) to keep its import in the test executable's IAT.
            assert_ne!(GetMessageA(&mut msg, window.0, 0, 0), 0);

            PostMessageW(window.0, WM_KEYDOWN, 0x41, 0);
            assert_ne!(
                PeekMessageA(&mut msg, window.0, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE),
                0
            );
            DispatchMessageA(&msg);
        }
        bus.pump_main(Duration::from_millis(20));

        let events = seen.lock().unwrap();
        assert_eq!(
            events.len(),
            2,
            "queue+dispatch of the click only, keyboard filtered: {events:?}"
        );
        assert!(
            events.iter().all(|e| e.contains("msg=0x0201")),
            "{events:?}"
        );
        assert!(events[0].contains("func=PeekMessageA"), "{events:?}");
        assert!(events[1].contains("func=DispatchMessageA"), "{events:?}");

        instrumentor.shutdown();
    }
}
