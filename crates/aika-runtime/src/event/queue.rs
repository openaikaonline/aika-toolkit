//! Bounded per-class event queues with explicit overflow policies.

use super::{Event, EventClass};
use std::collections::VecDeque;
use std::sync::Mutex;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct QueueMetrics {
    pub queued: usize,
    pub dropped: u64,
    pub coalesced: u64,
}

#[derive(Debug)]
struct QueueState {
    items: VecDeque<Event>,
    dropped: u64,
    coalesced: u64,
}

/// One bounded queue per event class. Producers never block:
/// - `Lossy`: a full queue drops the oldest item; when `coalesce` is set the
///   previous event with the same id is replaced by the newest one.
/// - `Reliable`: a full queue drops the *newest* item and counts it.
#[derive(Debug)]
pub struct EventQueue {
    capacity: usize,
    class: EventClass,
    state: Mutex<QueueState>,
}

impl EventQueue {
    pub fn new(capacity: usize, class: EventClass) -> Self {
        Self {
            capacity: capacity.max(1),
            class,
            state: Mutex::new(QueueState {
                items: VecDeque::new(),
                dropped: 0,
                coalesced: 0,
            }),
        }
    }

    /// Push an event; returns `true` when it was enqueued.
    pub fn push(&self, event: Event, coalesce: bool) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if coalesce && self.class == EventClass::Lossy {
            if let Some(pos) = state.items.iter().position(|queued| queued.id == event.id) {
                state.items.remove(pos);
                state.coalesced += 1;
            }
        }
        if state.items.len() >= self.capacity {
            match self.class {
                EventClass::Lossy => {
                    state.items.pop_front();
                    state.dropped += 1;
                }
                EventClass::Reliable => {
                    state.dropped += 1;
                    return false;
                }
            }
        }
        state.items.push_back(event);
        true
    }

    pub fn pop(&self) -> Option<Event> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .items
            .pop_front()
    }

    pub fn len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .items
            .len()
    }

    pub fn metrics(&self) -> QueueMetrics {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        QueueMetrics {
            queued: state.items.len(),
            dropped: state.dropped,
            coalesced: state.coalesced,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::EventId;

    fn test_event(id: &str, seq: u64) -> Event {
        let mut event = Event::new(EventId::new(id), super::super::EventPayload::Empty);
        event.seq = seq;
        event
    }

    #[test]
    fn lossy_drops_oldest_and_counts() {
        let queue = EventQueue::new(2, EventClass::Lossy);
        assert!(queue.push(test_event("e", 1), false));
        assert!(queue.push(test_event("e", 2), false));
        assert!(queue.push(test_event("e", 3), false));
        let metrics = queue.metrics();
        assert_eq!(metrics.dropped, 1);
        assert_eq!(queue.pop().unwrap().seq, 2);
        assert_eq!(queue.pop().unwrap().seq, 3);
    }

    #[test]
    fn lossy_coalesces_same_id() {
        let queue = EventQueue::new(8, EventClass::Lossy);
        queue.push(test_event("tick", 1), true);
        queue.push(test_event("tick", 2), true);
        queue.push(test_event("other", 3), true);
        let metrics = queue.metrics();
        assert_eq!(metrics.coalesced, 1);
        assert_eq!(metrics.queued, 2);
        assert_eq!(queue.pop().unwrap().seq, 2);
    }

    #[test]
    fn reliable_drops_newest() {
        let queue = EventQueue::new(1, EventClass::Reliable);
        assert!(queue.push(test_event("e", 1), false));
        assert!(!queue.push(test_event("e", 2), false));
        assert_eq!(queue.metrics().dropped, 1);
        assert_eq!(queue.pop().unwrap().seq, 1);
    }
}

