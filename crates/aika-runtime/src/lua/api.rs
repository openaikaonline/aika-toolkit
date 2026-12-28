//! Lua API surface: per-module environments and the runtime namespaces.

use super::{HostShared, PendingOp};
use crate::event::{EventClass, EventId, EventMeta, EventPayload, Stability};
use crate::logging::Level;
use mlua::{Function, Lua, LuaString, Result as LuaResult, Table, Value};
use std::sync::Arc;

/// Standard library subset copied into every module environment.
const SAFE_GLOBALS: &[&str] = &[
    "assert",
    "error",
    "ipairs",
    "next",
    "pairs",
    "pcall",
    "rawequal",
    "rawget",
    "rawset",
    "select",
    "tonumber",
    "tostring",
    "type",
    "xpcall",
    "string",
    "table",
    "math",
    "coroutine",
    "utf8",
];

/// Defense in depth: even the real global table loses the dangerous entries.
pub fn install_global_helpers(lua: &Lua) -> LuaResult<()> {
    let globals = lua.globals();
    for name in [
        "os", "io", "debug", "package", "dofile", "loadfile", "load", "require",
    ] {
        globals.set(name, Value::Nil)?;
    }
    Ok(())
}

fn log(
    lua: &Lua,
    shared: &HostShared,
    module: &str,
    level: Level,
    args: mlua::Variadic<Value>,
) -> LuaResult<()> {
    let mut parts = Vec::with_capacity(args.len());
    for value in args {
        match value {
            Value::String(s) => parts.push(s.to_string_lossy().to_string()),
            other => {
                let tostring: Function = lua.globals().get("tostring")?;
                parts.push(
                    tostring
                        .call::<LuaString>(other)?
                        .to_string_lossy()
                        .to_string(),
                );
            }
        }
    }
    shared
        .logger
        .log(level, &format!("lua.{module}"), parts.join(" "));
    Ok(())
}

fn make_logger(lua: &Lua, shared: &Arc<HostShared>, module: &str) -> LuaResult<Table> {
    let table = lua.create_table()?;
    for (name, level) in [
        ("debug", Level::Debug),
        ("info", Level::Info),
        ("warn", Level::Warn),
        ("error", Level::Error),
    ] {
        let shared = Arc::clone(shared);
        let module = module.to_string();
        table.set(
            name,
            lua.create_function(move |lua, args: mlua::Variadic<Value>| {
                log(lua, &shared, &module, level, args)
            })?,
        )?;
    }
    Ok(table)
}

fn make_events(
    lua: &Lua,
    shared: &Arc<HostShared>,
    module: &str,
    allowed_events: Option<std::collections::HashSet<String>>,
) -> LuaResult<Table> {
    let table = lua.create_table()?;
    let is_allowed = {
        let allowed = allowed_events.clone();
        move |name: &str| match &allowed {
            None => true,
            Some(list) => list.contains(name),
        }
    };

    let subscribe = {
        let shared = Arc::clone(shared);
        let module = module.to_string();
        let is_allowed = is_allowed.clone();
        lua.create_function(
            move |lua, (name, callback, once): (String, Function, Option<bool>)| {
                if !is_allowed(&name) {
                    return Err(mlua::Error::RuntimeError(format!(
                        "permission denied for event: {name}"
                    )));
                }
                let event_id = EventId::new(&name);
                if !shared.bus.knows_event(&event_id) {
                    return Err(mlua::Error::RuntimeError(format!("unknown event: {name}")));
                }
                let key = lua.create_registry_value(callback)?;
                let token = shared.next_token();
                shared
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(PendingOp::Register {
                        module: module.clone(),
                        token,
                        event: name,
                        priority: 0,
                        once: once.unwrap_or(false),
                        key,
                    });
                Ok(token as u32)
            },
        )?
    };
    table.set("on", subscribe.clone())?;

    let once = {
        let shared = Arc::clone(shared);
        let module = module.to_string();
        lua.create_function(move |lua, (name, callback): (String, Function)| {
            if !is_allowed(&name) {
                return Err(mlua::Error::RuntimeError(format!(
                    "permission denied for event: {name}"
                )));
            }
            let event_id = EventId::new(&name);
            if !shared.bus.knows_event(&event_id) {
                return Err(mlua::Error::RuntimeError(format!("unknown event: {name}")));
            }
            let key = lua.create_registry_value(callback)?;
            let token = shared.next_token();
            shared
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(PendingOp::Register {
                    module: module.clone(),
                    token,
                    event: name,
                    priority: 0,
                    once: true,
                    key,
                });
            Ok(token as u32)
        })?
    };
    table.set("once", once)?;

    let shared_catalog = Arc::clone(shared);
    table.set(
        "catalog",
        lua.create_function(move |lua, ()| {
            let list = lua.create_table()?;
            for (index, meta) in shared_catalog.bus.catalog().into_iter().enumerate() {
                let entry = lua.create_table()?;
                entry.set("id", meta.id.as_str())?;
                entry.set("version", meta.version)?;
                entry.set(
                    "class",
                    match meta.class {
                        crate::event::EventClass::Reliable => "reliable",
                        crate::event::EventClass::Lossy => "lossy",
                    },
                )?;
                entry.set(
                    "stability",
                    match meta.stability {
                        crate::event::Stability::Stable => "stable",
                        crate::event::Stability::Experimental => "experimental",
                        crate::event::Stability::Internal => "internal",
                    },
                )?;
                entry.set("description", meta.description)?;
                list.set(index + 1, entry)?;
            }
            Ok(list)
        })?,
    )?;
    let shared_off = Arc::clone(shared);
    table.set(
        "off",
        lua.create_function(move |_, token: u64| {
            shared_off
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(PendingOp::Unregister { token });
            Ok(())
        })?,
    )?;

    let shared_emit = Arc::clone(shared);
    table.set(
        "emit",
        lua.create_function(move |_, (name, payload): (String, Option<Value>)| {
            let event_id = EventId::new(&name);
            if !shared_emit.bus.knows_event(&event_id) {
                // Custom script events are registered on first use.
                shared_emit
                    .bus
                    .register_event(EventMeta::new(
                        &name,
                        EventClass::Reliable,
                        Stability::Experimental,
                        "script event",
                    ))
                    .map_err(|e| mlua::Error::RuntimeError(e.to_string()))?;
            }
            let payload = match payload {
                Some(Value::String(s)) => {
                    EventPayload::Text(Arc::from(s.to_string_lossy().as_str()))
                }
                _ => EventPayload::Empty,
            };
            Ok(shared_emit
                .bus
                .publish(crate::event::Event::new(event_id, payload)))
        })?,
    )?;
    Ok(table)
}

