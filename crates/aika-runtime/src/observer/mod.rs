//! Subscription registry with generation-tagged handles.
//!
//! Handles are `{ slot, generation }` so a stale handle can never reach a
//! callback that was re-registered into a recycled slot (ABA safety). Every
//! subscription is owned by an optional module id, and unloading a module
//! revokes all of its subscriptions atomically.

pub use crate::event::Affinity;
use crate::event::{Event, EventId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Opaque, generation-checked subscription handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionHandle {
    pub slot: u32,
    pub generation: u32,
}

/// What a callback may tell the dispatcher.
pub enum CallbackResult {
    /// Keep dispatching to the remaining subscribers.
    Continue,
    /// Stop the chain for this event.
    Stop,
    /// Cancel the event for the remaining subscribers.
    Deny,
}

impl CallbackResult {
    pub fn should_continue(&self) -> bool {
        matches!(self, CallbackResult::Continue)
    }
}

impl std::fmt::Debug for CallbackResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallbackResult::Continue => write!(f, "Continue"),
            CallbackResult::Stop => write!(f, "Stop"),
            CallbackResult::Deny => write!(f, "Deny"),
        }
    }
}

/// Additional narrowing applied after routing by event id.
pub enum Filter {
    All,
    Opcode(u16),
    Predicate(Arc<dyn Fn(&Event) -> bool + Send + Sync>),
}

impl std::fmt::Debug for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Filter::All => write!(f, "All"),
            Filter::Opcode(op) => write!(f, "Opcode({op})"),
            Filter::Predicate(_) => write!(f, "Predicate(..)"),
        }
    }
}

impl Filter {
    pub fn matches(&self, event: &Event) -> bool {
        match self {
            Filter::All => true,
            Filter::Opcode(expected) => match &event.payload {
                crate::event::EventPayload::Net { opcode, .. } => opcode == expected,
                _ => false,
            },
            Filter::Predicate(predicate) => predicate(event),
        }
    }
}

/// Callback body. `External` is resolved by a dispatcher registered on the
/// bus (the Lua host), keeping this crate free of any scripting dependency.
pub enum CallbackKind {
    Rust(Arc<dyn Fn(&mut Event) -> CallbackResult + Send + Sync>),
    External { token: u64 },
}

impl std::fmt::Debug for CallbackKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallbackKind::Rust(_) => write!(f, "Rust(..)"),
            CallbackKind::External { token } => write!(f, "External {{ token: {token} }}"),
        }
    }
}

/// Resolves `CallbackKind::External` callbacks. Implemented by the Lua host.
pub trait ExternalDispatcher: Send + Sync {
    fn dispatch(&self, token: u64, event: &mut Event) -> CallbackResult;
}

/// Full registration request.
pub struct Subscriber {
    pub priority: i16,
    pub once: bool,
    pub filter: Filter,
    pub affinity: Affinity,
    pub callback: CallbackKind,
    /// Owning module; used for bulk revocation on unload.
    pub owner: Option<String>,
}

impl std::fmt::Debug for Subscriber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscriber")
            .field("priority", &self.priority)
            .field("once", &self.once)
            .field("filter", &self.filter)
            .field("affinity", &self.affinity)
            .field("callback", &self.callback)
            .field("owner", &self.owner)
            .finish()
    }
}

/// Live counters for one subscription.
#[derive(Debug, Default)]
pub struct SubStats {
    pub invocations: AtomicU64,
    pub total_nanos: AtomicU64,
    pub errors: AtomicU64,
    pub overruns: AtomicU64,
    pub active: AtomicBool,
}

/// Read-only snapshot for inspectors.
#[derive(Debug, Clone)]
pub struct SubscriptionSnapshot {
    pub handle: SubscriptionHandle,
    pub event: EventId,
    pub owner: Option<String>,
    pub priority: i16,
    pub once: bool,
    pub affinity: Affinity,
    pub active: bool,
    pub invocations: u64,
    pub avg_nanos: u64,
    pub errors: u64,
    pub overruns: u64,
}

#[derive(Debug)]
struct Entry {
    generation: u32,
    event: EventId,
    subscriber: Subscriber,
    stats: Arc<SubStats>,
    sequence: u64,
    active: bool,
}

#[derive(Debug, Default)]
struct RegistryInner {
    slots: Vec<Option<Entry>>,
    generations: Vec<u32>,
    free: Vec<u32>,
    by_event: HashMap<EventId, Vec<u32>>,
    sequence: u64,
}

/// Thread-safe subscription registry.
#[derive(Debug, Default)]
pub struct ObserverRegistry {
    inner: Mutex<RegistryInner>,
}

/// Snapshot of a subscription used while dispatching outside the lock.
pub struct DispatchTarget {
    pub handle: SubscriptionHandle,
    pub subscriber: Subscriber,
    pub stats: Arc<SubStats>,
}

