//! The composed runtime: state handle + event bus + Lua host + modules + IPC.
//!
//! `Runtime::boot` is the single entry point used by the FFI layer (inside the
//! game) and by integration tests. `Runtime::pump` must be called from the
//! main thread; it drains the event queues and executes queued IPC commands.

use crate::bootstrap::RuntimeHandle;
use crate::config::RuntimeConfig;
use crate::error::{ErrorKind, ScriptError};
use crate::event::{register_standard_events, BusConfig, EventBus, EventMeta, PumpStats};
#[cfg(windows)]
use crate::instrumentation::{
    client_tuning::ClientTuningInstrumentor, message::MessageInstrumentor,
    network::NetworkInstrumentor, window::WindowInstrumentor, wininet::WinInetInstrumentor,
};
use crate::instrumentation::{
    lifecycle::LifecycleInstrumentor, present::PresentInstrumentor, tick::TickInstrumentor,
    InstrumentationContext, InstrumentationRegistry,
};
use crate::ipc::{
    command_queue, event_to_json, Command, CommandQueue, CommandReceiver, ErrorPayload, Op,
    PipeServer,
};
use crate::logging::Logger;
use crate::lua::{LuaHost, LuaLimits};
use crate::modules::ModuleManager;
use crate::state::RuntimeState;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Fully initialized runtime instance.
pub struct Runtime {
    pub handle: RuntimeHandle,
    pub bus: Arc<EventBus>,
    pub lua: Arc<LuaHost>,
    pub modules: Arc<ModuleManager>,
    pub ipc: Option<Arc<PipeServer>>,
    pub base_dir: PathBuf,
    command_queue: CommandQueue,
    commands: Mutex<CommandReceiver>,
    instrumentation: Mutex<InstrumentationRegistry>,
    ticker: Mutex<TickInstrumentor>,
    tick_enabled: bool,
    ready_published: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("state", &self.handle.state())
            .finish()
    }
}

impl Runtime {
    /// Boot with the IPC pipe server enabled.
    pub fn boot(base_dir: PathBuf, config: RuntimeConfig) -> Result<Arc<Self>, ScriptError> {
        Self::boot_with_options(base_dir, config, true)
    }

