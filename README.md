<div align="center">

# aika-toolkit

**Inspect, explore, and convert Aika Online client assets.**

Turn textures, models, animations, maps, and data into open formats you can explore with Blender and other tools.

[Get started](#get-started) · [What you can do](#what-you-can-do) · [Documentation](#documentation) · [Contributing](CONTRIBUTING.md)

[![CI](https://github.com/openaikaonline/aika-toolkit/actions/workflows/ci.yml/badge.svg)](https://github.com/openaikaonline/aika-toolkit/actions/workflows/ci.yml)
[![Rust: stable](https://img.shields.io/badge/rust-stable-orange.svg)](rust-toolchain.toml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

</div>

![A map sector exported with aika-toolkit and rendered in Blender](docs/images/decoded-map.png)

<div align="center"><sub>A map sector exported to glTF and rendered in Blender.</sub></div>

## From game files to open formats

`aika-toolkit` is a Rust command-line toolkit for examining Aika Online client files and exporting their contents. Use **`aika-inspect`** to explore files and detect a client profile, and **`aika-convert`** to produce PNG, glTF 2.0 (`.glb`), JSON, and other outputs.

<table>
  <tr>
    <td align="center"><img src="docs/images/decoded-mesh.png" alt="A stone tower exported from a static mesh and rendered in Blender"><br><strong>Static meshes</strong> · MS3 → glTF</td>
    <td align="center"><img src="docs/images/decoded-character.png" alt="A skinned creature exported and rendered in Blender"><br><strong>Skinned models</strong> · MSH + BON → glTF</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/decoded-wraith.png" alt="A hooded, robed creature with chains exported and rendered in Blender"><br><strong>Hooded wraith</strong> · MSH + BON → glTF</td>
    <td align="center"><img src="docs/images/decoded-winged-demon.png" alt="A winged demon exported and rendered in Blender"><br><strong>Winged demon</strong> · MSH + BON → glTF</td>
  </tr>
</table>

The previews above were rendered in Blender from toolkit exports. They show game artwork, which belongs to its respective owners. Source client files are not included; supply your own client installation. This is an unofficial project and is not affiliated with the game's publisher or developers.

## What you can do

| Explore | Typical inputs | Export or inspect |
| --- | --- | --- |
| **Textures** | `.jit`, `.dds`, `.tga` | PNG images and contact sheets |
| **Models** | `.MS3`, `.msh`, `.bon` | Static meshes and skinned models as `.glb` |
| **Animations** | `.an2`, animation tables | Animated glTF and event data |
| **Maps** | Terrain, placement and navigation files | Map sectors as `.glb`, images and JSON |
| **Data and effects** | Client tables and effect files | Structured JSON and selected effect previews |
| **UI and audio** | UI atlases, strings, scenes and sound files | Images, JSON, and supported audio |
| **Asset inventory** | Original client folders or an alternative `Assets/` tree | Inventory reports and optional byte-for-byte copies |

Coverage depends on the client profile, file variant, and exporter. Some fields remain unidentified, scene layouts may use a partial scan, and not every inventoried file has a structured decoder. See [extraction coverage](docs/EXTRACTION-COVERAGE.md), [known limitations](docs/LIMITATIONS.md), and the [field audit](docs/FORMATS/FIELD-AUDIT.md) for details.

## Get started

### 1. Install

Download the archive for your platform from [GitHub Releases](https://github.com/openaikaonline/aika-toolkit/releases/latest), extract it, and add the two executables to your `PATH`.

Or install from source with [Rust](https://www.rust-lang.org/tools/install):

```sh
cargo install --git https://github.com/openaikaonline/aika-toolkit aika-inspect aika-convert
```

Check that both commands are available:

```sh
aika-inspect --version
aika-convert --version
```

### 2. Select your client

Pass the client directory on every run that reads client assets:

```sh
aika-inspect --client-dir /path/to/client profile
aika-inspect --client-dir /path/to/client list --summary
```

```powershell
aika-inspect --client-dir 'C:\path\to\client' profile
aika-inspect --client-dir 'C:\path\to\client' list --summary
```

There is no environment variable or configuration-file fallback. To avoid repeating the path in an interactive shell, keep it in a normal shell variable and pass it explicitly:

```sh
client=/path/to/client
aika-inspect --client-dir "$client" profile
```

```powershell
$client = 'C:\path\to\client'
aika-inspect --client-dir $client profile
```

`--client-dir` accepts either the Original client root or an Alternative `Assets/` tree; see [asset layouts](docs/ASSETS-COVERAGE.md). If profile detection is ambiguous, select a profile explicitly with `--profile` after checking the reported candidates.

### 3. Make your first exports

```sh
# Replace the example filename with a texture in your client.
aika-convert --client-dir /path/to/client texture Texture/example.jit

# List map sectors, then export one available sector.
aika-convert --client-dir /path/to/client map list
aika-convert --client-dir /path/to/client map z010808

# Export supported tables as JSON.
aika-convert --client-dir /path/to/client table all
```

By default, output goes under `out/`. To inspect a model or map, open Blender and choose **File → Import → glTF 2.0**, then select the exported `.glb`. Switch to Material Preview to see textures. The [Blender guide](docs/GETTING-STARTED.md#4-opening-in-blender) has more detail.

<details>
<summary><strong>More commands</strong></summary>

```sh
# Inspect a single file.
aika-inspect --client-dir /path/to/client info Texture/example.jit

# Assemble a character with animations (choose a target in your client).
aika-convert --client-dir /path/to/client character ch_01 --animations --lock-root

# Export UI assets or effect tables.
aika-convert --client-dir /path/to/client ui
aika-convert --client-dir /path/to/client effects

# Inventory files; optionally preserve all regular files in a separate output directory.
aika-convert --client-dir /path/to/client assets
aika-convert --client-dir /path/to/client assets --copy-all --out out/assets-backup
```

Run `aika-convert --help` or `aika-inspect --help` to see every command, and add `--help` after a command for its options. Inventory and raw copies preserve or classify files; they do not imply that every file has been decoded.

</details>

## Documentation

- **[Getting Started](docs/GETTING-STARTED.md)** — client selection, conversion, and Blender.
- **[Format specifications](docs/FORMATS/README.md)** — layouts, field evidence, and format-specific notes.
- **[Extraction coverage](docs/EXTRACTION-COVERAGE.md)** and **[limitations](docs/LIMITATIONS.md)** — what is exported and what remains uncertain.
- **[Profiles](docs/PROFILES.md)** and **[architecture](docs/ARCHITECTURE.md)** — client variants and how the toolkit is organized.
- **[Documentation index](docs/INDEX.md)** — all guides, references, and verification reports.

## Development

Build and run the asset-free workspace tests with stable Rust:

```sh
cargo build --release
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

Run the feature-gated real-assets golden tests through the wrapper, which accepts the client directory as a parameter:

```sh
cargo test-real --client-dir /path/to/client
```

Read the [contribution guide](CONTRIBUTING.md) before submitting changes. Please do not include client files or local machine paths in contributions.

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Game names and artwork are the property of their respective owners.
