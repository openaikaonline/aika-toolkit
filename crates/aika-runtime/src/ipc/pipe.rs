//! Named pipe server (Windows). One accept thread plus one thread per
//! connection; requests are routed through the main-thread command queue.

use super::protocol::{
    codes, decode_frame, encode_response, FrameError, Request, Response, KIND_REQUEST,
};
use super::service::{handle_request, CommandQueue};
use crate::error::{ErrorKind, ScriptError};
use crate::event::EventBus;
use crate::logging::Logger;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_BROKEN_PIPE, ERROR_PIPE_CONNECTED, GENERIC_READ,
    GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};

/// Default pipe name for a process.
pub fn default_pipe_name(pid: u32) -> String {
    format!("\\\\.\\pipe\\aika-runtime-{pid}")
}

pub(crate) fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Server owning the accept loop and all connection threads.
pub struct PipeServer {
    name: String,
    stop: Arc<AtomicBool>,
    accept_thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    connections: Arc<AtomicU64>,
}

impl std::fmt::Debug for PipeServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipeServer")
            .field("name", &self.name)
            .finish()
    }
}

impl PipeServer {
    /// Start accepting connections. The server keeps running until
    /// [`Self::stop`] is called or the process exits.
    pub fn start(
        name: String,
        commands: CommandQueue,
        bus: Arc<EventBus>,
        logger: Logger,
        max_instances: u32,
    ) -> Result<Arc<Self>, ScriptError> {
        let stop = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicU64::new(0));
        let accept_name = name.clone();
        let accept_stop = Arc::clone(&stop);
        let accept_connections = Arc::clone(&connections);
        let accept_logger = logger.clone();
        let thread = std::thread::Builder::new()
            .name("aika-ipc-accept".into())
            .spawn(move || {
                accept_loop(
                    accept_name,
                    accept_stop,
                    commands,
                    bus,
                    accept_logger,
                    accept_connections,
                    max_instances,
                );
            })
            .map_err(|e| {
                ScriptError::new(ErrorKind::Ipc, format!("cannot spawn IPC thread: {e}"))
            })?;
        logger.info("ipc", format!("named pipe server listening on {name}"));
        Ok(Arc::new(Self {
            name,
            stop,
            accept_thread: Mutex::new(Some(thread)),
            connections,
        }))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn connection_count(&self) -> u64 {
        self.connections.load(Ordering::SeqCst)
    }

    /// Stop the accept loop. Open connections finish naturally.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblock ConnectNamedPipe by connecting to ourselves once.
        let name = to_wide(&self.name);
        let handle = unsafe {
            windows_sys::Win32::Storage::FileSystem::CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null_mut(),
                windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(handle) };
        }
        let thread = self
            .accept_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        if !self.stop.load(Ordering::SeqCst) {
            self.stop();
        }
    }
}

fn create_pipe_instance(name_wide: &[u16], max_instances: u32) -> HANDLE {
    unsafe {
        let mut security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 0,
        };
        let mut descriptor: *mut std::ffi::c_void = std::ptr::null_mut();
        // Restrict access to the current user (owner) only.
        let sddl = to_wide("D:P(A;;GA;;;OW)");
        let mut attributes: *mut SECURITY_ATTRIBUTES = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) != 0
        {
            security.lpSecurityDescriptor = descriptor;
            attributes = &mut security;
        }
        let handle = CreateNamedPipeW(
            name_wide.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            max_instances,
            65536,
            65536,
            0,
            attributes,
        );
        if !descriptor.is_null() {
            windows_sys::Win32::Foundation::LocalFree(descriptor);
        }
        handle
    }
}

#[allow(clippy::too_many_arguments)]
fn accept_loop(
    name: String,
    stop: Arc<AtomicBool>,
    commands: CommandQueue,
    bus: Arc<EventBus>,
    logger: Logger,
    connections: Arc<AtomicU64>,
    max_instances: u32,
) {
    let name_wide = to_wide(&name);
    while !stop.load(Ordering::SeqCst) {
        let handle = create_pipe_instance(&name_wide, max_instances);
        if handle == INVALID_HANDLE_VALUE {
            logger.error(
                "ipc",
                format!(
                    "CreateNamedPipeW failed: {}",
                    std::io::Error::last_os_error()
                ),
            );
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
        if connected == 0 {
            let error = unsafe { GetLastError() };
            if error != ERROR_PIPE_CONNECTED {
                unsafe { CloseHandle(handle) };
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                logger.warn("ipc", format!("ConnectNamedPipe failed: error {error}"));
                continue;
            }
        }
        if stop.load(Ordering::SeqCst) {
            unsafe {
                DisconnectNamedPipe(handle);
                CloseHandle(handle);
            }
            break;
        }
        connections.fetch_add(1, Ordering::SeqCst);
        let commands = commands.clone();
        let bus = Arc::clone(&bus);
        let thread_logger = logger.clone();
        let handle_raw = handle as usize;
        let spawned = std::thread::Builder::new()
            .name("aika-ipc-conn".into())
            .spawn(move || {
                connection_loop(handle_raw, commands, bus, thread_logger);
            });
        if let Err(err) = spawned {
            logger.error("ipc", format!("cannot spawn connection thread: {err}"));
            unsafe {
                DisconnectNamedPipe(handle);
                CloseHandle(handle);
            }
        }
    }
}

fn connection_loop(handle_raw: usize, commands: CommandQueue, bus: Arc<EventBus>, logger: Logger) {
    let handle: HANDLE = handle_raw as HANDLE;
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 8192];
    loop {
        let mut read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                handle,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || read == 0 {
            break;
        }
        if buffer.len() + read as usize > super::protocol::MAX_MESSAGE_BYTES + 16 {
            logger.warn("ipc", "dropping oversized request stream");
            break;
        }
        buffer.extend_from_slice(&chunk[..read as usize]);
        let mut keep_reading = true;
        while keep_reading {
            match decode_frame(&mut buffer) {
                Ok(Some((KIND_REQUEST, payload))) => {
                    let response = match serde_json::from_slice::<Request>(&payload) {
                        Ok(request) => handle_request(request, &commands, &bus),
                        Err(err) => {
                            Response::err(0, codes::BAD_REQUEST, format!("invalid request: {err}"))
                        }
                    };
                    if let Ok(frame) = encode_response(&response) {
                        write_all(handle, &frame);
                    }
                }
                Ok(Some(_)) => {
                    logger.warn("ipc", "client sent a non-request frame");
                    keep_reading = false;
                }
                Ok(None) => keep_reading = false,
                Err(FrameError::TooLarge(size)) => {
                    logger.warn("ipc", format!("dropping oversized frame ({size} bytes)"));
                    keep_reading = false;
                }
                Err(err) => {
                    logger.warn("ipc", format!("framing error: {err}"));
                    keep_reading = false;
                }
            }
        }
    }
    unsafe {
        FlushFileBuffers(handle);
        DisconnectNamedPipe(handle);
        CloseHandle(handle);
    }
}

fn write_all(handle: HANDLE, mut data: &[u8]) {
    while !data.is_empty() {
        let mut written: u32 = 0;
        let ok = unsafe {
            WriteFile(
                handle,
                data.as_ptr(),
                data.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || written == 0 {
            return;
        }
        data = &data[written as usize..];
    }
}

/// Whether the last read error was a clean client disconnect.
#[allow(dead_code)]
pub fn is_disconnect(error: u32) -> bool {
    error == ERROR_BROKEN_PIPE
}
