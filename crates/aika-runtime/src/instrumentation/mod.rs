//! Instrumentation layer: independent sources that publish client events.
//!
//! Every instrumentor is a self-contained object with `init`/`shutdown`. It
//! only talks to the `EventBus`; it knows nothing about Lua or IPC. Sources
//! depending on real-client behaviour are marked experimental until validated
//! in the shipped binary.

#[cfg(windows)]
pub mod client_tuning;
#[cfg(windows)]
pub mod iat;
pub mod lifecycle;
#[cfg(windows)]
pub mod message;
#[cfg(windows)]
pub mod network;
pub mod present;
#[cfg(windows)]
mod protect;
pub mod tick;
#[cfg(windows)]
pub mod window;
#[cfg(windows)]
pub mod wininet;

use crate::error::ScriptError;
use crate::event::EventBus;
use crate::logging::Logger;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Logger used by the detours for one-shot health messages.
static INSTRUMENTATION_LOGGER: Mutex<Option<Logger>> = Mutex::new(None);

/// Make the runtime logger available to detours (called when one starts).
pub fn set_instrumentation_logger(logger: &Logger) {
    *INSTRUMENTATION_LOGGER
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(logger.clone());
}

/// Log the first invocation of a detour, once, so the log proves the hook is
/// reached in the real client (a hook that never fires is otherwise silent).
pub fn log_first_invocation(flag: &AtomicBool, target: &str) {
    if !flag.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Some(logger) = INSTRUMENTATION_LOGGER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        logger.info(
            "instrumentation",
            format!("detour invoked for the first time: {target}"),
        );
    }
}

/// Module handle of the host process (the game when loaded in-process).
#[cfg(windows)]
pub fn host_module() -> windows_sys::Win32::Foundation::HMODULE {
    unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) }
}

/// Shared context handed to every instrumentor.
#[derive(Clone, Debug)]
pub struct InstrumentationContext {
    pub bus: Arc<EventBus>,
    pub logger: Logger,
}

/// One independent instrumentation source.
pub trait Instrumentor: Send {
    /// Stable identifier (`"lifecycle"`, `"window"`, ...).
    fn id(&self) -> &'static str;

    /// Install hooks / spawn observers. Called on the main thread.
    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError>;

    /// Remove everything `init` installed. Must be idempotent and safe to call
    /// after a partial `init`.
    fn shutdown(&mut self);
}

/// Owns the active instrumentors and stops them in reverse order.
#[derive(Default)]
pub struct InstrumentationRegistry {
    active: Vec<Box<dyn Instrumentor>>,
}

impl std::fmt::Debug for InstrumentationRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstrumentationRegistry")
            .field(
                "active",
                &self.active.iter().map(|i| i.id()).collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl InstrumentationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Initialize and keep an instrumentor. It is shut down (and discarded)
    /// when the registry is stopped or this call fails.
    pub fn start(
        &mut self,
        mut instrumentor: Box<dyn Instrumentor>,
        context: &InstrumentationContext,
    ) -> Result<String, ScriptError> {
        let id = instrumentor.id().to_string();
        match instrumentor.init(context) {
            Ok(()) => {
                set_instrumentation_logger(&context.logger);
                context
                    .logger
                    .info("instrumentation", format!("'{id}' active"));
                self.active.push(instrumentor);
                Ok(id)
            }
            Err(err) => {
                instrumentor.shutdown();
                context
                    .logger
                    .error("instrumentation", format!("'{id}' failed: {err}"));
                Err(err)
            }
        }
    }

    pub fn stop_all(&mut self) {
        while let Some(mut instrumentor) = self.active.pop() {
            instrumentor.shutdown();
        }
    }

    pub fn active_ids(&self) -> Vec<&'static str> {
        self.active.iter().map(|i| i.id()).collect()
    }
}

impl Drop for InstrumentationRegistry {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RecordingInstrumentor {
        id: &'static str,
        fail: bool,
        log: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Instrumentor for RecordingInstrumentor {
        fn id(&self) -> &'static str {
            self.id
        }
        fn init(&mut self, _context: &InstrumentationContext) -> Result<(), ScriptError> {
            if self.fail {
                return Err(ScriptError::internal("init failed"));
            }
            self.log.lock().unwrap().push(format!("init {}", self.id));
            Ok(())
        }
        fn shutdown(&mut self) {
            self.log
                .lock()
                .unwrap()
                .push(format!("shutdown {}", self.id));
        }
    }

    fn context() -> InstrumentationContext {
        InstrumentationContext {
            bus: Arc::new(EventBus::new(Default::default())),
            logger: Logger::default(),
        }
    }

    #[test]
    fn starts_and_stops_in_reverse_order() {
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut registry = InstrumentationRegistry::new();
        let ctx = context();
        for id in ["one", "two"] {
            registry
                .start(
                    Box::new(RecordingInstrumentor {
                        id,
                        fail: false,
                        log: Arc::clone(&log),
                    }),
                    &ctx,
                )
                .unwrap();
        }
        registry.stop_all();
        assert_eq!(
            *log.lock().unwrap(),
            vec!["init one", "init two", "shutdown two", "shutdown one"]
        );
    }

    #[test]
    fn failed_start_is_not_kept() {
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut registry = InstrumentationRegistry::new();
        let ctx = context();
        let err = registry
            .start(
                Box::new(RecordingInstrumentor {
                    id: "bad",
                    fail: true,
                    log: Arc::clone(&log),
                }),
                &ctx,
            )
            .unwrap_err();
        assert!(err.message.contains("init failed"));
        assert!(registry.active_ids().is_empty());
        assert_eq!(*log.lock().unwrap(), vec!["shutdown bad"]);
    }
}
