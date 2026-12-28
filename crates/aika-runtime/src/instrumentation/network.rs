//! Winsock observation through IAT hooks on the client's `WSOCK32` thunks.
//!
//! Only the evidence-backed ordinals are hooked (`recv`, `send`, `connect`,
//! `closesocket` - see `net::ordinals`). Detours forward every call unchanged
//! and publish observations; they never modify buffers or return values.
//!
//! Threading: the detours run on the client's network threads. They only copy
//! bytes and publish to the bus (never call Lua), which is drained on the main
//! thread by the runtime pump.

use super::iat::ImportHook;
use super::{InstrumentationContext, Instrumentor};
use crate::error::ScriptError;
use crate::event::{Direction, Event, EventBus, EventId, EventPayload, ThreadSource};
use crate::logging::Logger;
use crate::net::ordinals;
use crate::net::protocol::KeyTable;
use crate::net::stream::PacketStreamDecoder;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Maximum bytes attached to an event payload.
const MAX_EVENT_BYTES: usize = 4096;

type RecvFn = unsafe extern "system" fn(usize, *mut u8, i32, i32) -> i32;
type SendFn = unsafe extern "system" fn(usize, *const u8, i32, i32) -> i32;
type ConnectFn = unsafe extern "system" fn(usize, *const u8, i32) -> i32;
type CloseFn = unsafe extern "system" fn(usize) -> i32;

struct Decoders {
    recv: PacketStreamDecoder,
    send: PacketStreamDecoder,
}

static BUS: Mutex<Option<Arc<EventBus>>> = Mutex::new(None);
static DECODERS: Mutex<Option<Decoders>> = Mutex::new(None);
static NET_LOGGER: Mutex<Option<Logger>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ORIGINAL_RECV: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SEND: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CONNECT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CLOSE: AtomicUsize = AtomicUsize::new(0);
static FIRST_CONNECT: AtomicBool = AtomicBool::new(true);

/// Hex dump capped at `limit` bytes, with the total size when truncated.
fn hex(bytes: &[u8], limit: usize) -> String {
    use std::fmt::Write as _;
    let shown = bytes.len().min(limit);
    let mut out = String::with_capacity(shown * 3 + 24);
    for (i, b) in bytes[..shown].iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{b:02X}");
    }
    if bytes.len() > shown {
        let _ = write!(out, " ... ({} bytes)", bytes.len());
    }
    out
}

/// Log one connection/issue line; safe from the network threads.
fn log_net(message: impl AsRef<str>) {
    if let Some(logger) = NET_LOGGER.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        logger.info("net", message);
    }
}

/// Log raw traffic at debug level only so default INFO logs never record raw
/// session/credential bytes.
fn log_net_debug(message: impl AsRef<str>) {
    if let Some(logger) = NET_LOGGER.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        logger.debug("net", message);
    }
}

fn publish(bus: &EventBus, id: &str, payload: EventPayload) {
    // The detours run on the client's network threads: stamping the thread id
    // lets the logs correlate a socket event with the UI message that caused
    // it (both carry the same source id).
    let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    bus.publish(Event::new(EventId::new(id), payload).with_meta(1, ThreadSource::Worker(tid), 0));
}

/// Decode a chunk of stream bytes and publish one event per packet.
/// Shared by the detours and the unit tests.
fn observe(direction: Direction, chunk: &[u8]) {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let Some(bus) = BUS.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    let mut guard = DECODERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(decoders) = guard.as_mut() else {
        return;
    };
    let decoder = match direction {
        Direction::Recv => &mut decoders.recv,
        Direction::Send => &mut decoders.send,
    };
    log_net_debug(format!(
        "tcp {direction:?} {} bytes: {}",
        chunk.len(),
        hex(chunk, 64)
    ));
    let (packets, issues) = decoder.feed(chunk);
    for issue in issues {
        log_net(format!("tcp {direction:?} issue: {issue:?}"));
        publish(
            &bus,
            "net.protocol_issue",
            EventPayload::Text(Arc::from(format!("{issue:?}"))),
        );
    }
    for packet in packets {
        log_net_debug(format!(
            "tcp {direction:?} opcode=0x{:04X} payload: {}",
            packet.opcode,
            hex(&packet.payload, 64)
        ));
        let data: Arc<[u8]> = if packet.payload.len() > MAX_EVENT_BYTES {
            Arc::from(&packet.payload[..MAX_EVENT_BYTES])
        } else {
            Arc::from(packet.payload.as_slice())
        };
        let id = match direction {
            Direction::Recv => "net.recv",
            Direction::Send => "net.send",
        };
        publish(
            &bus,
            id,
            EventPayload::Net {
                direction,
                opcode: packet.opcode,
                data,
            },
        );
    }
}

