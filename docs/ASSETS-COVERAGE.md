# Asset Tree Layouts & Coverage Inventory

Use this guide to locate assets in either supported directory layout and understand what the inventory and copy options actually preserve. For decoder gaps, see [extraction coverage](EXTRACTION-COVERAGE.md).

The toolkit reads both client layouts without copying or rewriting the client:

- **Original**: `Ani/`, `Texture/`, `Mesh/`, `Effect/`, `Env/`, `Sound/`, `bgm/`, `Shader/`, `Objects/`, `UI/` at the client root.
- **Alternative**: everything under `Assets/`, with the folders renamed by the distribution.

`--client-dir` may point to the client root (the folder containing `Assets/`)
or directly to the `Assets/` folder. Every path lookup resolves to
`Assets/<target>` when present and falls back to the Original folder otherwise.

| Original folder | Alternative folder under `Assets/` |
| :--- | :--- |
| `Ani` | `Animations` |
| `bgm` | `Music` |
| `Effect` | `Effects` |
| `Env` | `Environment` |
| `Mesh` | `Meshes` |
| `Objects` | `Objects` |
| `Shader` | `Shaders` |
| `Sound` | `Sounds` |
| `Texture` | `Textures` |
| `UI` | `UI` |

The same mapping is used by profile detection. A client without the old
`Nation.bin`, `SL.bin`, `ItemList*.bin` and `SkillData*.bin` files is still
identified from `Assets/Animations/AniTable.bin`, `BoneAniList.bin`,
`An2Chunk.bin` and `ValidIndex.bin`; the current AikaClient resolves to
`header12_suffix11_sl72`. `--profile` remains available as an explicit override.

## Commands on the Alternative layout

```powershell
# all commands accept the client root or the Assets folder directly
aika-convert map list --client-dir <AikaClient>
aika-convert texture <AikaClient>/Assets/Textures/<file>.jit -o out/textures

# inventory report (hashes every file, no conversion)
aika-convert assets --client-dir <AikaClient> -o out/assets

# report + byte-exact preservation of files classified as raw or source
aika-convert assets --client-dir <AikaClient> -o out/assets --copy-raw

# preserve every traversed regular file, regardless of classification
# choose an output directory disjoint from the asset root
aika-convert assets --client-dir <AikaClient> -o out/assets --copy-all

# standalone textures are decoded by the texture command/pipeline
aika-convert texture <AikaClient>/Assets/Environment/<file>.dds -o out/textures
aika-convert texture <AikaClient>/Assets/UI/<file>.tga -o out/textures
aika-convert texture <AikaClient>/Assets/UI/<file>.jit_old -o out/textures
```

`aika-convert assets` writes `assets-coverage.json` with one entry per file
(`path`, `folder`, `extension`, `size`, `sha256`, `handler`, `command`,
`action`). The handlers map to the tool commands; `raw`/`source` are preserved
by `--copy-raw` under `<out>/raw/` and metadata (`vssver.scc`, `desktop.ini`) is
skipped unless `--copy-metadata` is passed. The report is deterministic and
always accounts for every file: `total_files = convert + inventory + copy + skip`.

This is **inventory coverage**, not proof that every file can be decoded,
exported, or recovered from `--copy-raw`. Classification is based on path,
filename and extension; `unclassified = 0` includes the generic raw fallback.
Only `copy` entries are copied by `--copy-raw`, so a file classified as
`convert` is not preserved there even when the named command skips it or only
uses it as input. See [Extraction coverage audit](EXTRACTION-COVERAGE.md) for
reproduced examples and current command limitations.

`--copy-all` instead preserves every regular file traversed under `<out>/raw/`,
including metadata and files classified `convert` or `inventory`. The output
and asset roots must be disjoint. Symbolic links are not traversed. This is a
byte-preserving copy, not structured decoding or semantic field coverage.

For both `Effect/MobEffect.bin` and `Assets/Effects/MobEffect.bin`, the report
lists handler `effect`, command `effects` and action `convert`. The `--copy-raw`
pass skips this table. Run `aika-convert effects` to write `mob_effects.json`.

### Verified result on the reference AikaClient (before MobEffect support)

Reference installation supplied through `--client-dir <client-root>`:

- **28,536 files**, **3,173,630,695 bytes**, **0 unclassified**
- Actions: **27,929 convert**, **65 inventory**, **538 copy**, **4 skip**
- Handlers: texture 12,200; skinned_mesh 6,051; animation 3,213; mesh 2,889;
  audio 2,527; map 853; raw 434; skeleton 151; shader 135; source 34; ui 27;
  effect 11; table 7; metadata 4
- `--copy-raw` preserves 538 files / 115,144,071 bytes under `raw/`
- Typical examples: 12,187 `.jit` + 6 `.dds` + 6 `.tga` + 1 `.jit_old` are
  textures; `.swi` (133), effect `.txt` templates, `.cam`, `.vsh`/`.psh`,
  fonts, cursors, video and unknown UI `.bin` tables are byte-preserved;
  2,474 `Sounds/*.bin` + 53 `Music/*.mp3` are audio; 65 `Shaders/*.bin` are
  inventoried; 3 `vssver.scc` + `desktop.ini` are metadata.

Standalone `.dds` (DXT1/DXT3/DXT5 and DX10 BC7) and `.tga` (types 2/10, 24/32-bit)
are decoded with the same BCn/BC7/TGA kernels used by `.jit`; `.jit_old` is a
normal `.jit` file with a different extension. Files that are not game
decoders (fonts, video, Windows cursors/icons, shader source and effect-editor
templates) are intentionally handled by the raw pass rather than invented
decoders.

## Tests

- `asset_layout` unit tests cover Original and Alternative folders, Alternative files and direct-`Assets` roots.
- `standalone_texture_tests` cover DDS DXT5, TGA and `.jit_old`.
- The `assets` module tests verify `total = convert + inventory + copy + skip`
  and raw-copy behavior, including MobEffect classification in both layouts.
- `cargo test --workspace`, `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets -- -D warnings` pass.
- Real-data checks: 2,742 Environment images decoded (2,736 `.jit` + 6 `.dds`)
  and 224 UI images decoded (217 `.jit` + 6 `.tga` + 1 `.jit_old`) with zero
  failures; 18 `Effect/*.bin` tables audited (all except `An2Info.bin`, handled
  by `table`, and the unparsed `SwingEF.bin`), and one effect exported from the
  Alternative `Assets/` tree.

## Limitations

The `inventory` action means the file is recognised and counted by the shader
inventory, not converted to another format. The `copy` action is byte lossless
but does not decode the file. Decoders for opaque editor/source formats should
only be added when a client consumer and a format specification are available.
