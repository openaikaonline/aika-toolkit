# aika-toolkit

> **Unofficial project.** Not affiliated with, endorsed by, or sponsored by the game's publisher or developers. Game names are trademarks of their owners.

A profile-driven, open-source Rust toolkit (`aika-inspect` and `aika-convert`) for inspecting and converting Aika Online client assets into open formats (`PNG`, `glTF 2.0` `.glb`, `JSON`) ready for Blender and modern engines.

> **No game assets included:** This repository contains **zero** game files, binaries, textures, meshes, or copyrighted data. You must point the tools at your own local client installation. Intended strictly for educational, preservation, and interoperability use; anti-cheat, protection bypasses, and cracks are out of scope.

## Features

| Area | Input Formats | Output Formats | Coverage |
| :--- | :--- | :--- | :--- |
| **Textures** | `.jit` (`JT31`/`JT41` BC1, `JT33` BC2, `JT35` BC3, `JT30` BC7, `JT20` TGA) | `PNG` | `100%` of valid `.jit` files (`1` upstream corrupt `JT3\0` rejected cleanly) |
| **Data Tables** | Encrypted & raw `.bin` (12 tables, CP1252 / CP949 per profile) | `JSON` | `100%` checksum & round-trip verified |
| **Static Meshes** | `.MS3` (all 6 observed vertex layouts, multi-chunk, lightmap UVs) | `glTF 2.0` (`.glb`) | `100%` parsed & validated in Blender |
| **Characters & Armor** | `.bon` skeletons + `.msh` skinned meshes + `ItemList` linking | `glTF 2.0` (`.glb`) | `100%` of shipped `.bon`/`.msh`, bind-pose verified |
| **Animations** | `.an2` (v2 & v3), `An2Chunk.bin`, `AniTable.bin`, events & trails | `glTF 2.0` (`.glb`) + `JSON` | `100%` loose & packed clips, `--fps` & `--lock-root` |
| **World Maps** | `.hgt`, `.akm`, `.att`, `.clr`, `z*.dat`, `z*.scl`, `NaviMeshData.nvi` | `glTF 2.0` (`.glb`) + `PNG` + `JSON` | `100%` of sectors, baked splats (`--tile-px`), procedural `GR*` grass |
| **Visual Effects** | `Effect/*.bin` (`Mesh`, `Bill`, `Decal`, `Tail`, `Part`, `Skill`) | `JSON` + `glTF 2.0` (`.glb`) | `100%` structural decode + curve exports |
| **UI & Audio** | `ItemIcons*.jit`, `strdef*.bin`, UI scenes, `Sound/*.bin` | `PNG`, `JSON`, `MP3`/`WAV` | `100%` item icon coverage (`17,325` / `15,978`) |

## Quickstart

Tracks the latest stable Rust (configured via `rust-toolchain.toml`).

```bash
# Build release binaries
cargo build --release --bin aika-inspect --bin aika-convert

# Configure your local client directory (flag, env var, or git-ignored aika.toml)
cp aika.example.toml aika.toml
export AIKA_CLIENT_DIR=/path/to/your/client

# Inspect detected client profile
./target/release/aika-inspect profile

# Convert assets
./target/release/aika-convert texture Texture/example.jit
./target/release/aika-convert table all --check-refs
./target/release/aika-convert mesh airship_01
./target/release/aika-convert character ch_01 --animations --lock-root
./target/release/aika-convert map z010808 --tile-px 16
./target/release/aika-convert all --kind textures --kind tables --kind meshes --jobs 8 --resume
```

Run asset-free unit and property tests (no client files required):

```bash
cargo test --workspace
```

Run optional golden SHA-256 verification against your own client:

```bash
AIKA_CLIENT_DIR=/path/to/your/client cargo test --workspace --features aika-convert/real-assets,aika-inspect/real-assets
```

## Documentation

Start at the [Documentation Index](docs/index.md):

- [Getting Started](docs/getting-started.md) — build, configuration, first conversions, Blender workflow
- [Architecture](docs/architecture.md) — crates, pipeline diagram, version profiles
- [Format Specifications](docs/formats/README.md) — `.jit`, `.bin`, `.MS3`, `.bon`, `.msh`, `.an2`, terrain, effects, UI
- [Coverage & Verification Status](docs/status.md) & [Client Verification Matrix](docs/verification.md)
- [Known Limitations](docs/limitations.md) & [Conventions](docs/conventions.md)

## Status

Phase 1 (client asset inspection, decoding, open-format conversion, and multi-version profile support) is complete (`v0.1.0`) with zero `[UNKNOWN]`/`[HYPOTHESIS]` format fields remaining. See [docs/status.md](docs/status.md) for full metrics.

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
