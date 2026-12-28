# AIKA Runtime - Developer Console (Runtime Host)

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

The external console is `crates/aika-runtime-host`, a thin CLI over the IPC
protocol. All state lives in the runtime process; the host only renders and
forwards commands (no logic duplication).

## Quick start

```powershell
# 1. start a runtime (development example, prints its pid)
cargo run -p aika-runtime --example dev_runtime

# 2. talk to it from another terminal
cargo run -p aika-runtime-host -- --pid <pid> status
```

`--pid` may be replaced by the `AIKA_RUNTIME_PID` environment variable. The
connection timeout is configurable with `--timeout-ms` (default 3000).

## Panels and commands

| Panel | Command |
| --- | --- |
| Runtime Manager | `status` - version, state, uptime, pid, observers, modules, IPC connections |
| Script Manager | `scripts list`, `scripts reload <module>` |
| Module Manager | `modules list`, `modules enable <id>`, `modules disable <id>` |
| Event Explorer | `events catalog`, `events stats`, `events tail --pattern <p> --duration-ms <n> --max-events <n>`, `monitor` |
| Observer Inspector | `observers` - handle, event, module, priority, invocations, avg time, errors, overruns |
| Subsystem Stats | `render`, `input`, `network`, `health` |
| Session Recorder | `session start`, `session stop`, `session export [--base <name>] [--dest <file>]` |
| Developer Console | `eval "<lua>"` or the interactive `console` (REPL, evaluates in the `console` module, `:quit` to exit) |
| Diagnostics | `diagnostics` - Lua memory, recent errors, recent log lines |
| Lifecycle | `shutdown` - graceful runtime shutdown (does not close the game) |

An MCP (Model Context Protocol) stdio adapter is also available via `aika-runtime-mcp`.

## Example session

```
> aika-runtime-host --pid 1234 status
{ "version": "0.1.0", "state": "running", "uptime_ms": 2925, ... }

> aika-runtime-host --pid 1234 eval "return 10 + 32"
{ "output": "42" }

> aika-runtime-host --pid 1234 events tail --pattern client.tick --duration-ms 500 --max-events 3
{ "events": [ { "id": "client.tick", "payload": { "kind": "tick", ... } }, ... ], "truncated": false }
```

## Protocol

Documented in [IPC_PROTOCOL.md](IPC_PROTOCOL.md). Pipes are per-process
(`\\.\pipe\aika-runtime-<pid>`), restricted to the current user, framed as
`[u32 length][u8 kind][JSON]` with a 1 MiB limit and a versioned handshake.

## Notes

- The CLI is the minimum required interface; the architecture keeps the
  protocol decoupled so a graphical front-end can be added later without
  touching the runtime.
- `events tail` collects events for a bounded window and returns them in one
  response; it never blocks the runtime event loop.