    pub fn boot_with_options(
        base_dir: PathBuf,
        config: RuntimeConfig,
        start_ipc: bool,
    ) -> Result<Arc<Self>, ScriptError> {
        let handle = RuntimeHandle::new(base_dir.clone(), config.clone())?;
        let logger = handle.logger.clone();

        let bus = Arc::new(EventBus::new(BusConfig {
            queue_capacity: config.limits.event_queue_capacity,
            frame_budget_ms: config.limits.frame_budget_ms,
            callback_budget_ms: config.limits.callback_budget_ms,
            ..BusConfig::default()
        }));
        register_standard_events(&bus)
            .map_err(|e| ScriptError::new(ErrorKind::Internal, e.to_string()))?;

        let lua = LuaHost::new(
            Arc::clone(&bus),
            logger.clone(),
            LuaLimits {
                memory_bytes: config.limits.lua_memory_mb * 1024 * 1024,
                instructions_per_callback: config.limits.instructions_per_callback,
                frame_budget_ms: config.limits.frame_budget_ms,
                overrun_disable_after: 3,
            },
        )?;
        bus.set_external_dispatcher(
            Arc::clone(&lua) as Arc<dyn crate::observer::ExternalDispatcher>
        );

        let scripts_root = base_dir.join("scripts");
        let modules = Arc::new(ModuleManager::new(
            Arc::clone(&lua),
            logger.clone(),
            scripts_root.clone(),
        ));

        let (command_queue, commands) = command_queue();
        let ipc = if start_ipc {
            let name = if config.ipc.pipe == "auto" {
                crate::ipc::default_pipe_name(std::process::id())
            } else {
                config.ipc.pipe.clone()
            };
            Some(PipeServer::start(
                name,
                command_queue.clone(),
                Arc::clone(&bus),
                logger.clone(),
                config.ipc.max_connections,
            )?)
        } else {
            None
        };

        let mut instrumentation = InstrumentationRegistry::new();
        let instr_ctx = InstrumentationContext {
            bus: Arc::clone(&bus),
            logger: logger.clone(),
        };
        if config.instrumentation.lifecycle {
            instrumentation.start(Box::new(LifecycleInstrumentor::new()), &instr_ctx)?;
        }
        #[cfg(windows)]
        {
            if config.instrumentation.network {
                let net_keys = config
                    .instrumentation
                    .network_key_table
                    .as_deref()
                    .and_then(|rel| {
                        let path = base_dir.join(rel);
                        match crate::net::protocol::KeyTable::from_file(&path) {
                            Ok(k) => Some(k),
                            Err(err) => {
                                logger.warn(
                                    "instrumentation",
                                    format!(
                                        "cannot load network_key_table {}: {err}; using built-in default",
                                        path.display()
                                    ),
                                );
                                None
                            }
                        }
                    })
                    .unwrap_or_default();
                if let Err(err) =
                    instrumentation.start(Box::new(NetworkInstrumentor::new(net_keys)), &instr_ctx)
                {
                    logger.warn(
                        "instrumentation",
                        format!("network observation unavailable: {err}"),
                    );
                }
            }
            if config.instrumentation.wndproc {
                if let Err(err) =
                    instrumentation.start(Box::new(WindowInstrumentor::new()), &instr_ctx)
                {
                    logger.warn(
                        "instrumentation",
                        format!("window instrumentation unavailable: {err}"),
                    );
                }
            }
            if config.instrumentation.message {
                if let Err(err) =
                    instrumentation.start(Box::new(MessageInstrumentor::new()), &instr_ctx)
                {
                    logger.warn(
                        "instrumentation",
                        format!("ui message instrumentation unavailable: {err}"),
                    );
                }
            }
            if config.instrumentation.wininet {
                if let Err(err) =
                    instrumentation.start(Box::new(WinInetInstrumentor::new()), &instr_ctx)
                {
                    logger.warn(
                        "instrumentation",
                        format!("wininet instrumentation unavailable: {err}"),
                    );
                }
            }
            if config.client.enabled {
                if let Err(err) = instrumentation.start(
                    Box::new(ClientTuningInstrumentor::new(config.client.clone())),
                    &instr_ctx,
                ) {
                    logger.warn(
                        "instrumentation",
                        format!("client tuning unavailable: {err}"),
                    );
                }
            }
        }
        #[cfg(not(windows))]
        if config.instrumentation.network
            || config.instrumentation.wndproc
            || config.instrumentation.message
            || config.instrumentation.wininet
        {
            logger.warn(
                "instrumentation",
                "Windows-only instrumentation is unavailable on this platform",
            );
        }
        if config.instrumentation.frame {
            if let Err(err) =
                instrumentation.start(Box::new(PresentInstrumentor::new()), &instr_ctx)
            {
                logger.warn(
                    "instrumentation",
                    format!("present instrumentation unavailable: {err}"),
                );
            }
        }
        let tick_enabled = config.instrumentation.tick;
        let runtime = Arc::new(Self {
            handle,
            bus,
            lua,
            modules,
            ipc,
            base_dir,
            command_queue,
            commands: Mutex::new(commands),
            instrumentation: Mutex::new(instrumentation),
            ticker: Mutex::new(TickInstrumentor::new()),
            tick_enabled,
            ready_published: std::sync::atomic::AtomicBool::new(false),
        });

        if scripts_root.is_dir() {
            match runtime.modules.discover() {
                Ok(found) => {
                    logger.info("modules", format!("discovered {} module(s)", found.len()));
                    if let Err(err) = runtime.modules.start_all() {
                        logger.error("modules", format!("module startup failed: {err}"));
                    }
                }
                Err(err) => logger.error("modules", format!("discovery failed: {err}")),
            }
        }

        runtime.bus.publish(crate::event::Event::new(
            crate::event::EventId::new("runtime.start"),
            crate::event::EventPayload::Empty,
        ));
        runtime.pump(Duration::from_millis(config.limits.frame_budget_ms));
        Ok(runtime)
    }

