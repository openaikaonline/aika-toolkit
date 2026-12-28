# AIKA Runtime - Build Guide

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

## Requirements

- Rust stable with the `i686-pc-windows-msvc` target:
  `rustup target add i686-pc-windows-msvc`
- MSVC x86 toolchain (Visual Studio with C++ build tools).

32-bit DLLs are linked with a static CRT (`.cargo/config.toml`,
`target.i686-pc-windows-msvc`) so they run next to the game without any
VC++ redistributable installed.

## Build

```powershell
# runtime + proxies for the 32-bit client
cargo build --target i686-pc-windows-msvc -p aika-runtime -p aika-runtime-proxy -p aika-runtime-d3d9-proxy --profile runtime --lib

# smoke harness (32-bit)
cargo build --target i686-pc-windows-msvc -p aika-runtime-proxy --profile runtime --bins

# external developer console & MCP adapter (host architecture)
cargo build --release -p aika-runtime-host -p aika-runtime-mcp
```

Artifacts land in `target\i686-pc-windows-msvc\runtime\`:
`aika_runtime.dll`, `dinput8.dll`, `d3d9p.dll`, `proxy_smoke.exe`.

For reversible deployment into a client copy, use `tools\deploy\deploy-runtime.ps1`:

```powershell
powershell -ExecutionPolicy Bypass -File tools\deploy\deploy-runtime.ps1 -Action install -ClientDir "C:\path\to\Client"
powershell -ExecutionPolicy Bypass -File tools\deploy\deploy-runtime.ps1 -Action verify  -ClientDir "C:\path\to\Client"
powershell -ExecutionPolicy Bypass -File tools\deploy\deploy-runtime.ps1 -Action uninstall -ClientDir "C:\path\to\Client"
```

## Proxy smoke test (no game required)

```powershell
$dir = "$env:TEMP\aika-proxy-test"
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dir | Out-Null
Copy-Item target\i686-pc-windows-msvc\runtime\dinput8.dll $dir
Copy-Item target\i686-pc-windows-msvc\runtime\aika_runtime.dll $dir
target\i686-pc-windows-msvc\runtime\proxy_smoke.exe $dir
```

The harness loads the proxy, calls the forwarded `DirectInput8Create` and
checks that the runtime booted and wrote
`aika-runtime-data\logs\aika-runtime.log`. (Note: on some restricted Windows
hosts, unsigned standalone harnesses may receive `0x80004005` from
DirectInput8.)

## Tests

```powershell
cargo test -p aika-runtime        # host tests (x64), no game files needed
cargo test --workspace            # full regression of the toolkit
```

## Deploying into a client copy

Copy `dinput8.dll` and `aika_runtime.dll` into the client directory (never
the pristine installation; use a development copy). Reverting is deleting
`dinput8.dll` (the runtime DLL alone is inert without the proxy).
