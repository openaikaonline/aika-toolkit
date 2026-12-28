//! Sandboxed Lua 5.4 script host.
//!
//! One `Lua` state for the whole runtime, one `_ENV` table per module. Scripts
//! never see the real global table: their environment only exposes a safe
//! standard library subset plus the AIKA Runtime API.
//!
//! All Lua execution happens on the main thread. The bus may hold an
//! `Arc<LuaHost>` from any thread, but `dispatch` is only ever called from
//! `EventBus::pump_main`.

mod api;
mod budget;
mod convert;

use crate::error::{ErrorKind, ScriptError};
use crate::event::{Event, EventBus};
use crate::logging::Logger;
use crate::observer::{CallbackResult, ExternalDispatcher, SubscriptionHandle};
use mlua::{Function, Lua, RegistryKey, Table, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Resource limits applied to the Lua state.
#[derive(Debug, Clone)]
pub struct LuaLimits {
    pub memory_bytes: usize,
    pub instructions_per_callback: u64,
    pub frame_budget_ms: u64,
    pub overrun_disable_after: u32,
}

impl Default for LuaLimits {
    fn default() -> Self {
        Self {
            memory_bytes: 24 * 1024 * 1024,
            instructions_per_callback: 200_000,
            frame_budget_ms: 5,
            overrun_disable_after: 3,
        }
    }
}

/// Deferred work requested by API closures while Lua executes.
///
/// Closures cannot touch the host structures directly (they run while the
/// state lock is held), so they enqueue operations that the host drains right
/// after the Lua call finishes.
enum PendingOp {
    Register {
        module: String,
        token: u64,
        event: String,
        priority: i16,
        once: bool,
        key: RegistryKey,
    },
    Unregister {
        token: u64,
    },
}

/// Structure shared between the host and the API closures registered in Lua.
pub(crate) struct HostShared {
    pub bus: Arc<EventBus>,
    pub logger: Logger,
    pub limits: LuaLimits,
    callbacks: Mutex<HashMap<u64, RegistryKey>>,
    handles: Mutex<HashMap<u64, SubscriptionHandle>>,
    token_owners: Mutex<HashMap<u64, String>>,
    pending: Mutex<Vec<PendingOp>>,
    overruns: Mutex<HashMap<u64, u32>>,
    disabled: Mutex<Vec<u64>>,
    next_token: AtomicU64,
}

impl HostShared {
    fn next_token(&self) -> u64 {
        self.next_token.fetch_add(1, Ordering::SeqCst) + 1
    }
}

struct ModuleInstance {
    env: Table,
    exports: Option<Table>,
}

struct LuaState {
    lua: Lua,
    remaining: Arc<AtomicU64>,
    modules: HashMap<String, ModuleInstance>,
}

/// The script host.
pub struct LuaHost {
    shared: Arc<HostShared>,
    inner: Mutex<LuaState>,
}

impl std::fmt::Debug for LuaHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuaHost")
            .field("modules", &self.module_names())
            .finish()
    }
}