    pub fn logger(&self) -> &Logger {
        &self.handle.logger
    }

    pub fn state(&self) -> RuntimeState {
        self.handle.state()
    }

    pub fn command_queue(&self) -> CommandQueue {
        self.command_queue.clone()
    }

    /// Main-thread pump: dispatch events, then execute queued commands.
    pub fn pump(&self, budget: Duration) -> PumpStats {
        if self.tick_enabled {
            self.ticker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .tick(&self.bus);
            if !self
                .ready_published
                .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                self.bus.publish(crate::event::Event::new(
                    crate::event::EventId::new("client.ready"),
                    crate::event::EventPayload::Empty,
                ));
            }
        }
        let stats = self.bus.pump_main(budget);
        self.run_commands();
        stats
    }

    /// Active instrumentation source ids (diagnostics).
    pub fn instrumentation_ids(&self) -> Vec<&'static str> {
        self.instrumentation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_ids()
    }

    /// Execute every queued IPC command (main thread only).
    pub fn run_commands(&self) {
        let mut commands = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(command) = commands.try_recv() {
            drop(commands);
            self.execute(command);
            commands = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        }
    }

    fn execute(&self, command: Command) {
        let Command { op, reply } = command;
        let result = match op {
            Op::Status => Ok(self.status_json()),
            Op::ScriptsList => Ok(json!(self
                .modules
                .statuses()
                .into_iter()
                .map(|status| json!({
                    "module": status.id,
                    "state": status.state.name(),
                    "version": status.version,
                    "error": status.error,
                }))
                .collect::<Vec<_>>())),
            Op::ScriptsReload { module } => self
                .modules
                .reload(&module)
                .map(|_| json!({ "module": module, "state": "reloaded" })),
            Op::ModulesList => Ok(json!(self
                .modules
                .statuses()
                .into_iter()
                .map(|status| json!({
                    "id": status.id,
                    "name": status.name,
                    "version": status.version,
                    "state": status.state.name(),
                    "dependencies": status.dependencies,
                    "error": status.error,
                }))
                .collect::<Vec<_>>())),
            Op::ModuleToggle { id, enabled } => {
                let outcome = if enabled {
                    match self.modules.enable(&id) {
                        Ok(()) => Ok(()),
                        Err(err) => {
                            // A disabled module may need a fresh load first.
                            self.modules
                                .load(&id)
                                .and_then(|_| self.modules.enable(&id))
                                .map_err(|_| err)
                        }
                    }
                } else {
                    self.modules.disable(&id)
                };
                outcome.map(|_| json!({ "id": id, "enabled": enabled }))
            }
            Op::EventsCatalog => {
                let catalog: Vec<Value> = self
                    .bus
                    .catalog()
                    .into_iter()
                    .map(|meta| {
                        json!({
                            "id": meta.id.as_str(),
                            "version": meta.version,
                            "stability": match meta.stability {
                                crate::event::Stability::Stable => "stable",
                                crate::event::Stability::Experimental => "experimental",
                                crate::event::Stability::Internal => "internal",
                            },
                            "class": match meta.class {
                                crate::event::EventClass::Reliable => "reliable",
                                crate::event::EventClass::Lossy => "lossy",
                            },
                            "description": meta.description,
                        })
                    })
                    .collect();
                Ok(json!({ "events": catalog, "metrics": self.metrics_json() }))
            }
            Op::EventsTail {
                owner,
                pattern,
                max_events: _,
                duration_ms: _,
                reply,
            } => {
                let (sender, receiver) = std::sync::mpsc::channel();
                let mut subscribed = 0usize;
                for meta in self.bus.catalog() {
                    let id = meta.id.as_str().to_string();
                    let matches = pattern.as_deref().map(|p| id.contains(p)).unwrap_or(true);
                    if !matches {
                        continue;
                    }
                    let sender = sender.clone();
                    let subscriber = crate::observer::Subscriber {
                        priority: 0,
                        once: false,
                        filter: crate::observer::Filter::All,
                        affinity: crate::event::Affinity::Main,
                        callback: crate::observer::CallbackKind::Rust(Arc::new(move |event| {
                            let _ = sender.send(event_to_json(event));
                            crate::observer::CallbackResult::Continue
                        })),
                        owner: Some(owner.clone()),
                    };
                    if self.bus.subscribe(&meta.id, subscriber).is_ok() {
                        subscribed += 1;
                    }
                }
                if subscribed == 0 {
                    let _ = reply.send(Err(ErrorPayload {
                        code: crate::ipc::codes::PARAM_INVALID.to_string(),
                        message: format!("no event matches pattern {pattern:?}"),
                        data: Value::Null,
                    }));
                } else {
                    let _ = reply.send(Ok(receiver));
                }
                return;
            }
            Op::Unsubscribe { owner } => {
                self.bus.revoke_owner(&owner);
                Ok(json!({}))
            }
            Op::ObserversList => Ok(json!(self
                .bus
                .observers()
                .snapshots()
                .into_iter()
                .map(|s| json!({
                    "handle": { "slot": s.handle.slot, "generation": s.handle.generation },
                    "event": s.event.as_str(),
                    "module": s.owner,
                    "priority": s.priority,
                    "once": s.once,
                    "active": s.active,
                    "invocations": s.invocations,
                    "avg_nanos": s.avg_nanos,
                    "errors": s.errors,
                    "overruns": s.overruns,
                }))
                .collect::<Vec<_>>())),
            Op::Diagnostics => Ok(self.diagnostics_json()),
            Op::Eval { module, code } => {
                let loaded = if self.lua.has_module(&module) {
                    Ok(())
                } else {
                    self.lua.load_module(&module, "<console>", "")
                };
                match loaded {
                    Ok(()) => self
                        .lua
                        .eval_in_module(&module, &code)
                        .map(|output| json!({ "output": output })),
                    Err(err) => Err(err),
                }
            }
            Op::RenderStats => {
                let stats = crate::instrumentation::present::PresentInstrumentor::render_stats();
                let status = crate::instrumentation::present::PresentInstrumentor::status();
                Ok(json!({
                    "presents": stats.presents,
                    "failures": stats.failures,
                    "device_lost": stats.device_lost,
                    "total_nanos": stats.total_nanos,
                    "avg_nanos": stats.avg_nanos,
                    "last_hresult": format!("0x{:08X}", stats.last_hresult),
                    "hooked": status.hooked,
                    "device_available": status.device_available,
                    "device_generation": status.device_generation,
                }))
            }
            Op::EventsStats => Ok(json!({
                "by_id": self.bus.per_event_counts(),
                "metrics": self.metrics_json(),
            })),
            Op::InputStats => {
                let counts = self.bus.per_event_counts();
                let pick = |prefixes: &[&str]| -> std::collections::BTreeMap<String, u64> {
                    counts
                        .iter()
                        .filter(|(id, _)| prefixes.iter().any(|p| id.starts_with(p)))
                        .map(|(id, n)| (id.clone(), *n))
                        .collect()
                };
                let by_id = pick(&["input.", "window.", "ui."]);
                Ok(json!({
                    "total": by_id.values().sum::<u64>(),
                    "keyboard": self.bus.prefix_count("input.key"),
                    "mouse": self.bus.prefix_count("input.mouse"),
                    "window_messages": self.bus.prefix_count("window.message"),
                    "focus": self.bus.prefix_count("window.focus"),
                    "ui_messages": self.bus.prefix_count("ui.message"),
                    "by_id": by_id,
                }))
            }
            Op::NetworkStats => {
                let counts = self.bus.per_event_counts();
                let by_id: std::collections::BTreeMap<String, u64> = counts
                    .iter()
                    .filter(|(id, _)| id.starts_with("net.") || id.starts_with("http."))
                    .map(|(id, n)| (id.clone(), *n))
                    .collect();
                Ok(json!({
                    "total": by_id.values().sum::<u64>(),
                    "net": self.bus.prefix_count("net."),
                    "http": self.bus.prefix_count("http."),
                    "protocol_issues": self.bus.prefix_count("net.protocol_issue"),
                    "by_id": by_id,
                }))
            }
            Op::RuntimeHealth => {
                let (used, limit) = self.lua.memory_usage();
                let metrics = self.bus.metrics();
                Ok(json!({
                    "status": self.status_json(),
                    "lua_memory": { "used_bytes": used, "limit_bytes": limit },
                    "bus": self.metrics_json(),
                    "backpressure": metrics.backpressure,
                    "recent_errors": self.bus.recent_errors(5).into_iter()
                        .map(|(event, owner, error)| json!({
                            "event": event, "module": owner, "error": error.to_string()
                        }))
                        .collect::<Vec<_>>(),
                    "session_recording": crate::session::is_recording(),
                }))
            }
            Op::SessionStart => {
                let dir = self.base_dir.join("aika-runtime-data").join("sessions");
                let modules: Vec<String> = self
                    .modules
                    .statuses()
                    .into_iter()
                    .filter(|s| s.state.name() == "enabled")
                    .map(|s| s.id)
                    .collect();
                crate::session::start(Arc::clone(&self.bus), &dir, modules)
            }
            Op::SessionStop => crate::session::stop().map(|summary| json!(summary)),
            Op::SessionExport { base, dest } => {
                let dir = self.base_dir.join("aika-runtime-data").join("sessions");
                let base = base
                    .or_else(crate::session::active_base)
                    .or_else(|| crate::session::latest_base(&dir));
                let dest = dest.map(std::path::PathBuf::from);
                crate::session::export(&dir, base.as_deref(), dest.as_deref())
            }
            Op::EventsSearch { pattern, limit } => {
                let dir = self.base_dir.join("aika-runtime-data").join("sessions");
                let base =
                    crate::session::active_base().or_else(|| crate::session::latest_base(&dir));
                match base {
                    None => Err(ScriptError::new(
                        ErrorKind::Internal,
                        "no recorded session to search",
                    )),
                    Some(base) => {
                        let path = dir.join(format!("{base}.jsonl"));
                        std::fs::read_to_string(&path)
                            .map_err(|e| {
                                ScriptError::new(
                                    ErrorKind::Io,
                                    format!("cannot read {}: {e}", path.display()),
                                )
                            })
                            .map(|text| {
                                let mut matches = Vec::new();
                                for line in text.lines().rev() {
                                    if matches.len() >= limit {
                                        break;
                                    }
                                    let Ok(value) = serde_json::from_str::<Value>(line) else {
                                        continue;
                                    };
                                    if value.get("type").and_then(Value::as_str) != Some("event") {
                                        continue;
                                    }
                                    let id = value.get("id").and_then(Value::as_str).unwrap_or("");
                                    if let Some(pattern) = &pattern {
                                        if !id.starts_with(pattern.as_str()) {
                                            continue;
                                        }
                                    }
                                    matches.push(value);
                                }
                                matches.reverse();
                                json!({
                                    "file": path.to_string_lossy(),
                                    "matches": matches,
                                    "count": matches.len(),
                                })
                            })
                    }
                }
            }
            Op::Shutdown => {
                self.logger().info("runtime", "shutdown via IPC");
                self.shutdown();
                Ok(json!({}))
            }
        };

        if let Some(reply) = reply {
            let _ = match result {
                Ok(value) => reply.send(Ok(value)),
                Err(err) => reply.send(Err(ErrorPayload {
                    code: crate::ipc::codes::INTERNAL.to_string(),
                    message: err.to_string(),
                    data: Value::Null,
                })),
            };
        }
    }

    pub fn metrics_json(&self) -> Value {
        let metrics = self.bus.metrics();
        json!({
            "published": metrics.published,
            "dispatched": metrics.dispatched,
            "callbacks": metrics.callbacks,
            "callback_errors": metrics.callback_errors,
            "callback_panics": metrics.callback_panics,
            "backpressure": metrics.backpressure,
            "reliable": { "queued": metrics.reliable.queued, "dropped": metrics.reliable.dropped, "coalesced": metrics.reliable.coalesced },
            "lossy": { "queued": metrics.lossy.queued, "dropped": metrics.lossy.dropped, "coalesced": metrics.lossy.coalesced },
        })
    }

    pub fn status_json(&self) -> Value {
        let present = crate::instrumentation::present::PresentInstrumentor::status();
        json!({
            "version": self.handle.version,
            "api_version": format!("{}.{}", crate::API_VERSION_MAJOR, crate::API_VERSION_MINOR),
            "state": self.handle.state().name(),
            "uptime_ms": self.handle.started_at.elapsed().as_millis() as u64,
            "pid": std::process::id(),
            "observers": self.bus.observers().len(),
            "modules": self.modules.statuses().len(),
            "ipc": self.ipc.as_ref().map(|s| json!({ "pipe": s.name(), "connections": s.connection_count() })),
            "present": {
                "initialized": present.initialized,
                "device_available": present.device_available,
                "hooked": present.hooked,
                "presents_count": present.presents_count,
                "device_generation": present.device_generation,
            },
        })
    }

    /// Stop instrumentation and move the runtime to `shutting_down`.
    ///
    /// Idempotent and callable from any thread: each instrumentor follows its
    /// own thread-affinity rules (the Present hook is leaked, not restored,
    /// when shutdown runs on a thread that does not own the device). Returns
    /// `true` only for the first call.
    pub fn shutdown(&self) -> bool {
        if matches!(self.handle.state(), RuntimeState::ShuttingDown) {
            return false;
        }
        self.handle.state.set(RuntimeState::ShuttingDown);
        self.logger().info("runtime", "shutdown requested");
        self.bus.publish(crate::event::Event::new(
            crate::event::EventId::new("runtime.shutdown"),
            crate::event::EventPayload::Empty,
        ));
        self.instrumentation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop_all();
        true
    }

    fn diagnostics_json(&self) -> Value {
        let (used, limit) = self.lua.memory_usage();
        let errors: Vec<Value> = self
            .bus
            .recent_errors(20)
            .into_iter()
            .map(|(event, owner, error)| {
                json!({ "event": event, "module": owner, "error": error.to_string() })
            })
            .collect();
        let log: Vec<Value> = self
            .logger()
            .recent(50)
            .into_iter()
            .map(|entry| json!({ "ts_ms": entry.timestamp_ms, "level": entry.level.as_str(), "target": entry.target, "message": entry.message }))
            .collect();
        json!({
            "lua_memory": { "used_bytes": used, "limit_bytes": limit },
            "recent_errors": errors,
            "log": log,
        })
    }
}

