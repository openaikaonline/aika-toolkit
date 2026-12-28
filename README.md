# aika-toolkit

[![CI](https://github.com/openaikaonline/aika-toolkit/actions/workflows/ci.yml/badge.svg)](https://github.com/openaikaonline/aika-toolkit/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust: stable](https://img.shields.io/badge/rust-stable-orange.svg)](rust-toolchain.toml)

> **Unofficial project.** Not affiliated with, endorsed by, or sponsored by the game's publisher or developers. Game names are trademarks of their owners.

A profile-driven, open-source Rust toolkit (`aika-inspect` and `aika-convert`) for inspecting and converting Aika Online client assets into open formats (`PNG`, `glTF 2.0` `.glb`, `JSON`) ready for Blender and modern engines.

> **No game assets included:** This repository contains **zero** game files, binaries, textures, meshes, or copyrighted data. You must point the tools at your own local client installation. Intended strictly for educational, preservation, and interoperability use; anti-cheat, protection bypasses, and cracks are out of scope.

## Features

| Area | Input Formats | Output Formats | Coverage |
| :--- | :--- | :--- | :--- |
| **Textures** | `.jit` (`JT31`/`JT41` BC1, `JT33` BC2, `JT35`/`JT45` BC3, `JT30` BC7, `JT20` TGA) | `PNG` | `100%` of valid `.jit` files (`1` upstream corrupt `JT3\0` rejected cleanly) |
| **Data Tables** | Encrypted & raw `.bin` (12 tables, CP1252 / CP949 per profile) | `JSON` | `100%` checksum & round-trip verified |
| **Static Meshes** | `.MS3` (all 6 observed vertex layouts, multi-chunk, lightmap UVs) | `glTF 2.0` (`.glb`) | `100%` parsed & validated in Blender |
| **Characters & Armor** | `.bon` skeletons + `.msh` skinned meshes + `ItemList` linking | `glTF 2.0` (`.glb`) | `100%` of shipped `.bon`/`.msh`, bind-pose verified |
| **Animations** | `.an2` (v2 & v3), `An2Chunk.bin`, `AniTable.bin`, events & trails | `glTF 2.0` (`.glb`) + `JSON` | `100%` loose & packed clips, `--fps` & `--lock-root` |
| **World Maps** | `.hgt`, `.akm`, `.att`, `.clr`, `z*.dat`, `z*.scl`, `NaviMeshData.nvi` | `glTF 2.0` (`.glb`) + `PNG` + `JSON` | `100%` of sectors, baked splats (`--tile-px`), procedural `GR*` grass |
| **Visual Effects** | `Effect/*.bin` (`Mesh`, `Bill`, `Decal`, `Tail`, `Part`, `Skill`) | `JSON` + `glTF 2.0` (`.glb`) | `100%` structural decode + curve exports |
| **UI & Audio** | `ItemIcons*.jit`, `strdef*.bin`, UI scenes, `Sound/*.bin` | `PNG`, `JSON`, `MP3`/`WAV` | `100%` item icon coverage (`17,325` / `15,978`) |

## Install

**Prebuilt binaries (recommended):** download the archive for your platform from the
[latest release](https://github.com/openaikaonline/aika-toolkit/releases/latest)
(`aika-toolkit-v0.1.0-windows-x86_64.zip`, `aika-toolkit-v0.1.0-linux-x86_64.tar.gz`,
or `aika-toolkit-v0.1.0-macos-arm64.tar.gz`), extract it, and put `aika-convert` and
`aika-inspect` somewhere on your `PATH`.

Verify the download:

```bash
# Linux / macOS
sha256sum -c SHA256SUMS --ignore-missing
```

```powershell
# Windows
Get-FileHash .\aika-toolkit-v0.1.0-windows-x86_64.zip -Algorithm SHA256
```

Windows may show a SmartScreen warning because the binaries are not code-signed.
You can verify the checksum above or build from source.

**From source:** requires the latest stable Rust (configured via `rust-toolchain.toml`).

```bash
cargo install --git https://github.com/openaikaonline/aika-toolkit aika-inspect aika-convert
```

## Quickstart

Point the tools at your own, legitimately obtained client directory. Lookup order:
`--client-dir`, `--client <name>`, `AIKA_CLIENT_DIR`, then `aika.toml` (see `aika.example.toml`).

```bash
export AIKA_CLIENT_DIR=/path/to/your/client     # PowerShell: $env:AIKA_CLIENT_DIR = "C:\path\to\client"

# 1. Inspect the client and verify profile detection
aika-inspect profile
aika-inspect list --summary
aika-inspect info Texture/example.jit

# 2. Convert individual assets
aika-convert texture Texture/example.jit
aika-convert table all --check-refs             # add --warn-checksum for modified tables
aika-convert mesh airship_01
aika-convert character ch_01 --animations --lock-root
aika-convert map z010808 --tile-px 16

# 3. Convert everything (parallel, resumable) or build a versioned pack
aika-convert all --kind textures --kind tables --kind meshes --jobs 8 --resume
aika-convert convert --out out/pack --resume
```

Output goes to `out/` by default (configurable via `output_dir` in `aika.toml`). Open the `.glb`
files in Blender (File > Import > glTF 2.0), or see [Getting Started](docs/getting-started.md).

## Building and testing

```bash
cargo build --release
cargo test --workspace                       # no client files required
AIKA_CLIENT_DIR=/path/to/client cargo test --workspace \
  --features aika-convert/real-assets,aika-inspect/real-assets   # optional golden checks
```

## AIKA Runtime (Experimental)

The workspace also contains an experimental, Windows-only in-process runtime (`publish = false`) for the 32-bit AIKA Online client, documented under [`docs/runtime/`](docs/runtime/ARCHITECTURE.md):

| Crate | Target | Purpose |
| :--- | :--- | :--- |
| `aika-runtime` | `i686-pc-windows-msvc` | Event bus, observer registry, sandboxed Lua 5.4 host, module system, named-pipe IPC and instrumentation sources |
| `aika-runtime-proxy` | `i686-pc-windows-msvc` | Conventional `dinput8.dll` proxy that boots the runtime lazily, outside the loader lock |
| `aika-runtime-d3d9-proxy` | `i686-pc-windows-msvc` | Optional `d3d9p.dll` proxy that hands the game's `IDirect3DDevice9` to `PresentInstrumentor` |
| `aika-runtime-host` | Windows (`x64`/`x86`; stub elsewhere) | External developer console CLI (status, scripts, modules, events, observers, diagnostics, health, session, Lua console) |
| `aika-runtime-mcp` | Windows (`x64`/`x86`; stub elsewhere) | Model Context Protocol (MCP) stdio adapter forwarding tool calls to the runtime IPC |

The default `dinput8.dll` proxy never patches the game executable: dropping `dinput8.dll` + `aika_runtime.dll` next to a *copy* of the client enables it, and deleting the proxy reverts everything. An optional `d3d9p.dll` frame-capture proxy (`tools/deploy/patch_d3d9_import.py`) redirects the `d3d9.dll` import string in a development copy with automatic backup and `--restore`. It is observation/extensibility tooling only - no anti-cheat bypass, no packet manipulation.

```powershell
# build for the 32-bit client
cargo build --target i686-pc-windows-msvc -p aika-runtime -p aika-runtime-proxy --profile runtime --lib
# development runtime + external console
cargo run -p aika-runtime --example dev_runtime
cargo run -p aika-runtime-host -- --pid <pid> status
```

## Documentation

Start at the [Documentation Index](docs/index.md):

- [Getting Started](docs/getting-started.md) — build, configuration, first conversions, Blender workflow
- [Architecture](docs/architecture.md) — crates, pipeline diagram, version profiles
- [Format Specifications](docs/formats/README.md) — `.jit`, `.bin`, `.MS3`, `.bon`, `.msh`, `.an2`, terrain, effects, UI
- [AIKA Runtime (Experimental)](docs/runtime/ARCHITECTURE.md) — in-process runtime, IPC, Lua sandbox, and instrumentation
- [Coverage & Verification Status](docs/status.md) & [Client Verification Matrix](docs/verification.md)
- [Known Limitations](docs/limitations.md) & [Conventions](docs/conventions.md)

## Status

Version 0.1.0. Every supported asset format is decoded and verified against two client versions; see [docs/status.md](docs/status.md) for per-format coverage and test evidence.

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