impl ObserverRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(&self, event: EventId, subscriber: Subscriber) -> SubscriptionHandle {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.sequence += 1;
        let sequence = inner.sequence;
        let stats = Arc::new(SubStats::default());
        stats.active.store(true, Ordering::SeqCst);
        let entry = Entry {
            generation: 1,
            event: event.clone(),
            subscriber,
            stats,
            sequence,
            active: true,
        };
        let slot = match inner.free.pop() {
            Some(slot) => {
                // Generations persist across reuse so stale handles can never
                // match a recycled slot.
                let generation = inner.generations[slot as usize].wrapping_add(1).max(1);
                inner.generations[slot as usize] = generation;
                let mut entry = entry;
                entry.generation = generation;
                inner.slots[slot as usize] = Some(entry);
                slot
            }
            None => {
                inner.generations.push(1);
                inner.slots.push(Some(entry));
                (inner.slots.len() - 1) as u32
            }
        };
        inner.by_event.entry(event).or_default().push(slot);
        let generation = inner.generations[slot as usize];
        SubscriptionHandle { slot, generation }
    }

    /// Remove a subscription. Returns `false` for stale or unknown handles.
    pub fn unsubscribe(&self, handle: SubscriptionHandle) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::remove_locked(&mut inner, handle).is_some()
    }

    fn remove_locked(inner: &mut RegistryInner, handle: SubscriptionHandle) -> Option<Entry> {
        let valid = inner
            .slots
            .get(handle.slot as usize)
            .and_then(|slot| slot.as_ref())
            .map(|entry| entry.generation == handle.generation && entry.active)
            .unwrap_or(false);
        if !valid {
            return None;
        }
        let entry = inner.slots[handle.slot as usize].take()?;
        if let Some(list) = inner.by_event.get_mut(&entry.event) {
            list.retain(|s| *s != handle.slot);
            if list.is_empty() {
                inner.by_event.remove(&entry.event);
            }
        }
        entry.stats.active.store(false, Ordering::SeqCst);
        inner.free.push(handle.slot);
        Some(entry)
    }

    /// Revoke every subscription owned by `module`. Returns how many were removed.
    pub fn revoke_owner(&self, module: &str) -> usize {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut targets = Vec::new();
        for (slot, entry) in inner.slots.iter().enumerate() {
            if let Some(entry) = entry {
                if entry.active && entry.subscriber.owner.as_deref() == Some(module) {
                    targets.push(SubscriptionHandle {
                        slot: slot as u32,
                        generation: entry.generation,
                    });
                }
            }
        }
        let count = targets.len();
        for handle in targets {
            Self::remove_locked(&mut inner, handle);
        }
        count
    }

    /// Subscriptions matching an event, sorted by priority (descending) and
    /// registration order (ascending).
    pub fn targets_for(&self, event: &EventId) -> Vec<DispatchTarget> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(slots) = inner.by_event.get(event) else {
            return Vec::new();
        };
        let mut entries: Vec<(u32, &Entry)> = slots
            .iter()
            .filter_map(|slot| {
                let entry = inner.slots[*slot as usize].as_ref()?;
                entry.active.then_some((*slot, entry))
            })
            .collect();
        entries.sort_by(|(_, a), (_, b)| {
            b.subscriber
                .priority
                .cmp(&a.subscriber.priority)
                .then(a.sequence.cmp(&b.sequence))
        });
        entries
            .into_iter()
            .map(|(slot, entry)| DispatchTarget {
                handle: SubscriptionHandle {
                    slot,
                    generation: entry.generation,
                },
                subscriber: Subscriber {
                    priority: entry.subscriber.priority,
                    once: entry.subscriber.once,
                    filter: match &entry.subscriber.filter {
                        Filter::All => Filter::All,
                        Filter::Opcode(op) => Filter::Opcode(*op),
                        Filter::Predicate(p) => Filter::Predicate(Arc::clone(p)),
                    },
                    affinity: entry.subscriber.affinity,
                    callback: match &entry.subscriber.callback {
                        CallbackKind::Rust(f) => CallbackKind::Rust(Arc::clone(f)),
                        CallbackKind::External { token } => {
                            CallbackKind::External { token: *token }
                        }
                    },
                    owner: entry.subscriber.owner.clone(),
                },
                stats: Arc::clone(&entry.stats),
            })
            .collect()
    }

    pub fn is_active(&self, handle: SubscriptionHandle) -> bool {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .slots
            .get(handle.slot as usize)
            .and_then(|slot| slot.as_ref())
            .map(|entry| entry.active && entry.generation == handle.generation)
            .unwrap_or(false)
    }

    pub fn snapshots(&self) -> Vec<SubscriptionSnapshot> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, entry)| {
                let entry = entry.as_ref()?;
                let invocations = entry.stats.invocations.load(Ordering::Relaxed);
                let total = entry.stats.total_nanos.load(Ordering::Relaxed);
                Some(SubscriptionSnapshot {
                    handle: SubscriptionHandle {
                        slot: slot as u32,
                        generation: entry.generation,
                    },
                    event: entry.event.clone(),
                    owner: entry.subscriber.owner.clone(),
                    priority: entry.subscriber.priority,
                    once: entry.subscriber.once,
                    affinity: entry.subscriber.affinity,
                    active: entry.active,
                    invocations,
                    avg_nanos: total.checked_div(invocations).unwrap_or(0),
                    errors: entry.stats.errors.load(Ordering::Relaxed),
                    overruns: entry.stats.overruns.load(Ordering::Relaxed),
                })
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .slots
            .iter()
            .filter(|s| s.as_ref().map(|e| e.active).unwrap_or(false))
            .count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
