//! Frame tick source.
//!
//! In the real client the tick is driven by the message loop / Present hook
//! calling [`TickInstrumentor::tick`]; in tests and tools it can be called
//! manually. Each call publishes a coalesced `client.tick` with the delta.

use crate::event::{Event, EventId, EventPayload};
use std::time::Instant;

/// Publishes coalesced tick events with monotonic frame numbers.
#[derive(Debug, Default)]
pub struct TickInstrumentor {
    last: Option<Instant>,
    frame: u64,
}

impl TickInstrumentor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compute the delta since the previous tick and publish `client.tick`.
    /// Returns the delta in milliseconds.
    pub fn tick(&mut self, bus: &crate::event::EventBus) -> f32 {
        let now = Instant::now();
        let delta_ms = self
            .last
            .map(|last| (now - last).as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        self.last = Some(now);
        self.frame += 1;
        bus.publish(Event::new(
            EventId::new("client.tick"),
            EventPayload::Tick {
                delta_ms,
                frame: self.frame,
            },
        ));
        delta_ms
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventBus, EventPayload};

    #[test]
    fn publishes_monotonic_frames() {
        let bus = EventBus::new(Default::default());
        register_standard_events(&bus).unwrap();
        let frames = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let frames_cb = std::sync::Arc::clone(&frames);
        bus.subscribe(
            &EventId::new("client.tick"),
            crate::observer::Subscriber {
                priority: 0,
                once: false,
                filter: crate::observer::Filter::All,
                affinity: crate::event::Affinity::Main,
                callback: crate::observer::CallbackKind::Rust(std::sync::Arc::new(move |event| {
                    if let EventPayload::Tick { frame, .. } = event.payload {
                        frames_cb.lock().unwrap().push(frame);
                    }
                    crate::observer::CallbackResult::Continue
                })),
                owner: None,
            },
        )
        .unwrap();
        let mut ticker = TickInstrumentor::new();
        for _ in 0..3 {
            ticker.tick(&bus);
            std::thread::sleep(std::time::Duration::from_millis(2));
            bus.pump_main(std::time::Duration::from_millis(20));
        }
        assert_eq!(*frames.lock().unwrap(), vec![1, 2, 3]);
        assert_eq!(ticker.frame(), 3);
    }
}