impl LuaHost {
    pub fn new(
        bus: Arc<EventBus>,
        logger: Logger,
        limits: LuaLimits,
    ) -> Result<Arc<Self>, ScriptError> {
        let lua = Lua::new();
        let remaining = Arc::new(AtomicU64::new(limits.instructions_per_callback));
        let _ = lua.set_memory_limit(limits.memory_bytes);
        budget::install_hook(&lua, Arc::clone(&remaining))?;

        let shared = Arc::new(HostShared {
            bus,
            logger,
            limits,
            callbacks: Mutex::new(HashMap::new()),
            handles: Mutex::new(HashMap::new()),
            token_owners: Mutex::new(HashMap::new()),
            pending: Mutex::new(Vec::new()),
            overruns: Mutex::new(HashMap::new()),
            disabled: Mutex::new(Vec::new()),
            next_token: AtomicU64::new(0),
        });
        let host = Arc::new(Self {
            shared,
            inner: Mutex::new(LuaState {
                lua,
                remaining,
                modules: HashMap::new(),
            }),
        });
        api::install_global_helpers(&host.inner.lock().unwrap_or_else(|e| e.into_inner()).lua)?;
        Ok(host)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LuaState> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn module_names(&self) -> Vec<String> {
        self.lock().modules.keys().cloned().collect()
    }

    pub fn has_module(&self, module: &str) -> bool {
        self.lock().modules.contains_key(module)
    }

    /// Load (or reload) a module entry script into a fresh environment.
    ///
    /// Observers owned by a previous version of the module are revoked before
    /// the new environment becomes visible.
    pub fn load_module(&self, module: &str, entry: &str, source: &str) -> Result<(), ScriptError> {
        self.load_module_with_permissions(module, entry, source, None)
    }

    /// Same as [`Self::load_module`], restricted to an optional allow-list of
    /// event names (the module manifest permissions).
    pub fn load_module_with_permissions(
        &self,
        module: &str,
        entry: &str,
        source: &str,
        allowed_events: Option<std::collections::HashSet<String>>,
    ) -> Result<(), ScriptError> {
        let mut state = self.lock();

        // Revoke the previous incarnation first: no observer from the old
        // environment can survive into the new one.
        self.release_module_artifacts(&mut state, module);

        let env = api::create_module_env(&state.lua, &self.shared, module, allowed_events.clone())
            .map_err(|e| ScriptError::new(ErrorKind::Lua, e.to_string()).with_module(module))?;

        // Editors on Windows often save UTF-8 with a BOM; Lua rejects it.
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        let chunk = state.lua.load(source).set_name(entry);
        let result = chunk.set_environment(env.clone()).eval::<Value>();
        match result {
            Ok(returned) => {
                let exports = match returned {
                    Value::Table(table) => Some(table),
                    _ => None,
                };
                state
                    .modules
                    .insert(module.to_string(), ModuleInstance { env, exports });
                self.drain_pending(&mut state, module);
                self.shared
                    .logger
                    .info("lua", format!("module '{module}' loaded from {entry}"));
                Ok(())
            }
            Err(err) => {
                self.shared.bus.revoke_owner(module);
                let error = ScriptError::new(ErrorKind::Lua, err.to_string()).with_module(module);
                self.shared
                    .logger
                    .error("lua", format!("failed to load '{module}': {error}"));
                Err(error)
            }
        }
    }

    /// Call `exports.on_<phase>()` if the module returned a table defining it.
    /// Returns whether the function existed.
    pub fn call_module_function(&self, module: &str, name: &str) -> Result<bool, ScriptError> {
        let mut state = self.lock();
        let function = {
            let Some(instance) = state.modules.get(module) else {
                return Err(ScriptError::new(
                    ErrorKind::Module,
                    format!("unknown module '{module}'"),
                )
                .with_module(module));
            };
            match &instance.exports {
                Some(exports) => match exports.get::<Value>(name) {
                    Ok(Value::Function(function)) => Some(function),
                    _ => None,
                },
                None => None,
            }
        };
        let Some(function) = function else {
            return Ok(false);
        };
        state.remaining.store(
            self.shared.limits.instructions_per_callback,
            Ordering::SeqCst,
        );
        let result = function.call::<Value>(());
        self.drain_pending(&mut state, module);
        match result {
            Ok(_) => Ok(true),
            Err(err) => {
                let error = ScriptError::new(ErrorKind::Lua, err.to_string()).with_module(module);
                self.shared
                    .logger
                    .error("lua", format!("'{module}.{name}' failed: {error}"));
                Err(error)
            }
        }
    }

    fn release_module_artifacts(&self, state: &mut LuaState, module: &str) {
        state.modules.remove(module);
        self.shared.bus.revoke_owner(module);
        let mut token_owners = self
            .shared
            .token_owners
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tokens: Vec<u64> = token_owners
            .iter()
            .filter_map(|(&token, owner)| (owner == module).then_some(token))
            .collect();
        if tokens.is_empty() {
            return;
        }
        let mut callbacks = self
            .shared
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut handles = self
            .shared
            .handles
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut overruns = self
            .shared
            .overruns
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut disabled = self
            .shared
            .disabled
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for token in tokens {
            token_owners.remove(&token);
            if let Some(key) = callbacks.remove(&token) {
                let _ = state.lua.remove_registry_value(key);
            }
            handles.remove(&token);
            overruns.remove(&token);
            disabled.retain(|&t| t != token);
        }
    }

    /// Memory currently used by the Lua state and its configured ceiling.
    pub fn memory_usage(&self) -> (usize, usize) {
        let state = self.lock();
        (state.lua.used_memory(), self.shared.limits.memory_bytes)
    }
    /// Stop all callbacks of a module without tearing down its environment.
    pub fn revoke_module_observers(&self, module: &str) -> usize {
        self.shared.bus.revoke_owner(module)
    }
    /// Unload a module: revoke every observer it owns and drop its environment.
    pub fn unload_module(&self, module: &str) -> bool {
        let mut state = self.lock();
        let existed = state.modules.contains_key(module);
        self.release_module_artifacts(&mut state, module);
        existed
    }

    /// Execute an arbitrary chunk in a module environment (REPL / tests).
    pub fn eval_in_module(&self, module: &str, source: &str) -> Result<String, ScriptError> {
        let mut state = self.lock();
        let env = state
            .modules
            .get(module)
            .map(|instance| instance.env.clone())
            .ok_or_else(|| {
                ScriptError::new(ErrorKind::Module, format!("unknown module '{module}'"))
            })?;
        state.remaining.store(
            self.shared.limits.instructions_per_callback,
            Ordering::SeqCst,
        );
        let result = state
            .lua
            .load(source)
            .set_name(format!("{module}:<eval>"))
            .set_environment(env)
            .eval::<mlua::MultiValue>();
        self.drain_pending(&mut state, module);
        match result {
            Ok(values) => {
                let tostring: Function = state.lua.globals().get("tostring")?;
                let mut rendered = Vec::with_capacity(values.len());
                for value in values.iter() {
                    let text: mlua::LuaString = tostring.call(value.clone())?;
                    rendered.push(text.to_string_lossy().to_string());
                }
                Ok(rendered.join(", "))
            }
            Err(err) => Err(ScriptError::new(ErrorKind::Lua, err.to_string()).with_module(module)),
        }
    }

    fn drain_pending(&self, state: &mut LuaState, module: &str) {
        let ops: Vec<PendingOp> = {
            let mut pending = self
                .shared
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            pending.drain(..).collect()
        };
        for op in ops {
            match op {
                PendingOp::Register {
                    module: owner,
                    token,
                    event,
                    priority,
                    once,
                    key,
                } => {
                    let event_id = crate::event::EventId::new(&event);
                    let subscriber = crate::observer::Subscriber {
                        priority,
                        once,
                        filter: crate::observer::Filter::All,
                        affinity: crate::event::Affinity::Main,
                        callback: crate::observer::CallbackKind::External { token },
                        owner: Some(owner.clone()),
                    };
                    match self.shared.bus.subscribe(&event_id, subscriber) {
                        Ok(handle) => {
                            self.shared
                                .handles
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(token, handle);
                            self.shared
                                .callbacks
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(token, key);
                            self.shared
                                .token_owners
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(token, owner);
                        }
                        Err(err) => {
                            let _ = state.lua.remove_registry_value(key);
                            self.shared.logger.error(
                                "lua",
                                format!(
                                    "module '{module}' failed to subscribe to '{event}': {err}"
                                ),
                            );
                        }
                    }
                }
                PendingOp::Unregister { token } => {
                    let handle = self
                        .shared
                        .handles
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&token);
                    if let Some(handle) = handle {
                        self.shared.bus.unsubscribe(handle);
                    }
                    if let Some(key) = self
                        .shared
                        .callbacks
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&token)
                    {
                        let _ = state.lua.remove_registry_value(key);
                    }
                    self.shared
                        .token_owners
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&token);
                }
            }
        }
    }

    fn is_disabled(&self, token: u64) -> bool {
        self.shared
            .disabled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&token)
    }

    fn note_overrun(&self, token: u64) -> bool {
        let mut overruns = self
            .shared
            .overruns
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let count = overruns.entry(token).or_insert(0);
        *count += 1;
        if *count >= self.shared.limits.overrun_disable_after {
            self.shared
                .disabled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(token);
            return true;
        }
        false
    }

    fn reset_overrun(&self, token: u64) {
        self.shared
            .overruns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&token);
    }
}