fn make_runtime(lua: &Lua, shared: &Arc<HostShared>) -> LuaResult<Table> {
    let table = lua.create_table()?;
    let shared_status = Arc::clone(shared);
    table.set(
        "get_status",
        lua.create_function(move |lua, ()| {
            let status = lua.create_table()?;
            status.set("version", crate::VERSION)?;
            status.set(
                "api_version",
                format!("{}.{}", crate::API_VERSION_MAJOR, crate::API_VERSION_MINOR),
            )?;
            status.set("observers", shared_status.bus.observers().len() as u64)?;
            let metrics = shared_status.bus.metrics();
            status.set("events_published", metrics.published)?;
            status.set("events_dispatched", metrics.dispatched)?;
            Ok(status)
        })?,
    )?;
    Ok(table)
}

fn make_diagnostics(lua: &Lua, shared: &Arc<HostShared>) -> LuaResult<Table> {
    let table = lua.create_table()?;
    let shared_mem = Arc::clone(shared);
    table.set(
        "memory_usage",
        lua.create_function(move |lua, ()| {
            let usage = lua.create_table()?;
            usage.set("limit_bytes", shared_mem.limits.memory_bytes)?;
            usage.set("used_bytes", lua.used_memory())?;
            Ok(usage)
        })?,
    )?;
    let shared_stats = Arc::clone(shared);
    table.set(
        "event_stats",
        lua.create_function(move |lua, ()| {
            let stats = lua.create_table()?;
            let metrics = shared_stats.bus.metrics();
            stats.set("published", metrics.published)?;
            stats.set("dispatched", metrics.dispatched)?;
            stats.set("callbacks", metrics.callbacks)?;
            stats.set("errors", metrics.callback_errors)?;
            stats.set("dropped", metrics.reliable.dropped + metrics.lossy.dropped)?;
            Ok(stats)
        })?,
    )?;
    Ok(table)
}

/// Build a fresh environment for one module. The real global table is never
/// exposed; `_G` points at the environment itself, as scripts expect.
pub fn create_module_env(
    lua: &Lua,
    shared: &Arc<HostShared>,
    module: &str,
    allowed_events: Option<std::collections::HashSet<String>>,
) -> LuaResult<Table> {
    let env = lua.create_table()?;
    let globals = lua.globals();
    for name in SAFE_GLOBALS {
        env.set(*name, globals.get::<Value>(*name)?)?;
    }
    env.set("_G", env.clone())?;
    env.set("Events", make_events(lua, shared, module, allowed_events)?)?;
    env.set("Logger", make_logger(lua, shared, module)?)?;
    env.set("Runtime", make_runtime(lua, shared)?)?;
    env.set("Diagnostics", make_diagnostics(lua, shared)?)?;
    Ok(env)
}

/// Reserved for future namespaces (`Client`, `UI`, `Input`, `Render`); they are
/// only exposed once their instrumentation exists.
#[allow(dead_code)]
fn reserved() -> [&'static str; 6] {
    ["Client", "UI", "Input", "Render", "Modules", "Observers"]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn reserved_namespaces_are_not_yet_exposed() {
        let bus = Arc::new(crate::event::EventBus::new(Default::default()));
        let shared = Arc::new(HostShared {
            bus,
            logger: crate::logging::Logger::default(),
            limits: Default::default(),
            callbacks: Default::default(),
            handles: Default::default(),
            token_owners: Default::default(),
            pending: Default::default(),
            overruns: Default::default(),
            disabled: Default::default(),
            next_token: Default::default(),
        });
        let lua = Lua::new();
        let env = create_module_env(&lua, &shared, "test", None).unwrap();
        for namespace in reserved() {
            assert_eq!(
                env.get::<Value>(namespace).unwrap(),
                Value::Nil,
                "{namespace} must not be exposed yet"
            );
        }
        assert!(env.get::<Value>("Events").is_ok());
        assert!(env.get::<Value>("Logger").is_ok());
        assert!(env.get::<Value>("Runtime").is_ok());
        assert!(env.get::<Value>("Diagnostics").is_ok());
        let _ = shared.next_token.load(Ordering::SeqCst);
    }
}