static INSTANCE: OnceLock<Arc<Runtime>> = OnceLock::new();
static SHUTDOWN_REQUESTED: Mutex<bool> = Mutex::new(false);

/// Process-wide runtime used by the FFI entry points.
pub fn boot_singleton(
    base_dir: PathBuf,
    config: RuntimeConfig,
) -> Result<Arc<Runtime>, ScriptError> {
    if let Some(existing) = INSTANCE.get() {
        return Ok(Arc::clone(existing));
    }
    let runtime = Runtime::boot(base_dir, config)?;
    match INSTANCE.set(Arc::clone(&runtime)) {
        Ok(()) => Ok(runtime),
        Err(_) => Ok(Arc::clone(INSTANCE.get().expect("singleton set by winner"))),
    }
}

pub fn running() -> Option<Arc<Runtime>> {
    INSTANCE.get().cloned()
}

/// Request a controlled shutdown. Returns `true` only for the first request.
pub fn request_shutdown() -> bool {
    let Some(runtime) = INSTANCE.get() else {
        return false;
    };
    let mut flag = SHUTDOWN_REQUESTED.lock().unwrap_or_else(|e| e.into_inner());
    if *flag {
        return false;
    }
    *flag = true;
    drop(flag);
    runtime.shutdown()
}

pub fn shutdown_requested() -> bool {
    *SHUTDOWN_REQUESTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Convenience for tests and tools: register a custom event id.
pub fn register_event(bus: &EventBus, meta: EventMeta) -> Result<(), ScriptError> {
    bus.register_event(meta)
        .map_err(|e| ScriptError::new(ErrorKind::Internal, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{EventId, EventPayload};
    use crate::observer::{CallbackKind, CallbackResult, Filter, Subscriber};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aika-runtime-rt-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn instrumentation_wiring_and_tick() {
        let mut config = RuntimeConfig::default();
        config.instrumentation.lifecycle = true;
        config.instrumentation.tick = true;
        let runtime = Runtime::boot_with_options(temp_dir("instr"), config, false).unwrap();
        assert!(runtime.instrumentation_ids().contains(&"lifecycle"));

        let ticks = Arc::new(AtomicU64::new(0));
        let ticks_cb = Arc::clone(&ticks);
        runtime
            .bus
            .subscribe(
                &EventId::new("client.tick"),
                Subscriber {
                    priority: 0,
                    once: false,
                    filter: Filter::All,
                    affinity: crate::event::Affinity::Main,
                    callback: CallbackKind::Rust(Arc::new(move |_| {
                        ticks_cb.fetch_add(1, Ordering::SeqCst);
                        CallbackResult::Continue
                    })),
                    owner: None,
                },
            )
            .unwrap();
        runtime.pump(Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(2));
        runtime.pump(Duration::from_millis(20));
        assert!(
            ticks.load(Ordering::SeqCst) >= 1,
            "tick events must reach subscribers"
        );
        let _ = EventPayload::Empty;
    }

    #[test]
    fn shutdown_stops_instrumentation_once() {
        let mut config = RuntimeConfig::default();
        config.instrumentation.lifecycle = true;
        let runtime = Runtime::boot_with_options(temp_dir("shutdown"), config, false).unwrap();
        assert!(runtime.instrumentation_ids().contains(&"lifecycle"));
        assert!(runtime.shutdown(), "first shutdown returns true");
        assert!(
            runtime.instrumentation_ids().is_empty(),
            "instrumentors stopped"
        );
        assert!(matches!(runtime.handle.state(), RuntimeState::ShuttingDown));
        assert!(!runtime.shutdown(), "second shutdown is a no-op");
    }

    #[test]
    fn ipc_shutdown_stops_active_instrumentation() {
        let mut config = RuntimeConfig::default();
        config.instrumentation.lifecycle = true;
        let runtime = Runtime::boot_with_options(temp_dir("ipc-shutdown"), config, false).unwrap();
        assert!(runtime.instrumentation_ids().contains(&"lifecycle"));
        let (tx, rx) = std::sync::mpsc::channel();
        runtime.command_queue().send(Command {
            op: Op::Shutdown,
            reply: Some(tx),
        });
        runtime.pump(Duration::from_millis(20));
        assert!(rx.recv_timeout(Duration::from_secs(1)).unwrap().is_ok());
        assert!(runtime.instrumentation_ids().is_empty());
        assert!(matches!(runtime.handle.state(), RuntimeState::ShuttingDown));
    }
}
