# AIKA Runtime - Architecture

The runtime is an in-process extensibility platform for the 32-bit AIKA
Online client. It is organized in layers that only talk to their neighbours
through versioned contracts.

```
AIKA.exe (x86)
  dinput8.dll (aika-runtime-proxy)      conventional proxy, one export
    -> aika_runtime.dll (aika-runtime)  loaded lazily, outside the loader lock
         bootstrap/core   state machine, config, logging, FFI boundary
         eventbus          event catalog, publish/subscribe, queues
         observer          subscription registry with generations
         lua               sandboxed Lua 5.4 host (mlua), budgets
         modules           manifests, dependency graph, lifecycle
         instrumentation   wndproc / d3d9 / winsock / lifecycle sources
         ipc               named pipe server for developer tools
  aika-runtime-host (x64)              external console / explorers
```

## Design rules

- The event bus never depends on Lua; instrumentation only publishes events.
- Lua runs on the main thread only. Other threads enqueue events.
- Every FFI boundary is panic-safe (`catch_unwind` in `aika-runtime::ffi`).
- Initialization is lazy and never happens inside `DllMain`.
- Client build differences are data (profiles), not `if` branches.
- Nothing modifies the game executable; loading uses the documented DLL
  search order and removing `dinput8.dll` reverts everything.

## Crates

| Crate | Target | Responsibility |
| --- | --- | --- |
| `aika-runtime` | `i686-pc-windows-msvc` (cdylib + rlib) | Runtime core loaded into the game |
| `aika-runtime-proxy` | `i686-pc-windows-msvc` (cdylib) | `dinput8.dll` proxy bootstrap + smoke harness |
| `aika-runtime-d3d9-proxy` | `i686-pc-windows-msvc` (cdylib) | Optional `d3d9p.dll` proxy handing `IDirect3DDevice9` to `PresentInstrumentor` |
| `aika-runtime-host` | any | External developer console CLI over named-pipe IPC |
| `aika-runtime-mcp` | any | MCP (stdio) adapter forwarding tool calls to the runtime IPC |

The existing asset crates (`aika-profile`, `aika-formats`, `aika-ir`,
`aika-convert`, `aika-inspect`) are reused as read-only libraries; they never
link into the runtime unless a subsystem needs them.

