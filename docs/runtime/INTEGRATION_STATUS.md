# AIKA Runtime - Real Client Integration Status

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Updated after the integration work on `feature/aika-runtime`.

## Validated inside the real `AIKA.exe` (elevated shell required)

Evidence from `Client\aika-runtime-data\logs\aika-runtime.log` and the host CLI
while the game was running:

```
INFO runtime: AIKA Runtime 0.1.0 ready
INFO ipc: named pipe server listening on \\.\pipe\aika-runtime-<pid>
INFO instrumentation: 'lifecycle' active
INFO instrumentation: 'window' active          <- real game WndProc subclassed
INFO modules: discovered 4 module(s)
INFO lua: module 'client-monitor' loaded from init.lua
... (network-monitor, protocol-inspector, runtime-diagnostics)
INFO lua.runtime-diagnostics: diag: lua=54KB/24576KB events=1069 dispatched=1068 callbacks=1204 errors=0 observers=11
```

- `DINPUT8.dll` (proxy) and `aika_runtime.dll` confirmed loaded in the game's
  32-bit module list (`Get-Process` from 32-bit PowerShell).
- IPC handshake and `runtime.status` answered by the live game process
  (`state: running`, `modules: 4`, `observers: 11`).
- Real `client.tick` events with the client's own frame deltas (21.7 ms,
  35.5 ms) observed via `events.tail`; 3,728 events and 3,606 Lua callbacks
  with zero errors in one session.
- Observers registered from real modules: `client.startup`, `client.ready`,
  `client.tick`, `window.focus` owned by `client-monitor`.

## Implemented but not yet validated in-game

| Item | Status |
| --- | --- |
| `window.message` / `input.*` payloads during interaction | Mechanically active (subclass installed); idle sessions produce few messages beyond the filtered WM_TIMER heartbeat. Needs an interactive session to observe typing/clicking. |
| `frame.present` | `PresentInstrumentor` integrated (registry, `instrumentation.frame`, diagnostics in `runtime.status`), validated on a real D3D9 device and through MCP in `examples/present_demo.rs` / `present_runtime_demo.rs`. Optional `aika-runtime-d3d9-proxy` (`d3d9p.dll`) provides the device, but in-game validation is pending. |
| Network bridge (`net.send/recv` from game sockets) | IAT hook mechanism and `WSOCK32` ordinal mapping (`net::ordinals`) implemented and unit tested (default key table in `net::key_table`, overridable via `instrumentation.network_key_table`); in-game validation is pending. |
| `Network.send(name, payload)` from Lua | Protocol codec and stream decoder done and tested (`src/net/protocol.rs`, `src/net/stream.rs`) using external key tables. Live sending needs an authenticated server session to confirm delivery and a user-supplied opcode catalog. |

## How to run

Elevated shell, client deployed with `tools/deploy/deploy-runtime.ps1`:

```powershell
Start-Process C:\path\to\Client\AIKA.exe -WorkingDirectory C:\path\to\Client
# wait until the pipe appears, then:
aika-runtime-host --pid <pid> status
aika-runtime-host --pid <pid> modules list
aika-runtime-host --pid <pid> events tail --pattern client.tick --duration-ms 2000
```

## Reverting everything

```powershell
powershell -ExecutionPolicy Bypass -File tools\deploy\deploy-runtime.ps1 -Action uninstall -ClientDir C:\path\to\Client
```

Restores any pre-existing files from the recorded backup and removes all
installed files. `AIKA.exe` was never modified.

