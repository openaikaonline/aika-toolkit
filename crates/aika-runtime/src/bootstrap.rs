//! Bootstrap, handle and shutdown orchestration.
//!
//! Initialization is deliberately lazy: nothing here runs inside `DllMain`.
//! The proxy DLL calls [`init_singleton`] on its first exported call, which is
//! outside the Windows loader lock.

use crate::config::RuntimeConfig;
use crate::error::ScriptError;
use crate::logging::{Level, Logger};
use crate::state::{RuntimeState, StateCell};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Handle owning every long-lived runtime subsystem initialized so far.
#[derive(Debug)]
pub struct RuntimeHandle {
    pub config: RuntimeConfig,
    pub logger: Logger,
    pub state: Arc<StateCell>,
    pub base_dir: PathBuf,
    pub started_at: Instant,
    pub version: &'static str,
}

impl RuntimeHandle {
    pub fn state(&self) -> RuntimeState {
        self.state.get()
    }

    pub fn data_dir(&self) -> PathBuf {
        let dir = Path::new(&self.base_dir).join(&self.config.runtime.data_dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    pub fn logs_dir(&self) -> PathBuf {
        let dir = self.data_dir().join("logs");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// Construct a standalone handle (used by tests and embedders). The
    /// singleton path used inside the game goes through [`init_singleton`].
    pub fn new(base_dir: PathBuf, config: RuntimeConfig) -> Result<Self, ScriptError> {
        config.validate()?;
        let state = Arc::new(StateCell::new());
        state.set(RuntimeState::Bootstrapping);
        let logger = Logger::new(
            Level::parse(&config.logging.level),
            config.logging.ring_capacity.max(16),
        );
        let mut handle = RuntimeHandle {
            config,
            logger,
            state,
            base_dir,
            started_at: Instant::now(),
            version: crate::VERSION,
        };
        handle.attach_default_log_file();
        handle.state.set(RuntimeState::Running);
        handle
            .logger
            .info("runtime", format!("AIKA Runtime {} ready", handle.version));
        Ok(handle)
    }

    fn attach_default_log_file(&mut self) {
        let path = self.logs_dir().join("aika-runtime.log");
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(file) => {
                self.logger.attach_file(file);
                self.logger
                    .debug("runtime", format!("log file at {}", path.display()));
            }
            Err(err) => self.logger.warn(
                "runtime",
                format!("cannot open log file {}: {err}", path.display()),
            ),
        }
    }

    /// Move to a degraded state while keeping the host process alive.
    pub fn degrade(&self, reason: impl Into<String>) {
        let reason = reason.into();
        self.logger.error("runtime", format!("degraded: {reason}"));
        self.state.set(RuntimeState::Degraded(reason));
    }
}

static SINGLETON: OnceLock<Arc<RuntimeHandle>> = OnceLock::new();
static SHUTDOWN_REQUESTED: Mutex<bool> = Mutex::new(false);

/// Initialize the process-wide runtime once. Subsequent calls return the
/// existing handle. Runs on the calling thread, never inside `DllMain`.
pub fn init_singleton(
    base_dir: PathBuf,
    config: RuntimeConfig,
) -> Result<Arc<RuntimeHandle>, ScriptError> {
    if let Some(existing) = SINGLETON.get() {
        return Ok(Arc::clone(existing));
    }
    let handle = Arc::new(RuntimeHandle::new(base_dir, config)?);
    match SINGLETON.set(Arc::clone(&handle)) {
        Ok(()) => Ok(handle),
        // Lost a race: return the winner so every caller shares one handle.
        Err(_) => Ok(Arc::clone(
            SINGLETON.get().expect("singleton set by winner"),
        )),
    }
}

/// Access the process-wide handle if it was initialized.
pub fn running() -> Option<Arc<RuntimeHandle>> {
    SINGLETON.get().cloned()
}

/// Request a controlled shutdown. Returns `true` only for the first request.
pub fn request_shutdown() -> bool {
    let Some(handle) = SINGLETON.get() else {
        return false;
    };
    let mut flag = SHUTDOWN_REQUESTED.lock().unwrap_or_else(|e| e.into_inner());
    if *flag {
        return false;
    }
    *flag = true;
    handle.state.set(RuntimeState::ShuttingDown);
    handle.logger.info("runtime", "shutdown requested");
    true
}

pub fn shutdown_requested() -> bool {
    *SHUTDOWN_REQUESTED.lock().unwrap_or_else(|e| e.into_inner())
}
