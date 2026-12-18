//! Startup / shutdown lifecycle events.

use super::{InstrumentationContext, Instrumentor};
use crate::error::ScriptError;
use crate::event::{Event, EventId, EventPayload};
use std::sync::Arc;

/// Publishes `client.startup` on init and `client.shutdown` on shutdown.
#[derive(Default)]
pub struct LifecycleInstrumentor {
    bus: Option<Arc<crate::event::EventBus>>,
}

impl LifecycleInstrumentor {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Instrumentor for LifecycleInstrumentor {
    fn id(&self) -> &'static str {
        "lifecycle"
    }

    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
        self.bus = Some(Arc::clone(&context.bus));
        context.bus.publish(Event::new(
            EventId::new("client.startup"),
            EventPayload::Empty,
        ));
        Ok(())
    }

    fn shutdown(&mut self) {
        if let Some(bus) = self.bus.take() {
            bus.publish(Event::new(
                EventId::new("client.shutdown"),
                EventPayload::Empty,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventBus};
    use crate::logging::Logger;

    #[test]
    fn publishes_startup_and_shutdown() {
        let bus = Arc::new(EventBus::new(Default::default()));
        register_standard_events(&bus).unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        for id in ["client.startup", "client.shutdown"] {
            let seen = Arc::clone(&seen);
            bus.subscribe(
                &EventId::new(id),
                crate::observer::Subscriber {
                    priority: 0,
                    once: false,
                    filter: crate::observer::Filter::All,
                    affinity: crate::event::Affinity::Main,
                    callback: crate::observer::CallbackKind::Rust(Arc::new(move |event| {
                        seen.lock().unwrap().push(event.id.to_string());
                        crate::observer::CallbackResult::Continue
                    })),
                    owner: None,
                },
            )
            .unwrap();
        }
        let context = InstrumentationContext {
            bus: Arc::clone(&bus),
            logger: Logger::default(),
        };
        let mut instrumentor = LifecycleInstrumentor::new();
        instrumentor.init(&context).unwrap();
        bus.pump_main(std::time::Duration::from_millis(20));
        instrumentor.shutdown();
        bus.pump_main(std::time::Duration::from_millis(20));
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["client.startup", "client.shutdown"]
        );
    }
}
