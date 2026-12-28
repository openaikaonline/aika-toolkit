# AIKA Runtime - Lua Runtime

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Implemented in `crates/aika-runtime/src/lua/` (`mod.rs`, `api.rs`, `budget.rs`,
`convert.rs`) with Lua 5.4 via `mlua` (`lua54`, `vendored`, `send`).

## Isolation model

- One `Lua` state for the whole runtime (lighter in a 32-bit address space).
- One `_ENV` table per module. The real global table is never exposed;
  `_G` points at the module environment itself.
- Environment contents: a safe standard-library subset
  (`assert error ipairs next pairs pcall rawequal rawget rawset select
  tonumber tostring type xpcall string table math coroutine utf8`) plus the
  runtime namespaces (`Events`, `Logger`, `Runtime`, `Diagnostics`).
- The global table additionally has `os io debug package dofile loadfile load
  require` removed as defense in depth.
- Chunks are loaded as text only (no precompiled bytecode).
- `require` is not provided yet; module files are loaded by the module system.

## Namespaces (available today)

| Namespace | API | Stability |
| --- | --- | --- |
| `Events` | `on(name, fn[, once])`, `once(name, fn)`, `off(token)`, `emit(name[, payload])` | Experimental (0.1) |
| `Logger` | `debug/info/warn/error(...)` | Experimental (0.1) |
| `Runtime` | `get_status()` -> `{ version, api_version, observers, events_published, events_dispatched }` | Experimental (0.1) |
| `Diagnostics` | `memory_usage()`, `event_stats()` | Experimental (0.1) |

`Client`, `UI`, `Input`, `Render`, `Modules` and `Observers` are deliberately
**not exposed yet**: they are only added once their instrumentation is
validated (see INSTRUMENTATION.md).

## Limits

| Limit | Default | Mechanism |
| --- | --- | --- |
| Memory | 24 MB | `Lua::set_memory_limit` |
| Instructions per callback | 200,000 | count hook every 10,000 instructions against a shared budget |
| Frame time budget | 5 ms | measured per callback by the dispatcher |
| Disable after overruns | 3 | callback stops running after 3 consecutive overruns |

A callback that exceeds the budget is interrupted with
`instruction budget exceeded`; errors never propagate to the client. Note
that count hooks do not interrupt long-running C functions - the memory limit
covers that class of abuse.

## Callback lifecycle

API closures cannot mutate host structures while Lua runs, so they enqueue
operations (`PendingOp::Register/Unregister`) that the host drains after each
Lua call. This avoids re-entrant locking and keeps registration atomic.

On reload or unload the runtime:

1. revokes every observer owned by the module (`EventBus::revoke_owner`),
2. releases the module's registry keys,
3. drops the old environment,
4. loads the new environment in staging and swaps it in only on success.

A failed reload keeps the previous module version running and logs the error.

## Demo

`scripts/development/event_demo.lua` is executed by the test suite
(`lua::tests::ships_a_runnable_demo_script`): it logs every 60th tick and
echoes `demo.ping` events.
