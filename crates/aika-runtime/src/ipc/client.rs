//! Named pipe client used by the host CLI and integration tests.

use super::pipe::default_pipe_name;
use super::protocol::{decode_frame, encode_request, Request, Response, KIND_RESPONSE};
use crate::error::{ErrorKind, ScriptError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Pipes::WaitNamedPipeW;

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Blocking client connection to a runtime pipe.
pub struct PipeClient {
    handle: HANDLE,
}

impl std::fmt::Debug for PipeClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipeClient").finish()
    }
}

unsafe impl Send for PipeClient {}

impl PipeClient {
    /// Connect to `name`, retrying until `timeout` elapses.
    pub fn connect(name: &str, timeout: Duration) -> Result<Self, ScriptError> {
        let deadline = Instant::now() + timeout;
        let name_wide = to_wide(name);
        loop {
            let remaining_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            unsafe {
                WaitNamedPipeW(name_wide.as_ptr(), remaining_ms.max(1));
            }
            let handle = unsafe {
                CreateFileW(
                    name_wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                return Ok(Self { handle });
            }
            if Instant::now() >= deadline {
                return Err(ScriptError::new(
                    ErrorKind::Ipc,
                    format!(
                        "cannot connect to {name}: {}",
                        std::io::Error::last_os_error()
                    ),
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Connect to the runtime owned by `pid`.
    pub fn connect_to_pid(pid: u32, timeout: Duration) -> Result<Self, ScriptError> {
        Self::connect(&default_pipe_name(pid), timeout)
    }

    /// Send one request and read its response (message-mode pipe: one frame
    /// per read).
    pub fn request(&mut self, request: &Request) -> Result<Response, ScriptError> {
        let frame = encode_request(request)
            .map_err(|e| ScriptError::new(ErrorKind::Ipc, format!("cannot encode request: {e}")))?;
        let mut written: u32 = 0;
        let ok = unsafe {
            WriteFile(
                self.handle,
                frame.as_ptr(),
                frame.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || written as usize != frame.len() {
            return Err(ScriptError::new(
                ErrorKind::Ipc,
                format!("write failed: {}", std::io::Error::last_os_error()),
            ));
        }

        let mut buffer = vec![0u8; super::protocol::MAX_MESSAGE_BYTES];
        let mut read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || read == 0 {
            return Err(ScriptError::new(
                ErrorKind::Ipc,
                format!("read failed: {}", std::io::Error::last_os_error()),
            ));
        }
        let mut frame_buffer = buffer[..read as usize].to_vec();
        match decode_frame(&mut frame_buffer) {
            Ok(Some((KIND_RESPONSE, payload))) => serde_json::from_slice::<Response>(&payload)
                .map_err(|e| ScriptError::new(ErrorKind::Ipc, format!("invalid response: {e}"))),
            Ok(Some((kind, _))) => Err(ScriptError::new(
                ErrorKind::Ipc,
                format!("unexpected frame kind: {kind}"),
            )),
            Ok(None) => Err(ScriptError::new(
                ErrorKind::Ipc,
                "incomplete response frame",
            )),
            Err(err) => Err(ScriptError::new(
                ErrorKind::Ipc,
                format!("framing error: {err}"),
            )),
        }
    }
}

impl Drop for PipeClient {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}
