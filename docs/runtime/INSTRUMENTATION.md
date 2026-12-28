# AIKA Runtime - Instrumentation

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Implemented in `crates/aika-runtime/src/instrumentation/` (`mod.rs`,
`lifecycle.rs`, `tick.rs`, `window.rs`, `message.rs`, `present.rs`,
`network.rs`, `wininet.rs`, `iat.rs`, `protect.rs`).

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
| window | `SetWindowLongPtr(GWLP_WNDPROC)` on class `"AikaClient Window"` | `window.message`, `input.key` | Implemented, tested against a synthetic window of the same class; real-client validation pending |
| present | `IDirect3DDevice9` vtable index 17 through `PresentInstrumentor` (`instrumentation.frame`) | `frame.present` | Mechanism validated on a real D3D9 device (`examples/present_demo.rs`) and through MCP (`examples/present_runtime_demo.rs`); optional `aika-runtime-d3d9-proxy` (`d3d9p.dll`) provides the device |
| message | IAT patch of `USER32.dll` (`PeekMessageA`, `GetMessageA`, `DispatchMessageA`) | `ui.message` (mouse only) | Implemented and unit tested |
| wininet | IAT patch of `WININET.dll` (`InternetOpenUrlA`, `HttpSendRequestA`, `InternetReadFile`) | `http.open_url`, `http.send_request`, `http.read` | Implemented and unit tested (query/fragment stripped) |
| network | IAT patch of `WSOCK32.dll` (`ImportHook`, evidence-backed ordinals in `net::ordinals`) | `net.connect`, `net.send`, `net.recv`, `net.close`, `net.protocol_issue` | Mechanism implemented and unit tested (uses `net::key_table::DEFAULT_KEY_TABLE`, overridable via `instrumentation.network_key_table`); in-game validation pending |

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
  `instrumentation.frame`, and the optional `aika-runtime-d3d9-proxy` (`d3d9p.dll`)
  can hand over `IDirect3DDevice9`. Without `d3d9p.dll` (or another authorized
  provider), `runtime.status` reports `present.initialized = true`,
  `device_available = false`, `hooked = false` and `frame.present` is not
  produced in the game; in-game validation with `d3d9p.dll` is pending.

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

