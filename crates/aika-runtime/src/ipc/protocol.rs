//! IPC protocol shared by the runtime (server) and the host (client).
//!
//! Wire format: `[u32 LE length][u8 kind][payload]` where `payload` is a UTF-8
//! JSON document. `length` covers `kind + payload`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 1;
pub const KIND_REQUEST: u8 = 0x01;
pub const KIND_RESPONSE: u8 = 0x02;
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Response {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorPayload>,
}

impl Response {
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: u64, code: &str, message: impl Into<String>) -> Self {
        Self {
            id,
            result: None,
            error: Some(ErrorPayload {
                code: code.to_string(),
                message: message.into(),
                data: Value::Null,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErrorPayload {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub data: Value,
}

/// Error codes used across the protocol.
pub mod codes {
    pub const BAD_REQUEST: &str = "BAD_REQUEST";
    pub const UNKNOWN_METHOD: &str = "UNKNOWN_METHOD";
    pub const UNKNOWN_MODULE: &str = "UNKNOWN_MODULE";
    pub const PARAM_INVALID: &str = "PARAM_INVALID";
    pub const PARAM_TOO_LARGE: &str = "PARAM_TOO_LARGE";
    pub const LIMIT: &str = "LIMIT";
    pub const INTERNAL: &str = "INTERNAL";
    pub const SHUTTING_DOWN: &str = "SHUTTING_DOWN";
    pub const PROTOCOL_MISMATCH: &str = "PROTOCOL_MISMATCH";
    pub const TIMEOUT: &str = "TIMEOUT";
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// Declared size exceeds the configured maximum.
    TooLarge(usize),
    /// Not enough bytes yet; the decoder needs more input.
    Incomplete,
    /// `kind` byte is not a known message kind.
    UnknownKind(u8),
    /// Malformed payload for the declared kind.
    Malformed(String),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::TooLarge(size) => write!(f, "frame too large: {size} bytes"),
            FrameError::Incomplete => write!(f, "incomplete frame"),
            FrameError::UnknownKind(kind) => write!(f, "unknown frame kind: {kind}"),
            FrameError::Malformed(message) => write!(f, "malformed frame: {message}"),
        }
    }
}

/// Encode one message into a length-prefixed frame.
pub fn encode_frame(kind: u8, payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    let total = payload.len() + 1;
    if total > MAX_MESSAGE_BYTES {
        return Err(FrameError::TooLarge(total));
    }
    let mut frame = Vec::with_capacity(total + 4);
    frame.extend_from_slice(&(total as u32).to_le_bytes());
    frame.push(kind);
    frame.extend_from_slice(payload);
    Ok(frame)
}

/// Try to decode one frame from `buffer`, consuming its bytes when complete.
pub fn decode_frame(buffer: &mut Vec<u8>) -> Result<Option<(u8, Vec<u8>)>, FrameError> {
    if buffer.len() < 4 {
        return Ok(None);
    }
    let length = u32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
    if length == 0 || length > MAX_MESSAGE_BYTES {
        return Err(FrameError::TooLarge(length));
    }
    if buffer.len() < 4 + length {
        return Ok(None);
    }
    let kind = buffer[4];
    if kind != KIND_REQUEST && kind != KIND_RESPONSE {
        return Err(FrameError::UnknownKind(kind));
    }
    let payload = buffer[5..4 + length].to_vec();
    buffer.drain(..4 + length);
    Ok(Some((kind, payload)))
}

/// Encode a request as a complete frame.
pub fn encode_request(request: &Request) -> Result<Vec<u8>, FrameError> {
    let payload = serde_json::to_vec(request).map_err(|e| FrameError::Malformed(e.to_string()))?;
    encode_frame(KIND_REQUEST, &payload)
}

/// Encode a response as a complete frame.
pub fn encode_response(response: &Response) -> Result<Vec<u8>, FrameError> {
    let payload = serde_json::to_vec(response).map_err(|e| FrameError::Malformed(e.to_string()))?;
    encode_frame(KIND_RESPONSE, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_roundtrip() {
        let request = Request {
            id: 7,
            method: "runtime.status".into(),
            params: serde_json::json!({"detail": true}),
        };
        let frame = encode_request(&request).unwrap();
        let mut buffer = frame;
        let (kind, payload) = decode_frame(&mut buffer).unwrap().unwrap();
        assert_eq!(kind, KIND_REQUEST);
        assert!(buffer.is_empty());
        let decoded: Request = serde_json::from_slice(&payload).unwrap();
        assert_eq!(decoded, request);
    }

    #[test]
    fn response_roundtrip() {
        let response = Response::ok(3, serde_json::json!({"state": "running"}));
        let frame = encode_response(&response).unwrap();
        let mut buffer = frame;
        let (kind, payload) = decode_frame(&mut buffer).unwrap().unwrap();
        assert_eq!(kind, KIND_RESPONSE);
        let decoded: Response = serde_json::from_slice(&payload).unwrap();
        assert_eq!(decoded, response);
    }

    #[test]
    fn decoder_handles_partial_input() {
        let frame = encode_request(&Request {
            id: 1,
            method: "a.b".into(),
            params: Value::Null,
        })
        .unwrap();
        let mut buffer = frame[..3].to_vec();
        assert_eq!(decode_frame(&mut buffer).unwrap(), None);
        buffer.extend_from_slice(&frame[3..10]);
        assert_eq!(decode_frame(&mut buffer).unwrap(), None);
        buffer.extend_from_slice(&frame[10..]);
        assert!(decode_frame(&mut buffer).unwrap().is_some());
    }

    #[test]
    fn decoder_rejects_oversized_frames() {
        let mut buffer = ((MAX_MESSAGE_BYTES + 1) as u32).to_le_bytes().to_vec();
        buffer.push(KIND_REQUEST);
        assert!(matches!(
            decode_frame(&mut buffer),
            Err(FrameError::TooLarge(_))
        ));
    }

    #[test]
    fn decoder_rejects_unknown_kind() {
        let mut frame = encode_frame(KIND_REQUEST, b"{}").unwrap();
        frame[4] = 0x7F;
        let mut buffer = frame;
        assert!(matches!(
            decode_frame(&mut buffer),
            Err(FrameError::UnknownKind(0x7F))
        ));
    }

    #[test]
    fn encoder_rejects_oversized_payloads() {
        let payload = vec![0u8; MAX_MESSAGE_BYTES];
        assert!(matches!(
            encode_frame(KIND_REQUEST, &payload),
            Err(FrameError::TooLarge(_))
        ));
    }
}
