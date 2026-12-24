//! AIKA Runtime - in-process extensibility runtime for the AIKA Online client.
//!
//! The runtime is loaded into the 32-bit game process by the conventional
//! `dinput8.dll` proxy (`aika-runtime-proxy`) and boots lazily, outside the
//! Windows loader lock. It hosts an event bus, an observer registry, a
//! sandboxed Lua 5.4 script host and a local IPC server for developer tools.
//!
//! Layers never reach across each other: the event bus knows nothing about
//! Lua, instrumentation only publishes events, and the IPC layer only sees
//! serialized snapshots.

pub mod bootstrap;
pub mod config;
pub mod error;
pub mod event;
pub mod ffi;
pub mod instrumentation;
pub mod ipc;
pub mod logging;
pub mod lua;
pub mod modules;
pub mod net;
pub mod observer;
pub mod platform;
pub mod runtime;
pub mod session;
pub mod state;

pub use bootstrap::RuntimeHandle;
pub use config::RuntimeConfig;
pub use error::{ErrorKind, ScriptError};
pub use logging::{Level, LogEntry, Logger};
pub use state::{RuntimeState, StateCell};

/// Runtime crate version (semver of this build).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Major part of the scripting API version exposed to Lua modules.
pub const API_VERSION_MAJOR: u16 = 0;
/// Minor part of the scripting API version exposed to Lua modules.
pub const API_VERSION_MINOR: u16 = 1;
