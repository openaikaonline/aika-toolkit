# Documentation Index

Complete reference documentation for `aika-toolkit`.

## Guides & Architecture
- [Getting Started](getting-started.md) — installation, configuring your client directory, first conversions, and Blender workflow.
- [Architecture](architecture.md) — workspace crates, data flow, and signature-driven version profiles.
- [Coordinate, UV & Naming Conventions](conventions.md) — Direct3D 9 LH -> glTF 2.0 RH rules and `snake_case` naming.
- [Client Profiles](profiles.md) ([Schema Reference](../profiles/README.md)) — supported client families and signature rules.

## Format Specifications
- [Format Index](formats/README.md)
- [JoyImpact Textures (`.jit`)](formats/jit.md)
- [Binary Data Tables (`.bin`)](formats/table.md)
- [Static Meshes (`.MS3`)](formats/ms3.md)
- [Skeleton Hierarchy (`.bon`)](formats/bon.md)
- [Skinned Meshes (`.msh`)](formats/msh.md)
- [Character Assembly & Equipment Linking](formats/character.md)
- [Skeletal Animations (`.an2`, `An2Chunk.bin`, `AniTable.bin`)](formats/an2.md)
- [Terrain & Map Sectors (`.hgt`, `.akm`, `.att`, `.clr`)](formats/terrain.md)
- [Sector Object Placement (`z*.dat`, `z*.scl`)](formats/zdat.md)
- [Global Navigation Mesh (`NaviMeshData.nvi`)](formats/nvi.md)
- [Visual Effects (`Effect/*.bin`, `JT30` BC7)](formats/effects.md)
- [UI Assets, Icons, Strings & Audio (`UI/*`, `Sound/*`, `Shader/*`)](formats/ui.md)
- [Runtime Asset Pack (`aika-pack.json`, our format)](formats/runtime-pack.md) ([Pack Report](PACK_REPORT.md))

## AIKA Runtime (Experimental)
- [Runtime Architecture](runtime/ARCHITECTURE.md) — in-process extensibility overview and crate layout.
- [Build Guide](runtime/BUILD.md) — building 32-bit DLLs, host CLI, MCP adapter, and proxy smoke tests.
- [Event System](runtime/EVENT_SYSTEM.md) — event bus, catalog, backpressure, and observer registry.
- [Lua Runtime](runtime/LUA_RUNTIME.md) — sandboxed Lua 5.4 host and resource budgets.
- [Module System](runtime/MODULE_SYSTEM.md) — manifests, dependency graph, and hot-reload rollback.
- [Instrumentation](runtime/INSTRUMENTATION.md) — lifecycle, tick, WndProc, UI message, WinINet, D3D9 Present, and Winsock sources.
- [IPC Protocol](runtime/IPC_PROTOCOL.md) & [Developer Console](runtime/DEVELOPER_CONSOLE.md) — named-pipe protocol and `aika-runtime-host`.
- [Integration Status](runtime/INTEGRATION_STATUS.md) & [Baseline](runtime/BASELINE.md) — real-client validation status.

## Verification, Coverage & Reference
- [Coverage & Verification Status](status.md)
- [Client Behavior Verification Matrix](verification.md)
- [Known Limitations](limitations.md)
- [Asset Inventory](inventory.md)
- [Client Version Matrix](versions.md)
- [Research Credits](credits.md)

## Community & Governance
- [Contributing Guide](../CONTRIBUTING.md)
- [Security Policy](../SECURITY.md)
- [Code of Conduct](../CODE_OF_CONDUCT.md)
- [Changelog](../CHANGELOG.md)
