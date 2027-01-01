# Getting started

This guide takes you from installation to opening a converted model in Blender. You will need your own local client files; the toolkit does not distribute them.

## 1. Install the tools

Choose a prebuilt archive or install from source using the [README installation instructions](../README.md#1-install). To build a local checkout instead, install stable Rust and run:

```sh
git clone https://github.com/openaikaonline/aika-toolkit.git
cd aika-toolkit
cargo build --release --bin aika-inspect --bin aika-convert
```

The executables are in `target/release/`. Add that directory to `PATH`, or run them from there. Check your installation:

```sh
aika-inspect --version
aika-convert --version
```

Blender is optional and is used below to view `.glb` files.

## 2. Choose a client

Pass the client directory on every run that reads client assets. The toolkit does not read an environment variable or a configuration file for this path:

```sh
aika-inspect --client-dir /path/to/client profile
aika-inspect --client-dir /path/to/client list --summary
```

```powershell
aika-inspect --client-dir 'C:\path\to\client' profile
aika-inspect --client-dir 'C:\path\to\client' list --summary
```

To avoid repeating the path in an interactive shell, keep it in a normal shell variable and pass it explicitly:

```sh
client=/path/to/client
aika-inspect --client-dir "$client" profile
```

```powershell
$client = 'C:\path\to\client'
aika-inspect --client-dir $client profile
```

You can point `--client-dir` to either the original client root or an alternative `Assets/` tree; see [asset layouts](ASSETS-COVERAGE.md).

If detection is ambiguous, inspect the candidates and specify a suitable profile with `--profile`. A profile describes a family of file layouts; it does not guarantee every file in a client is supported. See [client profiles](PROFILES.md).

## 3. Convert an asset

Choose filenames and map sectors that exist in your client:

```sh
# Decode an example texture to PNG.
aika-convert --client-dir /path/to/client texture Texture/example.jit

# List available sectors, then export one of them.
aika-convert --client-dir /path/to/client map list
aika-convert --client-dir /path/to/client map z010808

# Export supported data tables as JSON.
aika-convert --client-dir /path/to/client table all
```

Output normally goes under `out/`. Some commands also write a `manifest.json` that maps exported names to source names. Use `--help` on a command for its output options:

```sh
aika-convert mesh --help
aika-convert character --help
```

To inventory the client without converting it, run `aika-convert assets`. To preserve every traversed regular file, use `aika-convert assets --copy-all` with an output directory disjoint from the asset root (neither inside it nor an ancestor of it). An inventory or raw copy is not the same as a structured export; see [extraction coverage](EXTRACTION-COVERAGE.md).

## 4. Opening in Blender

1. In Blender, select **File → Import → glTF 2.0**.
2. Open an exported `.glb`, such as a file from `out/maps/`.
3. Choose **Material Preview** to inspect textures and materials.
4. For an animated export, use the Timeline or Action Editor to play its clips.

Exports may approximate game rendering, and some fields are still being researched. See [known limitations](LIMITATIONS.md) before relying on visual or data fidelity.

[README](../README.md) · [Documentation home](INDEX.md) · [Format specifications](FORMATS/README.md)
