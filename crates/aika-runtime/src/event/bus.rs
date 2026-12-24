//! Central event bus: catalog + bounded queues + observer dispatch.
//!
//! Threading model: `publish` may be called from any thread and never blocks.
//! `pump_main` must be called from the main (game) thread and is the only
//! place where subscribers run.

use super::queue::{EventQueue, QueueMetrics};
use super::{Event, EventCatalog, EventClass, EventId, EventMeta};
use crate::error::ScriptError;
use crate::observer::{
    CallbackKind, CallbackResult, DispatchTarget, ExternalDispatcher, ObserverRegistry, Subscriber,
    SubscriptionHandle,
};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct BusConfig {
    pub queue_capacity: usize,
    pub frame_budget_ms: u64,
    pub callback_budget_ms: u64,
    pub max_events_per_pump: usize,
}

impl Default for BusConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 4096,
            frame_budget_ms: 5,
            callback_budget_ms: 2,
            max_events_per_pump: 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusError {
    /// The event id is not registered in the catalog.
    UnknownEvent(String),
    /// A different metadata was already registered for this id.
    DuplicateEvent(String),
}

impl std::fmt::Display for BusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BusError::UnknownEvent(id) => write!(f, "unknown event id: {id}"),
            BusError::DuplicateEvent(id) => {
                write!(f, "event id registered with conflicting metadata: {id}")
            }
        }
    }
}

impl std::error::Error for BusError {}

/// Outcome of one `pump_main` call.
#[derive(Debug, Clone, Copy, Default)]
pub struct PumpStats {
    pub dispatched: u64,
    pub callbacks: u64,
    pub budget_exhausted: bool,
    pub still_queued: usize,
}

/// Aggregate counters.
#[derive(Debug, Clone, Copy, Default)]
pub struct BusMetrics {
    pub published: u64,
    pub dispatched: u64,
    pub callbacks: u64,
    pub callback_errors: u64,
    pub callback_panics: u64,
    pub denied: u64,
    pub backpressure: u64,
    pub reliable: QueueMetrics,
    pub lossy: QueueMetrics,
}

#[derive(Debug, Default)]
struct Counters {
    published: AtomicU64,
    dispatched: AtomicU64,
    callbacks: AtomicU64,
    callback_errors: AtomicU64,
    callback_panics: AtomicU64,
    denied: AtomicU64,
    backpressure: AtomicU64,
}

#[derive(Debug, Clone)]
struct ErrorRecord {
    event: EventId,
    owner: Option<String>,
    error: ScriptError,
}

/// The event bus.
pub struct EventBus {
    config: BusConfig,
    catalog: RwLock<EventCatalog>,
    observers: ObserverRegistry,
    reliable: EventQueue,
    lossy: EventQueue,
    external: RwLock<Option<Arc<dyn ExternalDispatcher>>>,
    sequence: AtomicU64,
    start: Instant,
    counters: Counters,
    per_event: Mutex<std::collections::HashMap<String, u64>>,
    errors: Mutex<VecDeque<ErrorRecord>>,
}

impl std::fmt::Debug for EventBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventBus")
            .field("config", &self.config)
            .field("observers", &self.observers.len())
            .finish()
    }
}

impl EventBus {
    pub fn new(config: BusConfig) -> Self {
        Self {
            reliable: EventQueue::new(config.queue_capacity, EventClass::Reliable),
            lossy: EventQueue::new(config.queue_capacity, EventClass::Lossy),
            config,
            catalog: RwLock::new(EventCatalog::new()),
            observers: ObserverRegistry::new(),
            external: RwLock::new(None),
            sequence: AtomicU64::new(0),
            start: Instant::now(),
            counters: Counters::default(),
            per_event: Mutex::new(std::collections::HashMap::new()),
            errors: Mutex::new(VecDeque::new()),
        }
    }

    pub fn config(&self) -> &BusConfig {
        &self.config
    }