unsafe extern "system" fn recv_detour(socket: usize, buffer: *mut u8, len: i32, flags: i32) -> i32 {
    let original: RecvFn = std::mem::transmute(ORIGINAL_RECV.load(Ordering::SeqCst));
    let result = original(socket, buffer, len, flags);
    if result > 0 && !buffer.is_null() {
        observe(
            Direction::Recv,
            std::slice::from_raw_parts(buffer, result as usize),
        );
    }
    result
}

unsafe extern "system" fn send_detour(
    socket: usize,
    buffer: *const u8,
    len: i32,
    flags: i32,
) -> i32 {
    let original: SendFn = std::mem::transmute(ORIGINAL_SEND.load(Ordering::SeqCst));
    let result = original(socket, buffer, len, flags);
    if result > 0 && !buffer.is_null() {
        observe(
            Direction::Send,
            std::slice::from_raw_parts(buffer, result as usize),
        );
    }
    result
}

/// Render a `sockaddr_in` as `a.b.c.d:port` (AF_INET only).
fn sockaddr_text(name: *const u8, namelen: i32) -> String {
    if name.is_null() || namelen < 8 {
        return "?".to_string();
    }
    let raw = unsafe { std::slice::from_raw_parts(name, namelen as usize) };
    let family = u16::from_le_bytes([raw[0], raw[1]]);
    if family != 2 {
        return format!("family={family}");
    }
    let port = u16::from_be_bytes([raw[2], raw[3]]);
    format!("{}.{}.{}.{}:{port}", raw[4], raw[5], raw[6], raw[7])
}

unsafe extern "system" fn connect_detour(socket: usize, name: *const u8, namelen: i32) -> i32 {
    super::log_first_invocation(&FIRST_CONNECT, "wsock32 connect");
    let target = sockaddr_text(name, namelen);
    let original: ConnectFn = std::mem::transmute(ORIGINAL_CONNECT.load(Ordering::SeqCst));
    let result = original(socket, name, namelen);
    log_net(format!("connect -> {target} result={result}"));
    if result == 0 {
        if let Some(bus) = BUS.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            publish(&bus, "net.connect", EventPayload::Empty);
        }
    }
    result
}

unsafe extern "system" fn close_detour(socket: usize) -> i32 {
    let original: CloseFn = std::mem::transmute(ORIGINAL_CLOSE.load(Ordering::SeqCst));
    let result = original(socket);
    if let Some(bus) = BUS.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        publish(&bus, "net.close", EventPayload::Empty);
    }
    result
}

/// Hooks the WSOCK32 thunks of the host module.
#[derive(Default)]
pub struct NetworkInstrumentor {
    hooks: Vec<ImportHook>,
    keys: KeyTable,
}

impl NetworkInstrumentor {
    pub fn new(keys: KeyTable) -> Self {
        Self {
            hooks: Vec::new(),
            keys,
        }
    }
}

