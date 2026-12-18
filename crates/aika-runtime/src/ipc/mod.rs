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
pub use protocol::{
    codes, decode_frame, encode_frame, encode_request, encode_response, ErrorPayload, Request,
    Response, KIND_REQUEST, KIND_RESPONSE, MAX_MESSAGE_BYTES, PROTOCOL_VERSION,
};
pub use service::{
    command_queue, event_to_json, handle_request, Command, CommandQueue, CommandReceiver, Op,
    COMMAND_TIMEOUT,
};
