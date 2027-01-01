# Getting Started

This guide walks through building `aika-toolkit`, pointing it at your own Aika Online client installation, running your first conversions, and opening the resulting `.glb` files in Blender.

> **Important:** `aika-toolkit` does not ship any game assets, data tables, or binaries. You must supply your own local client directory.

## 1. Install

See the [Install section in README.md](../README.md#install) for prebuilt release binaries (Windows `x86_64`, Linux `x86_64`, macOS `arm64`), SHA-256 verification, and `cargo install --git`.

To build from a local checkout instead (requires the latest stable Rust via `rust-toolchain.toml`):

```bash
git clone https://github.com/openaikaonline/aika-toolkit.git
cd aika-toolkit
cargo build --release --bin aika-inspect --bin aika-convert
```

Verify the installation:

```bash
aika-inspect --version
aika-convert --version
```

- **Blender** *(optional)*: Blender `4.x` / `5.x` for viewing `.glb` exports or running the headless render scripts in `tools/blender/`.

## 2. Configure Your Client Directory

`aika-toolkit` has **no built-in default path**. Provide your client root using any of the following (in precedence order):

1. CLI flag: `--client-dir /path/to/your/client` (the Original client root or the Alternative `Assets/` folder both work)
2. Environment variable: `AIKA_CLIENT_DIR=/path/to/your/client`
3. Local config file: copy `aika.example.toml` to `aika.toml` (git-ignored) and edit `[[client]]`:

```toml
default_client = "main"
output_dir = "out"

[[client]]
name = "main"
path = "/path/to/your/client"
profile = "auto"
```

Verify profile detection before converting:

```bash
aika-inspect profile
```

The Alternative layout stores assets under `Assets/` (`Animations`, `Textures`,
`Meshes`, `Effects`, `Environment`, `Sounds`, `Music`, `Shaders`, `Objects`, `UI`).
The toolkit resolves those folders automatically and falls back to the Original
top-level layout; asset-only clients are detected from the animation tables even
when the old `Nation`/`SL`/`ItemList` files are absent. See
[ASSETS-COVERAGE.md](ASSETS-COVERAGE.md).

## 3. First Conversions

All exports use deterministic `snake_case` filenames under `<output_dir>` (default `out/`) and write a `manifest.json` mapping each exported path back to its original client filename.

```bash
# Decode a single .jit texture to PNG
aika-convert texture Texture/example.jit

# Export encrypted data tables to JSON (with cross-reference checks)
aika-convert table all --check-refs

# Convert a static .MS3 prop to glTF 2.0 (.glb)
aika-convert mesh airship_01

# Assemble a skinned character with animations (.glb)
aika-convert character ch_01 --animations --lock-root

# Export a full map sector (terrain + textures + instanced objects + grass + navmesh)
aika-convert map z010808 --tile-px 16

# Run a parallel, resumable batch conversion of the entire client
aika-convert all --kind textures --kind tables --kind meshes --kind maps --jobs 8 --resume

# 100% asset-tree coverage report, optionally preserving raw-handled files
aika-convert assets --copy-raw
```

## 4. Opening in Blender

1. Open Blender and choose **File -> Import -> glTF 2.0 (.glb/.gltf)**.
2. Select any exported `.glb` (for example `out/characters/ch_01.glb` or `out/maps/z_010808.glb`).
3. Switch viewport shading to **Material Preview** to inspect embedded textures, `MASK`/`BLEND` alpha materials, vertex colors, and armatures.
4. For animated characters, press **Space** in the Timeline or open the **Action Editor** to switch between exported animation clips.

To run the optional headless Blender preview scripts, set `BLENDER_PATH` to your Blender executable:

```bash
"$BLENDER_PATH" --background --python tools/blender/render_m4_filmstrip.py -- \
  --inputs out/animations/samples/<profile>/ch_01.glb \
  --out out/animations/filmstrip_blender.png
```
