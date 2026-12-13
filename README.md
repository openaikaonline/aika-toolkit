# aika-rs

Unofficial project. Not affiliated with, endorsed by, or sponsored by the game's publisher or developers. Game names are trademarks of their owners.

Open-source Rust toolkit for inspecting and converting Aika Online game assets into open, standard formats (`PNG`, `glTF 2.0`, `JSON`), designed with data-driven multi-version client profiles.

## Legal & Scope Notice

- **No game assets or binaries are distributed in this repository.** You must supply your own legitimately obtained game client installation to run conversions or `real-assets` verification tests.
- **Educational & interoperability purpose only.** This project focuses strictly on reading and converting client asset formats (textures, meshes, skeletons, animations, terrain, and static data tables) for inspection, preservation, and open-engine interoperability (such as Blender and Bevy).
- All parsers are clean-room Rust implementations written from documented binary format specifications.

## Workspace Architecture

| Crate | Purpose |
| :--- | :--- |
| `aika-profile` | Client directory configuration (`--client-dir`, `AIKA_CLIENT_DIR`, `aika.toml`) and data-driven TOML version profiles (`profiles/*.toml`). |
| `aika-formats` | Pure-Rust binary format parsers, header probes, entropy analysis, and decoders (`.jit` BC1/BC2/BC3 + TGA, `.bin` data tables & ciphers). |
| `aika-ir` | Version-agnostic Intermediate Representation (`TextureIr`, `MeshIr`, `SkeletonIr`, `AnimationIr`). |
| `aika-convert` | Conversion library and `aika-convert` CLI exporting to open formats (`PNG`, `glTF 2.0`, `JSON`) under `out/`. |
| `aika-inspect` | Read-only `aika-inspect` CLI (`list`, `info`, `hex`) for inspecting asset files and detecting client profiles. |

## Configuration

Client paths are **never** hardcoded. Configure your client directory using one of the following methods (in precedence order):

1. CLI flag: `--client-dir /path/to/your/client`
2. Environment variable: `AIKA_CLIENT_DIR=/path/to/your/client`
3. Local `aika.toml` (gitignored): copy `aika.example.toml` to `aika.toml` and fill in one or more `[[client]]` entries.

```toml
default_client = "primary"

[[client]]
name = "primary"
path = "/path/to/your/game/client"
```

## Quickstart

