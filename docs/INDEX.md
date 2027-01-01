# Documentation Index

Complete reference documentation for `aika-toolkit`.

## Guides & Architecture
- [Getting Started](GETTING-STARTED.md) — installation, configuring your client directory, first conversions, and Blender workflow.
- [Architecture](ARCHITECTURE.md) — workspace crates, data flow, and signature-driven version profiles.
- [Coordinate, UV & Naming Conventions](CONVENTIONS.md) — Direct3D 9 LH -> glTF 2.0 RH rules and `snake_case` naming.
- [Client Profiles](PROFILES.md) ([Schema Reference](../profiles/README.md)) — supported client families and signature rules.

## Format Specifications
- [Format Index](FORMATS/README.md)
- [JoyImpact Textures (`.jit`)](FORMATS/JIT.md)
- [Binary Data Tables (`.bin`)](FORMATS/TABLE.md)
- [Static Meshes (`.MS3`)](FORMATS/MS3.md)
- [Skeleton Hierarchy (`.bon`)](FORMATS/BON.md)
- [Skinned Meshes (`.msh`)](FORMATS/MSH.md)
- [Character Assembly & Equipment Linking](FORMATS/CHARACTER.md)
- [Skeletal Animations (`.an2`, `An2Chunk.bin`, `AniTable.bin`)](FORMATS/AN2.md)
- [Terrain & Map Sectors (`.hgt`, `.akm`, `.att`, `.clr`)](FORMATS/TERRAIN.md)
- [Sector Object Placement (`z*.dat`, `z*.scl`)](FORMATS/ZDAT.md)
- [Global Navigation Mesh (`NaviMeshData.nvi`)](FORMATS/NVI.md)
- [Visual Effects (`Effect/*.bin`, `JT30` BC7)](FORMATS/EFFECTS.md)
- [UI Assets, Icons, Strings & Audio (`UI/*`, `Sound/*`, `Shader/*`)](FORMATS/UI.md)
- [Runtime Asset Pack (`aika-pack.json`, our format)](FORMATS/RUNTIME-PACK.md) ([Pack Report](PACK_REPORT.md))

## Verification, Coverage & Reference
- [Coverage & Verification Status](STATUS.md)
- [Client Behavior Verification Matrix](VERIFICATION.md)
- [Field Audit — every struct and Aika-sourced field](FORMATS/FIELD-AUDIT.md)
- [Asset Tree Layouts & Coverage Inventory](ASSETS-COVERAGE.md)
- [Extraction Coverage Audit](EXTRACTION-COVERAGE.md)
- [Known Limitations](LIMITATIONS.md)
- [Asset Inventory](INVENTORY.md)
- [Client Version Matrix](VERSIONS.md)
- [Research Credits](CREDITS.md)

## Community & Governance
- [Contributing Guide](../CONTRIBUTING.md)
- [Security Policy](../SECURITY.md)
- [Code of Conduct](../CODE_OF_CONDUCT.md)
- [Changelog](../CHANGELOG.md)
