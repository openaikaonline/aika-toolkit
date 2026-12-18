//! Behavioural and concurrency tests for the event bus and observer registry.

use aika_runtime::event::{
    BusConfig, Direction, Event, EventBus, EventClass, EventId, EventMeta, EventPayload, Stability,
    ThreadSource,
};
use aika_runtime::observer::{Affinity, CallbackKind, CallbackResult, Filter, Subscriber};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn bus() -> Arc<EventBus> {
    let bus = EventBus::new(BusConfig {
        queue_capacity: 64,
        ..BusConfig::default()
    });
    bus.register_event(EventMeta::new(
        "test.event",
        EventClass::Reliable,
        Stability::Stable,
        "test",
    ))
    .unwrap();
    bus.register_event(EventMeta::new(
        "test.tick",
        EventClass::Lossy,
        Stability::Stable,
        "tick",
    ))
    .unwrap();
    Arc::new(bus)
}

fn sub_rust<F>(priority: i16, owner: Option<&str>, callback: F) -> Subscriber
where
    F: Fn(&mut Event) -> CallbackResult + Send + Sync + 'static,
{
    Subscriber {
        priority,
        once: false,
        filter: Filter::All,
        affinity: Affinity::Main,
        callback: CallbackKind::Rust(Arc::new(callback)),
        owner: owner.map(str::to_string),
    }
}

fn event(id: &str) -> Event {
    Event::new(EventId::new(id), EventPayload::Empty)
}

#[test]
fn callbacks_run_by_priority_then_registration_order() {
    let bus = bus();
    let order = Arc::new(Mutex::new(Vec::new()));
    for (priority, label) in [(0, "a"), (10, "b"), (0, "c"), (-5, "d")] {
        let order = Arc::clone(&order);
        bus.subscribe(
            &EventId::new("test.event"),
            sub_rust(priority, None, move |_| {
                order.lock().unwrap().push(label);
                CallbackResult::Continue
            }),
        )
        .unwrap();
    }
    bus.publish(event("test.event"));
    bus.pump_main(Duration::from_millis(50));
    assert_eq!(*order.lock().unwrap(), vec!["b", "a", "c", "d"]);
}

#[test]
fn once_subscription_fires_exactly_once() {
    let bus = bus();
    let hits = Arc::new(AtomicU64::new(0));
    let hits_cb = Arc::clone(&hits);
    let mut sub = sub_rust(0, None, move |_| {
        hits_cb.fetch_add(1, Ordering::SeqCst);
        CallbackResult::Continue
    });
    sub.once = true;
    bus.subscribe(&EventId::new("test.event"), sub).unwrap();
    bus.publish(event("test.event"));
    bus.publish(event("test.event"));
    bus.pump_main(Duration::from_millis(50));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn filter_narrows_by_opcode() {
    let bus = bus();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = Arc::clone(&seen);
    let mut sub = sub_rust(0, None, move |ev| {
        seen_cb.lock().unwrap().push(ev.seq);
        CallbackResult::Continue
    });
    sub.filter = Filter::Opcode(7);
    bus.subscribe(&EventId::new("test.event"), sub).unwrap();
    for opcode in [7u16, 8, 7] {
        bus.publish(Event::new(
            EventId::new("test.event"),
            EventPayload::Net {
                direction: Direction::Send,
                opcode,
                data: Arc::from(vec![0u8; 4]),
            },
        ));
    }
    bus.pump_main(Duration::from_millis(50));
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[test]
fn stop_and_deny_halt_the_chain() {
    let bus = bus();
    let reached = Arc::new(AtomicU64::new(0));
    let reached_cb = Arc::clone(&reached);
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(10, None, |_| CallbackResult::Stop),
    )
    .unwrap();
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(0, None, move |_| {
            reached_cb.fetch_add(1, Ordering::SeqCst);
            CallbackResult::Continue
        }),
    )
    .unwrap();
    bus.publish(event("test.event"));
    bus.pump_main(Duration::from_millis(50));
    assert_eq!(reached.load(Ordering::SeqCst), 0);
}

#[test]
fn stale_handle_never_reaches_recycled_slot() {
    let bus = bus();
    let calls = Arc::new(AtomicU64::new(0));
    let calls_cb = Arc::clone(&calls);
    let first = bus
        .subscribe(
            &EventId::new("test.event"),
            sub_rust(0, None, move |_| {
                calls_cb.fetch_add(1, Ordering::SeqCst);
                CallbackResult::Continue
            }),
        )
        .unwrap();
    assert!(bus.unsubscribe(first));
    // Reuse the slot with a new subscription.
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(0, None, |_| CallbackResult::Continue),
    )
    .unwrap();
    // The stale handle must not match the new generation.
    assert!(!bus.unsubscribe(first));
    assert!(!bus.observers().is_active(first));
}

#[test]
fn revoke_owner_removes_every_subscription_of_a_module() {
    let bus = bus();
    for _ in 0..3 {
        bus.subscribe(
            &EventId::new("test.event"),
            sub_rust(0, Some("mod-a"), |_| CallbackResult::Continue),
        )
        .unwrap();
    }
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(0, Some("mod-b"), |_| CallbackResult::Continue),
    )
    .unwrap();
    assert_eq!(bus.revoke_owner("mod-a"), 3);
    assert_eq!(bus.observers().len(), 1);
}

