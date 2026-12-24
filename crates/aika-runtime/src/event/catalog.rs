//! Standard event catalog registered at boot.
//!
//! Only events backed by an implemented source are `Stable`; everything that
//! depends on instrumentation is `Experimental` until validated in the real
//! client.

use super::{BusError, EventBus, EventClass, EventMeta, Stability};

/// Register the built-in event ids. Existing registrations are kept.
pub fn register_standard_events(bus: &EventBus) -> Result<(), BusError> {
    let metas = [
        EventMeta::new(
            "runtime.start",
            EventClass::Reliable,
            Stability::Stable,
            "runtime booted",
        ),
        EventMeta::new(
            "runtime.shutdown",
            EventClass::Reliable,
            Stability::Stable,
            "runtime shutting down",
        ),
        EventMeta::new(
            "runtime.backpressure",
            EventClass::Lossy,
            Stability::Internal,
            "reliable queue overflow",
        ),
        EventMeta::new(
            "client.startup",
            EventClass::Reliable,
            Stability::Experimental,
            "client process started",
        ),
        EventMeta::new(
            "client.ready",
            EventClass::Reliable,
            Stability::Experimental,
            "client first frame",
        ),
        EventMeta::new(
            "client.shutdown",
            EventClass::Reliable,
            Stability::Experimental,
            "client closing",
        ),
        EventMeta::new(
            "client.tick",
            EventClass::Lossy,
            Stability::Experimental,
            "frame tick",
        ),
        EventMeta::new(
            "frame.present",
            EventClass::Lossy,
            Stability::Experimental,
            "d3d9 present",
        ),
        EventMeta::new(
            "window.message",
            EventClass::Reliable,
            Stability::Experimental,
            "win32 window message",
        ),
        EventMeta::new(
            "window.focus",
            EventClass::Reliable,
            Stability::Experimental,
            "window activate/deactivate",
        ),
        EventMeta::new(
            "window.resize",
            EventClass::Lossy,
            Stability::Experimental,
            "window size changed",
        ),
        EventMeta::new(
            "window.close",
            EventClass::Reliable,
            Stability::Experimental,
            "window close requested",
        ),
        EventMeta::new(
            "input.key",
            EventClass::Reliable,
            Stability::Experimental,
            "keyboard input",
        ),
        EventMeta::new(
            "input.key_down",
            EventClass::Reliable,
            Stability::Experimental,
            "key pressed",
        ),
        EventMeta::new(
            "input.key_up",
            EventClass::Reliable,
            Stability::Experimental,
            "key released",
        ),
        EventMeta::new(
            "input.mouse",
            EventClass::Reliable,
            Stability::Experimental,
            "mouse message",
        ),
        EventMeta::new(
            "ui.message",
            EventClass::Reliable,
            Stability::Experimental,
            "mouse message retrieved/dispatched by the UI queue",
        ),
        EventMeta::new(
            "http.open_url",
            EventClass::Reliable,
            Stability::Experimental,
            "wininet opened a URL (host/path only)",
        ),
        EventMeta::new(
            "http.send_request",
            EventClass::Reliable,
            Stability::Experimental,
            "wininet http request sent",
        ),
        EventMeta::new(
            "http.read",
            EventClass::Reliable,
            Stability::Experimental,
            "wininet response bytes read",
        ),
        EventMeta::new(
            "net.connect",
            EventClass::Reliable,
            Stability::Experimental,
            "socket connected",
        ),
        EventMeta::new(
            "net.send",
            EventClass::Reliable,
            Stability::Experimental,
            "socket send",
        ),
        EventMeta::new(
            "net.recv",
            EventClass::Reliable,
            Stability::Experimental,
            "socket receive",
        ),
        EventMeta::new(
            "net.protocol_issue",
            EventClass::Reliable,
            Stability::Internal,
            "stream framing or checksum issue",
        ),
        EventMeta::new(
            "net.close",
            EventClass::Reliable,
            Stability::Experimental,
            "socket closed",
        ),
    ];
    for meta in metas {
        bus.register_event(meta)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_every_standard_event_idempotently() {
        let bus = EventBus::new(Default::default());
        register_standard_events(&bus).unwrap();
        let count = bus.catalog().len();
        register_standard_events(&bus).unwrap();
        assert_eq!(bus.catalog().len(), count);
        assert!(bus.knows_event(&crate::event::EventId::new("client.tick")));
        assert!(bus.knows_event(&crate::event::EventId::new("net.send")));
    }
}
