//! IPC between the in-process runtime and external developer tools.

#[cfg(windows)]
pub mod client;
#[cfg(windows)]
pub mod pipe;
pub mod protocol;
mod service;

#[cfg(windows)]
pub use client::PipeClient;
#[cfg(windows)]
pub use pipe::{default_pipe_name, PipeServer};

#[cfg(not(windows))]
mod stub {
    use super::protocol::{Request, Response};
    use super::service::CommandQueue;
    use crate::error::{ErrorKind, ScriptError};
    use crate::event::EventBus;
    use crate::logging::Logger;
    use std::sync::Arc;
    use std::time::Duration;

    pub fn default_pipe_name(pid: u32) -> String {
        format!("\\\\.\\pipe\\aika-runtime-{pid}")
    }

    #[derive(Debug)]
    pub struct PipeServer {
        name: String,
    }

    impl PipeServer {
        pub fn start(
            _name: String,
            _commands: CommandQueue,
            _bus: Arc<EventBus>,
            _logger: Logger,
            _max_instances: u32,
        ) -> Result<Arc<Self>, ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Ipc,
                "named pipe IPC is only supported on Windows",
            ))
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub fn connection_count(&self) -> u64 {
            0
        }

        pub fn stop(&self) {}
    }

    #[derive(Debug)]
    pub struct PipeClient;

    impl PipeClient {
        pub fn connect(_name: &str, _timeout: Duration) -> Result<Self, ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Ipc,
                "named pipe IPC is only supported on Windows",
            ))
        }

        pub fn connect_to_pid(_pid: u32, _timeout: Duration) -> Result<Self, ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Ipc,
                "named pipe IPC is only supported on Windows",
            ))
        }

        pub fn request(&mut self, _request: &Request) -> Result<Response, ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Ipc,
                "named pipe IPC is only supported on Windows",
            ))
        }
    }
}

pub use protocol::{
    codes, decode_frame, encode_frame, encode_request, encode_response, ErrorPayload, Request,
    Response, KIND_REQUEST, KIND_RESPONSE, MAX_MESSAGE_BYTES, PROTOCOL_VERSION,
};
pub use service::{
    command_queue, event_to_json, handle_request, Command, CommandQueue, CommandReceiver, Op,
    COMMAND_TIMEOUT,
};
#[cfg(not(windows))]
pub use stub::{default_pipe_name, PipeClient, PipeServer};