impl Instrumentor for NetworkInstrumentor {
    fn id(&self) -> &'static str {
        "network"
    }

    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
        use crate::error::ErrorKind;

        let module = crate::instrumentation::host_module();
        *BUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&context.bus));
        *NET_LOGGER.lock().unwrap_or_else(|e| e.into_inner()) = Some(context.logger.clone());
        *DECODERS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Decoders {
            // The client prefixes its send stream with the magic and marks its
            // receive parser as "magic already seen", so the server stream has
            // no magic.
            recv: PacketStreamDecoder::new_without_magic(self.keys.clone()),
            send: PacketStreamDecoder::new(self.keys.clone()),
        });
        ACTIVE.store(true, Ordering::SeqCst);

        let install =
            |ordinal: u16, detour: usize, sink: &AtomicUsize| -> Result<ImportHook, ScriptError> {
                match unsafe {
                    ImportHook::install_ordinal_with_original(
                        module,
                        "WSOCK32.dll",
                        ordinal,
                        detour,
                        sink,
                    )
                } {
                    Some(hook) => Ok(hook),
                    None => Err(ScriptError::new(
                        ErrorKind::Instrumentation,
                        format!("WSOCK32 ordinal {ordinal} not found in the import table"),
                    )),
                }
            };
        let recv_fn: RecvFn = recv_detour;
        let send_fn: SendFn = send_detour;
        let connect_fn: ConnectFn = connect_detour;
        let close_fn: CloseFn = close_detour;
        let recv = install(ordinals::RECV, recv_fn as usize, &ORIGINAL_RECV)?;
        let send = install(ordinals::SEND, send_fn as usize, &ORIGINAL_SEND)?;
        let connect = install(ordinals::CONNECT, connect_fn as usize, &ORIGINAL_CONNECT)?;
        let close = install(ordinals::CLOSESOCKET, close_fn as usize, &ORIGINAL_CLOSE)?;

        // Sanity: the patched slot must have contained the real wsock32 export.
        // A mismatch means the IAT the client actually calls is not the one we
        // patched (packer-rewritten table), and every detour would be dead.
        {
            use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
            let wsock = unsafe { GetModuleHandleA(c"wsock32.dll".as_ptr() as *const u8) };
            for (hook, ordinal) in [
                (&recv, ordinals::RECV),
                (&send, ordinals::SEND),
                (&connect, ordinals::CONNECT),
                (&close, ordinals::CLOSESOCKET),
            ] {
                let real = if wsock.is_null() {
                    0
                } else {
                    unsafe {
                        GetProcAddress(wsock, ordinal as usize as *const u8)
                            .map_or(0, |f| f as usize)
                    }
                };
                let state = if hook.original() == real {
                    "iat-ok"
                } else {
                    "iat-MISMATCH"
                };
                context.logger.info(
                    "instrumentation",
                    format!(
                        "wsock32 ordinal {ordinal}: {state} original=0x{:X} real=0x{real:X} slot_now=0x{:X}",
                        hook.original(),
                        hook.slot_value()
                    ),
                );
            }
        }
        self.hooks = vec![recv, send, connect, close];

        context.logger.info(
            "instrumentation",
            "winsock observation active (recv/send/connect/close)",
        );
        Ok(())
    }

    fn shutdown(&mut self) {
        ACTIVE.store(false, Ordering::SeqCst);
        self.hooks.clear(); // ImportHook restores each IAT slot on drop
        *DECODERS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *BUS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *NET_LOGGER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventClass, EventMeta, Stability};
    use crate::net::stream::build_stream;

    #[test]
    fn decodes_observed_chunks_into_events() {
        let bus = Arc::new(EventBus::new(Default::default()));
        register_standard_events(&bus).unwrap();
        bus.register_event(EventMeta::new(
            "net.protocol_issue",
            EventClass::Reliable,
            Stability::Internal,
            "protocol issue",
        ))
        .unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        for id in ["net.recv", "net.send"] {
            let seen = Arc::clone(&seen);
            bus.subscribe(
                &EventId::new(id),
                crate::observer::Subscriber {
                    priority: 0,
                    once: false,
                    filter: crate::observer::Filter::All,
                    affinity: crate::event::Affinity::Main,
                    callback: crate::observer::CallbackKind::Rust(Arc::new(move |event| {
                        if let EventPayload::Net { opcode, .. } = &event.payload {
                            seen.lock().unwrap().push((event.id.to_string(), *opcode));
                        }
                        crate::observer::CallbackResult::Continue
                    })),
                    owner: None,
                },
            )
            .unwrap();
        }

        let keys = KeyTable::from_bytes(std::array::from_fn(|i| {
            (i.wrapping_mul(37).wrapping_add(13)) as u8
        }));
        *BUS.lock().unwrap() = Some(Arc::clone(&bus));
        *DECODERS.lock().unwrap() = Some(Decoders {
            recv: PacketStreamDecoder::new(keys.clone()),
            send: PacketStreamDecoder::new_without_magic(keys.clone()),
        });
        ACTIVE.store(true, Ordering::SeqCst);

        let recv_stream = build_stream(
            &[(1, 0x0301, &[1, 2, 3, 4]), (2, 0x0410, &[9; 8])],
            5,
            &keys,
        );
        for chunk in recv_stream.chunks(5) {
            observe(Direction::Recv, chunk);
        }
        let send_stream = build_stream(&[(9, 0x0BB8, &[7; 4])], 6, &keys);
        // The send stream has no leading magic.
        observe(Direction::Send, &send_stream[4..]);

        bus.pump_main(std::time::Duration::from_millis(50));
        let events = seen.lock().unwrap();
        assert_eq!(events.len(), 3, "{events:?}");
        assert_eq!(events[0], ("net.recv".to_string(), 0x0301));
        assert_eq!(events[1], ("net.recv".to_string(), 0x0410));
        assert_eq!(events[2], ("net.send".to_string(), 0x0BB8));

        ACTIVE.store(false, Ordering::SeqCst);
        *DECODERS.lock().unwrap() = None;
        *BUS.lock().unwrap() = None;
    }
}