    pub fn register_event(&self, meta: EventMeta) -> Result<(), BusError> {
        self.catalog
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .register(meta)
    }

    pub fn catalog(&self) -> Vec<EventMeta> {
        self.catalog
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    pub fn knows_event(&self, id: &EventId) -> bool {
        self.catalog
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(id)
    }

    /// Wire the external callback resolver (the Lua host).
    pub fn set_external_dispatcher(&self, dispatcher: Arc<dyn ExternalDispatcher>) {
        *self.external.write().unwrap_or_else(|e| e.into_inner()) = Some(dispatcher);
    }

    /// Publish an event from any thread. Returns `false` when the event was
    /// dropped (unknown id or reliable queue overflow).
    pub fn publish(&self, mut event: Event) -> bool {
        let meta = {
            let catalog = self.catalog.read().unwrap_or_else(|e| e.into_inner());
            catalog.get(&event.id).cloned()
        };
        let Some(meta) = meta else { return false };
        if event.seq == 0 {
            event.seq = self.sequence.fetch_add(1, Ordering::SeqCst) + 1;
        }
        if event.timestamp_ms == 0 {
            event.timestamp_ms = self.start.elapsed().as_millis() as u64;
        }
        self.counters.published.fetch_add(1, Ordering::Relaxed);
        *self
            .per_event
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(event.id.as_str().to_string())
            .or_insert(0) += 1;
        match meta.class {
            EventClass::Reliable => {
                let ok = self.reliable.push(event, false);
                if !ok {
                    self.counters.backpressure.fetch_add(1, Ordering::Relaxed);
                }
                ok
            }
            EventClass::Lossy => self.lossy.push(event, meta.coalesce),
        }
    }

    pub fn subscribe(
        &self,
        event: &EventId,
        subscriber: Subscriber,
    ) -> Result<SubscriptionHandle, BusError> {
        if !self.knows_event(event) {
            return Err(BusError::UnknownEvent(event.to_string()));
        }
        Ok(self.observers.subscribe(event.clone(), subscriber))
    }

    pub fn unsubscribe(&self, handle: SubscriptionHandle) -> bool {
        self.observers.unsubscribe(handle)
    }

    pub fn revoke_owner(&self, owner: &str) -> usize {
        self.observers.revoke_owner(owner)
    }

    pub fn observers(&self) -> &ObserverRegistry {
        &self.observers
    }

    /// Published events per event id (since process start).
    pub fn per_event_counts(&self) -> std::collections::HashMap<String, u64> {
        self.per_event
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Sum of published events whose id starts with `prefix`.
    pub fn prefix_count(&self, prefix: &str) -> u64 {
        self.per_event
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(id, _)| id.starts_with(prefix))
            .map(|(_, count)| *count)
            .sum()
    }

    /// Drain and dispatch queued events on the main thread within `budget`.
    pub fn pump_main(&self, budget: Duration) -> PumpStats {
        let deadline = Instant::now() + budget;
        let mut stats = PumpStats::default();
        while stats.dispatched < self.config.max_events_per_pump as u64 {
            if Instant::now() >= deadline {
                stats.budget_exhausted = true;
                break;
            }
            let Some(event) = self.next_event() else {
                break;
            };
            stats.callbacks += self.dispatch(event) as u64;
            stats.dispatched += 1;
        }
        stats.still_queued = self.queued_len();
        stats
    }

    fn next_event(&self) -> Option<Event> {
        self.reliable.pop().or_else(|| self.lossy.pop())
    }

    fn queued_len(&self) -> usize {
        self.reliable.len() + self.lossy.len()
    }

    fn dispatch(&self, event: Event) -> usize {
        let targets = self.observers.targets_for(&event.id);
        if targets.is_empty() {
            self.counters.dispatched.fetch_add(1, Ordering::Relaxed);
            return 0;
        }
        let mut event = event;
        let mut ran = 0usize;
        for target in targets {
            // An earlier callback may have revoked this subscription.
            if !self.observers.is_active(target.handle) {
                continue;
            }
            if !target.subscriber.filter.matches(&event) {
                continue;
            }
            let started = Instant::now();
            let result = self.invoke(&target, &mut event);
            let elapsed = started.elapsed();
            ran += 1;
            self.counters.callbacks.fetch_add(1, Ordering::Relaxed);
            target.stats.invocations.fetch_add(1, Ordering::Relaxed);
            target
                .stats
                .total_nanos
                .fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
            if elapsed > Duration::from_millis(self.config.callback_budget_ms) {
                target.stats.overruns.fetch_add(1, Ordering::Relaxed);
            }
            if target.subscriber.once {
                self.observers.unsubscribe(target.handle);
            }
            match result {
                Ok(CallbackResult::Continue) => {}
                Ok(CallbackResult::Stop) => break,
                Ok(CallbackResult::Deny) => {
                    self.counters.denied.fetch_add(1, Ordering::Relaxed);
                    break;
                }
                Err(error) => {
                    self.counters
                        .callback_errors
                        .fetch_add(1, Ordering::Relaxed);
                    target.stats.errors.fetch_add(1, Ordering::Relaxed);
                    self.record_error(ErrorRecord {
                        event: event.id.clone(),
                        owner: target.subscriber.owner.clone(),
                        error,
                    });
                }
            }
        }
        self.counters.dispatched.fetch_add(1, Ordering::Relaxed);
        ran
    }

    fn invoke(
        &self,
        target: &DispatchTarget,
        event: &mut Event,
    ) -> Result<CallbackResult, ScriptError> {
        match &target.subscriber.callback {
            CallbackKind::Rust(callback) => {
                let callback = Arc::clone(callback);
                match catch_unwind(AssertUnwindSafe(|| callback(event))) {
                    Ok(result) => Ok(result),
                    Err(payload) => {
                        self.counters
                            .callback_panics
                            .fetch_add(1, Ordering::Relaxed);
                        Err(ScriptError::internal(format!(
                            "callback panicked: {}",
                            panic_message(&payload)
                        )))
                    }
                }
            }
            CallbackKind::External { token } => {
                let dispatcher = self
                    .external
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let Some(dispatcher) = dispatcher else {
                    return Err(ScriptError::internal("no external dispatcher registered"));
                };
                let token = *token;
                match catch_unwind(AssertUnwindSafe(|| dispatcher.dispatch(token, event))) {
                    Ok(result) => Ok(result),
                    Err(payload) => {
                        self.counters
                            .callback_panics
                            .fetch_add(1, Ordering::Relaxed);
                        Err(ScriptError::internal(format!(
                            "external callback panicked: {}",
                            panic_message(&payload)
                        )))
                    }
                }
            }
        }
    }

    fn record_error(&self, record: ErrorRecord) {
        let mut errors = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        if errors.len() >= 256 {
            errors.pop_front();
        }
        errors.push_back(record);
    }

    pub fn recent_errors(&self, n: usize) -> Vec<(String, Option<String>, ScriptError)> {
        let errors = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        let skip = errors.len().saturating_sub(n);
        errors
            .iter()
            .skip(skip)
            .map(|r| (r.event.to_string(), r.owner.clone(), r.error.clone()))
            .collect()
    }

    pub fn metrics(&self) -> BusMetrics {
        BusMetrics {
            published: self.counters.published.load(Ordering::Relaxed),
            dispatched: self.counters.dispatched.load(Ordering::Relaxed),
            callbacks: self.counters.callbacks.load(Ordering::Relaxed),
            callback_errors: self.counters.callback_errors.load(Ordering::Relaxed),
            callback_panics: self.counters.callback_panics.load(Ordering::Relaxed),
            denied: self.counters.denied.load(Ordering::Relaxed),
            backpressure: self.counters.backpressure.load(Ordering::Relaxed),
            reliable: self.reliable.metrics(),
            lossy: self.lossy.metrics(),
        }
    }
}

thread_local! {
    static IN_PUMP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic payload".to_string()
    }
}