#[test]
fn panicking_callback_is_isolated() {
    let bus = bus();
    let survived = Arc::new(AtomicU64::new(0));
    let survived_cb = Arc::clone(&survived);
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(10, None, |_| panic!("boom")),
    )
    .unwrap();
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(0, None, move |_| {
            survived_cb.fetch_add(1, Ordering::SeqCst);
            CallbackResult::Continue
        }),
    )
    .unwrap();
    bus.publish(event("test.event"));
    bus.pump_main(Duration::from_millis(50));
    assert_eq!(survived.load(Ordering::SeqCst), 1);
    let metrics = bus.metrics();
    assert_eq!(metrics.callback_panics, 1);
    assert_eq!(bus.recent_errors(1).len(), 1);
}

#[test]
fn concurrent_publishers_lose_nothing_on_reliable_queue() {
    let bus = EventBus::new(BusConfig {
        queue_capacity: 20_000,
        ..BusConfig::default()
    });
    bus.register_event(EventMeta::new(
        "test.event",
        EventClass::Reliable,
        Stability::Stable,
        "test",
    ))
    .unwrap();
    let bus = Arc::new(bus);
    let delivered = Arc::new(AtomicU64::new(0));
    let delivered_cb = Arc::clone(&delivered);
    bus.subscribe(
        &EventId::new("test.event"),
        sub_rust(0, None, move |_| {
            delivered_cb.fetch_add(1, Ordering::SeqCst);
            CallbackResult::Continue
        }),
    )
    .unwrap();

    let threads: Vec<_> = (0..4)
        .map(|worker| {
            let bus = Arc::clone(&bus);
            std::thread::spawn(move || {
                for _ in 0..2_000 {
                    bus.publish(
                        Event::new(EventId::new("test.event"), EventPayload::Empty).with_meta(
                            1,
                            ThreadSource::Worker(worker),
                            0,
                        ),
                    );
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    while bus.metrics().reliable.queued > 0 {
        bus.pump_main(Duration::from_millis(100));
    }
    let metrics = bus.metrics();
    assert_eq!(metrics.published, 8_000);
    assert_eq!(delivered.load(Ordering::SeqCst), 8_000);
    assert_eq!(metrics.reliable.dropped, 0);
}

#[test]
fn lossy_queue_coalesces_ticks_under_pressure() {
    let bus = EventBus::new(BusConfig {
        queue_capacity: 16,
        ..BusConfig::default()
    });
    bus.register_event(EventMeta::new(
        "test.tick",
        EventClass::Lossy,
        Stability::Stable,
        "tick",
    ))
    .unwrap();
    for frame in 0..1000u64 {
        bus.publish(Event::new(
            EventId::new("test.tick"),
            EventPayload::Tick {
                delta_ms: 16.0,
                frame,
            },
        ));
    }
    let metrics = bus.metrics();
    // Coalescing keeps the queue bounded and preserves the latest tick.
    assert!(metrics.lossy.queued <= 16);
    assert!(metrics.lossy.coalesced > 0);
    let last = Arc::new(AtomicU64::new(0));
    let last_cb = Arc::clone(&last);
    bus.subscribe(
        &EventId::new("test.tick"),
        sub_rust(0, None, move |ev| {
            if let EventPayload::Tick { frame, .. } = ev.payload {
                last_cb.store(frame, Ordering::SeqCst);
            }
            CallbackResult::Continue
        }),
    )
    .unwrap();
    bus.pump_main(Duration::from_millis(100));
    assert_eq!(last.load(Ordering::SeqCst), 999);
}

#[test]
fn unknown_event_is_rejected() {
    let bus = bus();
    assert!(!bus.publish(event("never.registered")));
    assert!(bus
        .subscribe(
            &EventId::new("never.registered"),
            sub_rust(0, None, |_| CallbackResult::Continue)
        )
        .is_err());
}

#[test]
fn external_dispatcher_receives_tokens() {
    struct Recorder(Arc<AtomicU64>);
    impl aika_runtime::observer::ExternalDispatcher for Recorder {
        fn dispatch(&self, token: u64, _event: &mut Event) -> CallbackResult {
            self.0.fetch_add(token, Ordering::SeqCst);
            CallbackResult::Continue
        }
    }
    let bus = bus();
    let hits = Arc::new(AtomicU64::new(0));
    bus.set_external_dispatcher(Arc::new(Recorder(Arc::clone(&hits))));
    bus.subscribe(
        &EventId::new("test.event"),
        Subscriber {
            priority: 0,
            once: false,
            filter: Filter::All,
            affinity: Affinity::Main,
            callback: CallbackKind::External { token: 21 },
            owner: Some("lua".into()),
        },
    )
    .unwrap();
    bus.publish(event("test.event"));
    bus.pump_main(Duration::from_millis(50));
    assert_eq!(hits.load(Ordering::SeqCst), 21);
}
