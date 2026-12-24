# AIKA Runtime - Instrumentation

Implemented in `crates/aika-runtime/src/instrumentation/` (`mod.rs`,
`lifecycle.rs`, `tick.rs`, `window.rs`, `present.rs`, `iat.rs`, `protect.rs`).

Instrumentation is a set of independent sources that only publish events on
the bus. They never call Lua or IPC, and removing one never affects the others.

## Contract

```rust
pub trait Instrumentor: Send {
    fn id(&self) -> &'static str;
    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError>;
    fn shutdown(&mut self);
}
```

`InstrumentationRegistry` starts them, keeps the active ones and shuts them
down in reverse order (also on drop). A failed `init` is shut down and
discarded.

## Status per source

| Source | Mechanism | Events | Status |
| --- | --- | --- | --- |
| lifecycle | `Runtime::boot` / shutdown | `client.startup`, `client.shutdown` | Implemented, unit tested |
| tick | `Runtime::pump` (message loop / Present caller) | `client.tick` (coalesced) | Implemented, unit tested |
| window | `SetWindowLongPtr(GWLP_WNDPROC)` on class `"AikaClient Window"` (confirmed in `AIKA.c:4988`) | `window.message`, `input.key` | Implemented, tested against a synthetic window of the same class; real-client validation pending |
| present | `IDirect3DDevice9` vtable index 17 | `frame.present` | Mechanism implemented and tested with a synthetic vtable; device acquisition + in-game validation pending |
| network | IAT patch of the game's `WSOCK32` thunks (`ImportHook`, ordinals via `install_ordinal`) | `net.connect/send/recv/close` | Mechanism implemented and tested against a real import; ordinalâ†’function mapping and in-game validation pending |

| present | `IDirect3DDevice9` vtable index 17 through `PresentInstrumentor` (`instrumentation.frame`) | `frame.present` | Mechanism validated on a real D3D9 device (`examples/present_demo.rs`) and through MCP (`examples/present_runtime_demo.rs`); the client has **no device provider** yet, so the hook never installs there |

## Safety rules

- IAT/vtable writes go through `protect::write_pointer` (VirtualProtect +
  restore of the previous protection).
- Original pointers are published to detours **before** the patch is applied,
  so another thread never observes a null original.
- The window subclass always chains to the original procedure with untouched
  arguments and is fully restored on shutdown.
- The real game window is never modified by tests: they create their own
  window with a unique class name.

## Not validated in the real client (explicit)

- `frame.present`: the `PresentInstrumentor` is wired to the registry and to
  `instrumentation.frame`, but nothing in the client hands over an
  `IDirect3DDevice9`. Until an authorized integration calls
  `PresentInstrumentor::provide_device`, `runtime.status` reports
  `present.initialized = true`, `device_available = false`, `hooked = false`
  and `frame.present` is never produced in the game.

- No hook has been exercised against the running `AIKA.exe` in this session.
  The game process was running on the machine during development, and the
  tests deliberately avoid touching it (a test that discovered the real
  window received `ACCESS_DENIED` from `SetWindowLongPtr`, which is the
  expected cross-process behaviour).
- Network instrumentation must be validated with a development copy of the
  client and compared against Wireshark on loopback before being enabled by
  default.
- `XPva03.dll` is out of scope: unknown purpose, observed only, never
  replaced or bypassed.

