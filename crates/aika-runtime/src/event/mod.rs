//! Event model, catalog and queueing shared by every runtime subsystem.

pub mod bus;
mod catalog;
mod queue;

pub use bus::{BusConfig, BusError, BusMetrics, EventBus, PumpStats};
pub use catalog::register_standard_events;
pub use queue::QueueMetrics;

use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// Interned event name (`"client.tick"`, `"net.send"`, custom script events).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventId(Arc<str>);

impl EventId {
    pub fn new(name: &str) -> Self {
        Self(Arc::from(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EventId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for EventId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EventId({:?})", self.0)
    }
}

/// Which thread produced an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadSource {
    Main,
    Worker(u32),
    Ipc,
}

/// Direction of observed network traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Send,
    Recv,
}

/// Owned payload of an event. No variant ever borrows a buffer: producers copy
/// network data into `Arc<[u8]>` before it enters a queue.
#[derive(Clone)]
pub enum EventPayload {
    Empty,
    Tick {
        delta_ms: f32,
        frame: u64,
    },
    Net {
        direction: Direction,
        opcode: u16,
        data: Arc<[u8]>,
    },
    Window {
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
    },
    Text(Arc<str>),
    Custom(Arc<dyn Any + Send + Sync>),
}

impl fmt::Debug for EventPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EventPayload::Empty => write!(f, "Empty"),
            EventPayload::Tick { delta_ms, frame } => {
                write!(f, "Tick {{ delta_ms: {delta_ms}, frame: {frame} }}")
            }
            EventPayload::Net {
                direction,
                opcode,
                data,
            } => {
                write!(
                    f,
                    "Net {{ direction: {direction:?}, opcode: {opcode}, len: {} }}",
                    data.len()
                )
            }
            EventPayload::Window {
                hwnd,
                msg,
                wparam,
                lparam,
            } => {
                write!(f, "Window {{ hwnd: {hwnd}, msg: 0x{msg:04X}, wparam: {wparam}, lparam: {lparam} }}")
            }
            EventPayload::Text(text) => write!(f, "Text({text:?})"),
            EventPayload::Custom(_) => write!(f, "Custom(..)"),
        }
    }
}

/// A fully owned event instance.
#[derive(Debug, Clone)]
pub struct Event {
    pub id: EventId,
    pub version: u16,
    pub seq: u64,
    pub source: ThreadSource,
    pub timestamp_ms: u64,
    pub payload: EventPayload,
}

impl Event {
    pub fn new(id: EventId, payload: EventPayload) -> Self {
        Self {
            id,
            version: 1,
            seq: 0,
            source: ThreadSource::Main,
            timestamp_ms: 0,
            payload,
        }
    }

    pub fn with_meta(mut self, version: u16, source: ThreadSource, timestamp_ms: u64) -> Self {
        self.version = version;
        self.source = source;
        self.timestamp_ms = timestamp_ms;
        self
    }
}

/// Delivery guarantees of an event stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventClass {
    /// Never silently reordered; drops only under overflow and they are counted.
    Reliable,
    /// Frame-style events where the newest value wins; old ones may coalesce.
    Lossy,
}

/// How mature an event contract is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stability {
    Stable,
    Experimental,
    Internal,
}

/// Where a subscriber must run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affinity {
    Main,
    Source,
    Any,
}

/// Static description of one event id.
#[derive(Debug, Clone)]
pub struct EventMeta {
    pub id: EventId,
    pub version: u16,
    pub stability: Stability,
    pub class: EventClass,
    pub coalesce: bool,
    pub schema: Option<&'static str>,
    pub description: &'static str,
}

impl EventMeta {
    pub fn new(
        id: &str,
        class: EventClass,
        stability: Stability,
        description: &'static str,
    ) -> Self {
        Self {
            id: EventId::new(id),
            version: 1,
            stability,
            class,
            coalesce: class == EventClass::Lossy,
            schema: None,
            description,
        }
    }
}

/// Immutable-after-freeze catalog of known events.
#[derive(Debug, Default)]
pub struct EventCatalog {
    entries: std::collections::BTreeMap<EventId, EventMeta>,
}

impl EventCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an event. Duplicate ids with differing metadata are rejected.
    pub fn register(&mut self, meta: EventMeta) -> Result<(), BusError> {
        if let Some(existing) = self.entries.get(&meta.id) {
            if existing.version != meta.version {
                return Err(BusError::DuplicateEvent(meta.id.to_string()));
            }
            return Ok(());
        }
        self.entries.insert(meta.id.clone(), meta);
        Ok(())
    }

    pub fn get(&self, id: &EventId) -> Option<&EventMeta> {
        self.entries.get(id)
    }

    pub fn contains(&self, id: &EventId) -> bool {
        self.entries.contains_key(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &EventMeta> {
        self.entries.values()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_rejects_conflicting_versions() {
        let mut catalog = EventCatalog::new();
        let mut meta = EventMeta::new(
            "client.tick",
            EventClass::Lossy,
            Stability::Stable,
            "frame tick",
        );
        catalog.register(meta.clone()).unwrap();
        catalog.register(meta.clone()).unwrap();
        meta.version = 2;
        assert!(matches!(
            catalog.register(meta),
            Err(BusError::DuplicateEvent(_))
        ));
    }

    #[test]
    fn event_id_is_hashable_and_ordered() {
        let a = EventId::new("a.event");
        let b = EventId::new("b.event");
        assert_ne!(a, b);
        assert_eq!(a, EventId::new("a.event"));
        assert!(a < b);
    }

    #[test]
    fn payload_debug_never_dumps_network_bytes() {
        let event = Event::new(
            EventId::new("net.send"),
            EventPayload::Net {
                direction: Direction::Send,
                opcode: 7,
                data: Arc::from(vec![1u8, 2, 3]),
            },
        );
        let text = format!("{:?}", event.payload);
        assert!(text.contains("len: 3"));
        assert!(!text.contains("[1, 2, 3]"));
    }
}
