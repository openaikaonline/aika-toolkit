# AIKA Runtime - IPC Protocol

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Implemented in `crates/aika-runtime/src/ipc/` (`protocol.rs`, `service.rs`,
`pipe.rs`, `client.rs`) and consumed by `crates/aika-runtime-host`.

## Transport

- Named pipe `\\.\pipe\aika-runtime-<pid>` (configurable via `[ipc] pipe`).
- Message mode, duplex, up to 4 instances.
- DACL restricted to the current user: SDDL `D:P(A;;GA;;;OW)` (owner rights).

## Framing

```
[u32 LE length][u8 kind][payload UTF-8 JSON]
kind: 0x01 request | 0x02 response      length = 1 + payload bytes
maximum frame: 1 MiB (MAX_MESSAGE_BYTES)
```

The decoder is streaming and rejects oversized frames, unknown kinds and
malformed JSON without panicking (fuzz-style unit tests included).

## Messages

Request: `{ "id": u64, "method": string, "params": any }`
Response: `{ "id": u64, "result"?: any, "error"?: { "code", "message", "data" } }`

### Methods

| Method | Params | Result |
| --- | --- | --- |
| `runtime.hello` | `{ protocol_version }` | `{ protocol_version, runtime_version, api_version, pid, max_message_bytes }` |
| `runtime.status` | - | `{ version, api_version, state, uptime_ms, pid, observers, modules, ipc }` |
| `scripts.list` | - | `[{ module, state, version, error }]` |
| `scripts.reload` | `{ module }` | `{ module, state }` |
| `modules.list` | - | `[{ id, name, version, state, dependencies, error }]` |
| `modules.enable` / `modules.disable` | `{ id }` | `{ id, enabled }` |
| `events.catalog` | - | `{ events: [{ id, version, stability, class, description }], metrics }` |
| `events.tail` | `{ pattern?, max_events?, duration_ms? }` | `{ events: [Event], truncated }` |
| `observers.list` | - | `[{ handle, event, module, priority, once, active, invocations, avg_nanos, errors, overruns }]` |
| `diagnostics.snapshot` | - | `{ lua_memory, recent_errors, log }` |
| `lua.eval` | `{ module?, code }` | `{ output }` |
| `render.stats` | - | `{ presents, failures, device_lost, total_nanos, avg_nanos, last_hresult, hooked, device_available, device_generation }` |
| `events.stats` | - | `{ by_id, metrics }` |
| `input.stats` | - | `{ total, keyboard, mouse, window_messages, focus, ui_messages, by_id }` |
| `network.stats` | - | `{ total, net, http, protocol_issues, by_id }` |
| `runtime.health` | - | `{ status, lua_memory, bus, backpressure, recent_errors, session_recording }` |
| `session.start` | - | `{ path, started_unix_ms, base }` |
| `session.stop` | - | `{ path, parts, events, bytes, started_unix_ms, stopped_unix_ms }` |
| `session.export` | `{ base?, dest? }` | `{ source_parts, dest, events, duplicates, invalid_lines, meta_records }` |
| `events.search` | `{ pattern?, limit? }` | `{ file, matches, count }` |
| `runtime.shutdown` | - | `{}` |

### Error codes

`BAD_REQUEST`, `UNKNOWN_METHOD`, `UNKNOWN_MODULE`, `PARAM_INVALID`,
`PARAM_TOO_LARGE`, `LIMIT`, `INTERNAL`, `SHUTTING_DOWN`, `PROTOCOL_MISMATCH`,
`TIMEOUT`.

## Threading and main-thread marshalling

Connection threads only parse frames. Anything that touches Lua, modules or
the bus is sent as a `Command` through the main-thread queue and executed by
`Runtime::pump`; the pipe thread waits for the reply with a 5 s timeout
(`TIMEOUT` error otherwise).

`events.tail` registers a temporary observer owned by `ipc-tail-<request id>`,
streams matching events into a channel for `duration_ms` (or `max_events`),
then revokes the observer. The runtime keeps pumping during the window, so
tail never blocks the event loop it observes.

## Lifecycle

- `runtime.hello` is answered locally by the service.
- `runtime.shutdown` moves the runtime to `shutting_down` and publishes
  `runtime.shutdown`; it does not close the game.
- If the game exits, the pipe reports EOF and the host exits.
- Pipe server stop is idempotent; open connections finish naturally.
