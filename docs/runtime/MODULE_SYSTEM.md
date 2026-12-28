# AIKA Runtime - Module System

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Implemented in `crates/aika-runtime/src/modules/` (`manifest.rs`,
`graph.rs`, `manager.rs`).

## Module layout

```
scripts/
  <module-id>/            # directory name MUST equal the manifest id
    manifest.toml
    init.lua              # entry point (configurable)
    config.json           # optional, injected into Lua as `Config`
```

## Manifest

```toml
[module]
id = "net-log"
name = "Network Log"
version = "0.1.0"
entry = "init.lua"
runtime = ">=0.1, <0.2"   # semver requirement against the runtime version
order = 100               # tie-break for deterministic ordering
enabled = true

[requires]
runtime-info = "^0.1"

[permissions]
events = ["net.send", "net.recv"]   # omitted = all registered events allowed
capabilities = ["observe.net"]
```

Validation (`ModuleManifest::validate`): id equals directory name, semver
module version, valid runtime requirement satisfied by the running version,
valid dependency requirements.

## Dependency graph

`ModuleGraph::sort` runs Kahn's algorithm with a `(order, id)` priority key:
dependencies always start first, ordering is deterministic, missing
dependencies and cycles are reported with the offending ids.

## Lifecycle

The entry script may `return` a module table:

```lua
local module = {}

function module.on_load()  end
function module.on_enable()  end
function module.on_disable() end
function module.on_unload()  end

return module
```

States: `Discovered -> Loaded -> Enabled -> Disabled`, plus `Degraded(reason)`
(reload failed, previous version restored) and `Failed(reason)`.

## Hot-reload with rollback

1. `on_disable` of the running version.
2. The new source is loaded into a fresh environment; its observers replace the
   old ones inside `LuaHost` (which revokes the module owner first, so no
   observer is ever duplicated).
3. On success the module is re-enabled.
4. On failure the *last known-good source* kept in memory is loaded again,
   re-enabled, and the module is marked `Degraded` with the error. A broken
   edit can never take the module (or the client) down.

## Resource revocation

Observers and Lua registry keys are owned by the module id. `unload` and
`disable` revoke every subscription of the module through
`EventBus::revoke_owner`, so no callback can outlive its environment.

## Tests

`cargo test -p aika-runtime` covers manifest parsing/validation, graph
ordering/cycles/missing deps, full startup, state tracking, reload success
without duplication, reload failure with rollback, unload revocation and
`config.json` injection.