```bash
# Run all asset-free unit tests (same as CI)
cargo test --workspace

# Inspect a client directory and print weighted signature scores for profile detection
cargo run --bin aika-inspect -- --client-dir /path/to/client profile

# Show the fully resolved (post-extends) values of a profile
cargo run --bin aika-inspect -- profile --explain header12_suffix6_sl304

# Summarize files, sizes, entropy, and magic bytes in a subdirectory
cargo run --bin aika-inspect -- list /path/to/client/Texture --summary

# Dump raw header bytes of an asset
cargo run --bin aika-inspect -- hex /path/to/client/UI/1024load.jit --offset 0 --len 64

# Convert a single .jit texture or an entire folder to PNG (defaults to out/textures/)
cargo run --release --bin aika-convert -- texture /path/to/client/UI/1024load.jit
cargo run --release --bin aika-convert -- texture /path/to/client/UI --out out/textures/ui

# Audit decode success rates across a full client without writing PNGs
cargo run --release --bin aika-convert -- texture /path/to/client --dry-run

# Export a single binary table or all 12 tables to JSON (with cross-reference check)
cargo run --release --bin aika-convert -- --client-dir /path/to/client table item_list
cargo run --release --bin aika-convert -- --client-dir /path/to/client table all --check-refs

# Convert a static .MS3 mesh (by file, folder, name, or MeshList ID) to glTF 2.0 (.glb)
cargo run --release --bin aika-convert -- --client-dir /path/to/client mesh airship01
cargo run --release --bin aika-convert -- --client-dir /path/to/client mesh --dry-run --report-json out/meshes/report.json

# Export a skeleton (.bon) or assembled skinned character/mob/item (.bon + .msh) to glTF 2.0 (.glb)
cargo run --release --bin aika-convert -- --client-dir /path/to/client skeleton CH01
cargo run --release --bin aika-convert -- --client-dir /path/to/client character CH01 --test-deform
cargo run --release --bin aika-convert -- --client-dir /path/to/client character CH01 --animations
cargo run --release --bin aika-convert -- --client-dir /path/to/client animation MT05 --all --lock-root
cargo run --release --bin aika-convert -- --client-dir /path/to/client skin-audit
cargo run --release --bin aika-convert -- --client-dir /path/to/client an2-audit

# Optional: render animated .glb clips in headless Blender (requires BLENDER_PATH env var)
"$BLENDER_PATH" --background --python tools/blender/render_m4_filmstrip.py -- \
  --inputs out/animations/samples/<profile>/CH01.glb --out out/animations/filmstrip_blender_m4.png

# Inspect, audit, and export world map sectors (Env/* -> glTF 2.0 + PNG + JSON)
cargo run --release --bin aika-convert -- --client-dir /path/to/client map list
cargo run --release --bin aika-convert -- --client-dir /path/to/client map z010408
cargo run --release --bin aika-convert -- --client-dir /path/to/client map-sheet --out out/maps/world_map_sheet.png
cargo run --release --bin aika-convert -- --client-dir /path/to/client map-audit

# Optional: render map sectors (Top | Iso | Low-Angle) + hero render in headless Blender
"$BLENDER_PATH" --background --python tools/blender/render_m5_maps.py -- \
  --inputs out/maps/samples/<profile>/z010408.glb --out out/maps/contact_sheet_m5_blender.png

# Audit and export visual effects (Effect/*.bin -> JSON + .glb) and UI assets (UI/* -> PNG + JSON)
cargo run --release --bin aika-convert -- --client-dir /path/to/client effects --limit 30
cargo run --release --bin aika-convert -- --client-dir /path/to/client ui --out out/ui
cargo run --release --bin aika-convert -- --client-dir /path/to/client audio --dry-run

# Parallel, resumable full-client batch conversion
cargo run --release --bin aika-convert -- --client-dir /path/to/client all \
  --kind textures --kind tables --kind meshes --kind maps --jobs 8 --resume

# Run optional golden SHA-256 verification against your own client
AIKA_CLIENT_DIR=/path/to/client cargo test --workspace --features real-assets
```

## Documentation

- [Phase 1 Coverage & Verification Status](docs/status.md)
- [Client Behavior Verification Matrix](docs/verification.md)
- [Asset Format Index](docs/formats/README.md)
- [Known Limitations](docs/limitations.md)
- [Asset Inventory](docs/inventory.md)
- [Client Version Matrix](docs/versions.md)
- [Generated Client Profiles](docs/profiles.md) ([Schema](profiles/README.md))
- [Coordinate & UV Conventions](docs/conventions.md)
- [JoyImpact Texture (`.jit`) Format](docs/formats/jit.md)
- [Binary Data Tables (`.bin`) Format](docs/formats/table.md)
- [Static Mesh (`.MS3`) Format](docs/formats/ms3.md)
- [Skeleton Hierarchy (`.bon`) Format](docs/formats/bon.md)
- [Skinned Mesh (`.msh`) Format](docs/formats/msh.md)
- [Skeletal Animation (`.an2`) Format](docs/formats/an2.md)
- [Character Assembly & Linking](docs/formats/character.md)
- [Terrain & Sector Formats (`.hgt`/`.akm`/`.att`/`.clr`)](docs/formats/terrain.md)
- [Sector Object Placement (`z*.dat`)](docs/formats/zdat.md)
- [Global Navigation Mesh (`NaviMeshData.nvi`)](docs/formats/nvi.md)
- [Visual Effects (`Effect/*.bin`, `JT30` BC7)](docs/formats/effects.md)
- [UI Assets, Icons, Strings & Audio (`UI/*`, `Sound/*`)](docs/formats/ui.md)
- [Research Credits](docs/credits.md)

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.
