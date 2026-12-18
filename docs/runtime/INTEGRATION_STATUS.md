# AIKA Runtime - Real Client Integration Status

Updated after the integration work on `feature/aika-runtime`.

## What was done for real

| Item | Evidence |
| --- | --- |
| Deployment installer (install / uninstall / verify, with backups and an install manifest) | `tools/deploy/deploy-runtime.ps1`; installed into `C:\CBMgames\Data\local-runtime\Client` (7 items), verified x86 (`machine 0x014C`) |
| Runtime boots from the deployed directory with the deployed config and the 4 deployed modules | `dev_runtime` run with the client dir: 4 modules `enabled`, 11 observers, log at `Client\aika-runtime-data\logs\aika-runtime.log` |
| Lua receives real runtime events (tick at ~200 Hz from the pump) and the full event catalog | `events.tail client.tick` through the host CLI; `protocol-inspector` log output |
| Main-thread pump inside the window procedure (WM_TIMER heartbeat + pump after every message, re-entrancy guarded) | `instrumentation/window.rs`, `event/bus.rs` (`IN_PUMP`) |
| Window/input event derivation from the WndProc subclass (`window.focus/resize/close`, `input.key/key_down/key_up/mouse`) | `instrumentation/window.rs`, catalog entries |
| `client.ready` on the first pumped frame | `runtime.rs` (`ready_published`) |
| Wire protocol codec (header 12 B, positional cipher, checksum) implemented from the private server source and unit tested | `src/net/protocol.rs` (4 tests: roundtrip, wrong-key detection, short packets, header) |

## What is blocked and why (not faked)

| Item | Blocker |
| --- | --- |
| Loading inside the real `AIKA.exe` | The client manifest requires administrator; this session's shell is not elevated and UAC cannot be answered programmatically. The proxy/runtime pair is deployed and ready - starting the game once is all that is needed. |
| Real in-game events (`window.*` from the game, `frame.present`, network) | Depends on the item above; the mechanisms are implemented and tested against synthetic windows / real imports. |
| Network live bridge (`net.send/recv` from the game sockets) | Depends on in-game validation; the WSOCK32 ordinal to function mapping must be confirmed in the running process before hooking all 16 thunks safely. |
| `Network.send(name, payload)` from Lua | Needs the in-game bridge plus a running private server session to confirm delivery. The protocol codec (the dangerous half) is done and tested; the opcode catalog from `Packets.pas` is not yet mapped. |

## Next step

Start the AIKA launcher once (elevated), then from a terminal:

```powershell
cargo run -p aika-runtime-host -- --pid <AIKA pid> status
cargo run -p aika-runtime-host -- --pid <AIKA pid> modules list
cargo run -p aika-runtime-host -- --pid <AIKA pid> events tail --pattern client.tick --duration-ms 2000
```

If the host cannot connect due to integrity levels (the game runs elevated), run the host elevated too, or read the runtime log at
`C:\CBMgames\Data\local-runtime\Client\aika-runtime-data\logs\aika-runtime.log`.

## Reverting everything

```powershell
powershell -File tools\deploy\deploy-runtime.ps1 -Action uninstall -ClientDir C:\CBMgames\Data\local-runtime\Client
```

Restores any pre-existing files from the recorded backup and removes all installed files. `AIKA.exe` was never modified.
