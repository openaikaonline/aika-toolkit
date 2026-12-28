//! HTTP observation through IAT hooks on the client's `WININET` thunks.
//!
//! Hooked entries, all present in the AIKA client import table:
//! `InternetOpenUrlA` (the only place the request URL is visible without
//! hooking deeper connection APIs), `HttpSendRequestA` and `InternetReadFile`.
//! Only metadata is recorded - function, sanitized URL (`scheme://host/path`,
//! query string and fragment dropped), call result, transferred byte count,
//! thread id and, on failure, the Win32 error. Headers, cookies, tokens and
//! bodies are never copied or logged.
//!
//! Threading: the detours run on the client's network threads. They only
//! publish to the bus (never call Lua), which is drained by the runtime pump.

use super::iat::ImportHook;
use super::{InstrumentationContext, Instrumentor};
use crate::error::ScriptError;
use crate::event::{Event, EventBus, EventId, EventPayload, ThreadSource};
use std::ffi::CStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::core::PCSTR;
use windows_sys::Win32::Foundation::{GetLastError, BOOL};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

type OpenUrlFn = unsafe extern "system" fn(
    *const core::ffi::c_void,
    PCSTR,
    PCSTR,
    u32,
    u32,
    usize,
) -> *mut core::ffi::c_void;
type SendRequestFn = unsafe extern "system" fn(
    *const core::ffi::c_void,
    PCSTR,
    u32,
    *const core::ffi::c_void,
    u32,
) -> BOOL;
type ReadFileFn = unsafe extern "system" fn(
    *const core::ffi::c_void,
    *mut core::ffi::c_void,
    u32,
    *mut u32,
) -> BOOL;

static BUS: Mutex<Option<Arc<EventBus>>> = Mutex::new(None);
static ORIGINAL_OPEN_URL: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SEND_REQUEST: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_READ_FILE: AtomicUsize = AtomicUsize::new(0);
static FIRST_OPEN_URL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Keep only `scheme://host[:port]/path`: query string and fragment are
/// dropped so no token ever reaches the log.
fn sanitize_url(url: &str) -> String {
    let no_fragment = url.split('#').next().unwrap_or("");
    no_fragment.split('?').next().unwrap_or("").to_string()
}

fn publish(id: &str, message: String) {
    let Some(bus) = BUS.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    let tid = unsafe { GetCurrentThreadId() };
    bus.publish(
        Event::new(EventId::new(id), EventPayload::Text(Arc::from(message))).with_meta(
            1,
            ThreadSource::Worker(tid),
            0,
        ),
    );
}

unsafe extern "system" fn open_url_detour(
    internet: *const core::ffi::c_void,
    url: PCSTR,
    headers: PCSTR,
    headers_length: u32,
    flags: u32,
    context: usize,
) -> *mut core::ffi::c_void {
    super::log_first_invocation(&FIRST_OPEN_URL, "wininet InternetOpenUrlA");
    let original: OpenUrlFn = std::mem::transmute(ORIGINAL_OPEN_URL.load(Ordering::SeqCst));
    let result = original(internet, url, headers, headers_length, flags, context);
    let tid = GetCurrentThreadId();
    let sanitized = if url.is_null() {
        "(null)".to_string()
    } else {
        sanitize_url(&CStr::from_ptr(url as *const i8).to_string_lossy())
    };
    publish(
        "http.open_url",
        format!(
            "func=InternetOpenUrlA tid={tid} url={sanitized} result={}",
            !result.is_null()
        ),
    );
    result
}

unsafe extern "system" fn send_request_detour(
    request: *const core::ffi::c_void,
    headers: PCSTR,
    headers_length: u32,
    optional: *const core::ffi::c_void,
    optional_length: u32,
) -> BOOL {
    let original: SendRequestFn = std::mem::transmute(ORIGINAL_SEND_REQUEST.load(Ordering::SeqCst));
    let result = original(request, headers, headers_length, optional, optional_length);
    let tid = GetCurrentThreadId();
    let error = if result == 0 { GetLastError() } else { 0 };
    publish(
        "http.send_request",
        format!("func=HttpSendRequestA tid={tid} result={result} error={error}"),
    );
    result
}