impl ExternalDispatcher for LuaHost {
    fn dispatch(&self, token: u64, event: &mut Event) -> CallbackResult {
        if self.is_disabled(token) {
            return CallbackResult::Continue;
        }
        let state = self.lock();
        let function = {
            let callbacks = self
                .shared
                .callbacks
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let Some(key) = callbacks.get(&token) else {
                return CallbackResult::Continue;
            };
            let Ok(function) = state.lua.registry_value::<Function>(key) else {
                return CallbackResult::Continue;
            };
            function
        };
        let Ok(table) = convert::event_to_table(&state.lua, event) else {
            return CallbackResult::Continue;
        };

        state.remaining.store(
            self.shared.limits.instructions_per_callback,
            Ordering::SeqCst,
        );
        let started = Instant::now();
        let result = function.call::<Value>(table);
        let elapsed = started.elapsed();

        let over_budget = elapsed.as_millis() as u64 > self.shared.limits.frame_budget_ms;
        match result {
            Ok(_) => {
                if over_budget {
                    if self.note_overrun(token) {
                        self.shared.logger.error(
                            "lua",
                            format!("callback {token} disabled after repeated time overruns"),
                        );
                    }
                } else {
                    self.reset_overrun(token);
                }
                CallbackResult::Continue
            }
            Err(err) => {
                let limit_hit = over_budget || err.to_string().contains("instruction budget");
                if limit_hit && self.note_overrun(token) {
                    self.shared.logger.error(
                        "lua",
                        format!("callback {token} disabled after repeated limit overruns"),
                    );
                }
                self.shared
                    .logger
                    .error("lua", format!("callback {token} failed: {err}"));
                CallbackResult::Continue
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{EventClass, EventId, EventMeta, EventPayload, Stability};
    use crate::logging::Level;
    use std::time::Duration;

    fn setup() -> (Arc<EventBus>, Arc<LuaHost>, Logger) {
        let bus = Arc::new(EventBus::new(Default::default()));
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
        let logger = Logger::new(Level::Debug, 128);
        let host = LuaHost::new(Arc::clone(&bus), logger.clone(), LuaLimits::default()).unwrap();
        bus.set_external_dispatcher(host.clone());
        (bus, host, logger)
    }

    fn publish_and_pump(bus: &EventBus) {
        bus.publish(Event::new(EventId::new("test.event"), EventPayload::Empty));
        bus.pump_main(Duration::from_millis(50));
    }

    #[test]
    fn script_registers_and_receives_events() {
        let (bus, host, logger) = setup();
        host.load_module(
            "demo",
            "init.lua",
            r#"
            local hits = 0
            Events.on("test.event", function(event)
                hits = hits + 1
                Logger.info("hits=" .. hits .. " seq=" .. event.seq)
            end)
            "#,
        )
        .unwrap();
        publish_and_pump(&bus);
        publish_and_pump(&bus);
        let messages: Vec<String> = logger.recent(50).into_iter().map(|e| e.message).collect();
        assert!(
            messages.iter().any(|m| m.contains("hits=1")),
            "{messages:?}"
        );
        assert!(
            messages.iter().any(|m| m.contains("hits=2")),
            "{messages:?}"
        );
    }

    #[test]
    fn sandbox_hides_dangerous_globals() {
        let (_, host, _) = setup();
        host.load_module("demo", "init.lua", "x = 1").unwrap();
        let err = host.eval_in_module("demo", "return os.exit").unwrap_err();
        assert!(err.message.contains("os"), "{}", err.message);
        let err = host.eval_in_module("demo", "return io.open").unwrap_err();
        assert!(err.message.contains("io"), "{}", err.message);
    }

    #[test]
    fn infinite_loop_is_interrupted_by_instruction_budget() {
        let (_, host, _) = setup();
        host.load_module("demo", "init.lua", "while true do end")
            .unwrap_err();
        // A loop inside a callback must also be interrupted.
        host.load_module(
            "loop",
            "init.lua",
            r#"Events.on("test.event", function() while true do end end)"#,
        )
        .unwrap();
        let bus = host.shared.bus.clone();
        publish_and_pump(&bus);
        let messages: Vec<String> = host
            .shared
            .logger
            .recent(50)
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert!(
            messages.iter().any(|m| m.contains("instruction budget")),
            "{messages:?}"
        );
    }

    #[test]
    fn callback_errors_do_not_propagate() {
        let (bus, host, logger) = setup();
        host.load_module(
            "broken",
            "init.lua",
            r#"Events.on("test.event", function() error("explode") end)"#,
        )
        .unwrap();
        publish_and_pump(&bus);
        let messages: Vec<String> = logger.recent(50).into_iter().map(|e| e.message).collect();
        assert!(
            messages.iter().any(|m| m.contains("explode")),
            "{messages:?}"
        );
        assert_eq!(bus.metrics().callback_errors, 0); // Lua errors are handled in the host
    }

    #[test]
    fn reload_revokes_old_observers() {
        let (bus, host, _) = setup();
        let register = r#"Events.on("test.event", function() end)"#;
        host.load_module("demo", "init.lua", register).unwrap();
        assert_eq!(bus.observers().len(), 1);
        host.load_module("demo", "init.lua", register).unwrap();
        assert_eq!(
            bus.observers().len(),
            1,
            "reload must not duplicate observers"
        );
        host.unload_module("demo");
        assert_eq!(bus.observers().len(), 0);
    }

    #[test]
    fn off_cancels_subscription() {
        let (bus, host, _) = setup();
        host.load_module(
            "demo",
            "init.lua",
            r#"
            handle = Events.on("test.event", function() end)
            Events.off(handle)
            "#,
        )
        .unwrap();
        assert_eq!(bus.observers().len(), 0);
    }

    #[test]
    fn subscribing_to_unknown_event_fails() {
        let (_, host, _) = setup();
        let err = host
            .load_module(
                "demo",
                "init.lua",
                r#"Events.on("no.such.event", function() end)"#,
            )
            .unwrap_err();
        assert!(err.message.contains("unknown event"), "{}", err.message);
    }

    #[test]
    fn event_payload_reaches_lua() {
        let (bus, host, logger) = setup();
        host.load_module(
            "demo",
            "init.lua",
            r#"
            Events.on("test.tick", function(event)
                Logger.info("frame=" .. event.frame .. " dt=" .. event.delta_ms)
            end)
            "#,
        )
        .unwrap();
        bus.publish(Event::new(
            EventId::new("test.tick"),
            EventPayload::Tick {
                delta_ms: 16.5,
                frame: 42,
            },
        ));
        bus.pump_main(Duration::from_millis(50));
        let messages: Vec<String> = logger.recent(50).into_iter().map(|e| e.message).collect();
        assert!(
            messages.iter().any(|m| m.contains("frame=42")),
            "{messages:?}"
        );
    }

    #[test]
    fn ships_a_runnable_demo_script() {
        let (bus, host, logger) = setup();
        bus.register_event(EventMeta::new(
            "client.tick",
            EventClass::Lossy,
            Stability::Experimental,
            "frame tick",
        ))
        .unwrap();
        bus.register_event(EventMeta::new(
            "demo.ping",
            EventClass::Reliable,
            Stability::Experimental,
            "demo ping",
        ))
        .unwrap();
        let source = include_str!("../../../../scripts/development/event_demo.lua");
        host.load_module("event_demo", "event_demo.lua", source)
            .unwrap();
        // Pump between ticks: the lossy queue coalesces bursts by design.
        for frame in 0..60u64 {
            bus.publish(Event::new(
                EventId::new("client.tick"),
                EventPayload::Tick {
                    delta_ms: 16.0,
                    frame,
                },
            ));
            bus.pump_main(Duration::from_millis(10));
        }
        bus.publish(Event::new(
            EventId::new("demo.ping"),
            EventPayload::Text("hello".into()),
        ));
        bus.pump_main(Duration::from_millis(100));
        let messages: Vec<String> = logger.recent(200).into_iter().map(|e| e.message).collect();
        assert!(
            messages.iter().any(|m| m.contains("tick #60")),
            "{messages:?}"
        );
        assert!(
            messages.iter().any(|m| m.contains("ping received: hello")),
            "{messages:?}"
        );
    }

    #[test]
    fn loading_and_unloading_one_module_preserves_other_modules_callbacks() {
        let (bus, host, logger) = setup();
        host.load_module(
            "mod-a",
            "init.lua",
            r#"Events.on("test.event", function() Logger.info("hit:a") end)"#,
        )
        .unwrap();
        host.load_module(
            "mod-b",
            "init.lua",
            r#"Events.on("test.event", function() Logger.info("hit:b") end)"#,
        )
        .unwrap();
        host.unload_module("mod-a");
        publish_and_pump(&bus);
        let messages: Vec<String> = logger.recent(50).into_iter().map(|e| e.message).collect();
        assert!(
            !messages.iter().any(|m| m.contains("hit:a")),
            "mod-a must be silent after unload: {messages:?}"
        );
        assert!(
            messages.iter().any(|m| m.contains("hit:b")),
            "mod-b must keep firing after mod-a unload: {messages:?}"
        );
    }
}