unsafe extern "system" fn read_file_detour(
    file: *const core::ffi::c_void,
    buffer: *mut core::ffi::c_void,
    to_read: u32,
    read: *mut u32,
) -> BOOL {
    let original: ReadFileFn = std::mem::transmute(ORIGINAL_READ_FILE.load(Ordering::SeqCst));
    let result = original(file, buffer, to_read, read);
    let tid = GetCurrentThreadId();
    let bytes = if read.is_null() { 0 } else { *read };
    let error = if result == 0 { GetLastError() } else { 0 };
    publish(
        "http.read",
        format!("func=InternetReadFile tid={tid} result={result} bytes={bytes} error={error}"),
    );
    result
}

/// Hooks the WININET thunks of the host module.
#[derive(Default)]
pub struct WinInetInstrumentor {
    hooks: Vec<ImportHook>,
}

impl WinInetInstrumentor {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Instrumentor for WinInetInstrumentor {
    fn id(&self) -> &'static str {
        "wininet"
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
                ImportHook::install_with_original(module, "WININET.dll", function, detour, sink)
            } {
                Some(hook) => Ok(hook),
                None => Err(ScriptError::new(
                    ErrorKind::Instrumentation,
                    format!("WININET!{function} not found in the import table"),
                )),
            }
        };
        let open_url_fn: OpenUrlFn = open_url_detour;
        let send_request_fn: SendRequestFn = send_request_detour;
        let read_file_fn: ReadFileFn = read_file_detour;
        let open_url = install("InternetOpenUrlA", open_url_fn as usize, &ORIGINAL_OPEN_URL)?;
        let send_request = install(
            "HttpSendRequestA",
            send_request_fn as usize,
            &ORIGINAL_SEND_REQUEST,
        )?;
        let read_file = install(
            "InternetReadFile",
            read_file_fn as usize,
            &ORIGINAL_READ_FILE,
        )?;
        self.hooks = vec![open_url, send_request, read_file];

        context.logger.info(
            "instrumentation",
            "http observation active (InternetOpenUrlA/HttpSendRequestA/InternetReadFile)",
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
    use windows_sys::Win32::Networking::WinInet::{
        HttpSendRequestA, InternetOpenUrlA, InternetReadFile,
    };

    #[test]
    fn sanitize_url_drops_query_and_fragment() {
        assert_eq!(
            sanitize_url("http://127.0.0.1:8090/servers/serv00.asp?user=a&token=b"),
            "http://127.0.0.1:8090/servers/serv00.asp"
        );
        assert_eq!(sanitize_url("http://host/path#frag"), "http://host/path");
        assert_eq!(sanitize_url("http://host/path"), "http://host/path");
    }

    #[test]
    fn hooks_record_metadata_for_failed_calls() {
        let bus = Arc::new(EventBus::new(Default::default()));
        register_standard_events(&bus).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        for id in ["http.open_url", "http.send_request", "http.read"] {
            let sink = Arc::clone(&seen);
            bus.subscribe(
                &EventId::new(id),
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
        }
        let context = InstrumentationContext {
            bus: Arc::clone(&bus),
            logger: Logger::default(),
        };
        let mut instrumentor = WinInetInstrumentor::new();
        instrumentor
            .init(&context)
            .expect("WININET hooks installed");

        // Null handles: the detours observe the calls, the originals fail.
        unsafe {
            let url = b"http://127.0.0.1:1/x?token=secret\0";
            InternetOpenUrlA(std::ptr::null(), url.as_ptr(), std::ptr::null(), 0, 0, 0);
            HttpSendRequestA(std::ptr::null(), std::ptr::null(), 0, std::ptr::null(), 0);
            let mut buffer = [0u8; 16];
            let mut read = 0u32;
            InternetReadFile(
                std::ptr::null(),
                buffer.as_mut_ptr() as *mut core::ffi::c_void,
                buffer.len() as u32,
                &mut read,
            );
        }
        bus.pump_main(Duration::from_millis(20));

        let events = seen.lock().unwrap();
        assert_eq!(events.len(), 3, "{events:?}");
        assert!(events[0].contains("url=http://127.0.0.1:1/x"), "{events:?}");
        assert!(!events[0].contains("token"), "query string never logged");
        assert!(events[1].contains("func=HttpSendRequestA"), "{events:?}");
        assert!(events[2].contains("func=InternetReadFile"), "{events:?}");

        instrumentor.shutdown();
    }
}
