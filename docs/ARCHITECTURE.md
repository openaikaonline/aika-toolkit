# Architecture

Follow the path from a local client file to an open-format export, then use the crate table below to find where a change belongs. For your first conversion, start with [Getting Started](GETTING-STARTED.md).

`aika-toolkit` is organized as a Cargo workspace of five asset-pipeline crates that cleanly separate version detection, binary parsing, version-agnostic intermediate representations, and open-format exporters.

## Workspace Crates

| Crate | Kind | Responsibility |
| :--- | :--- | :--- |
| `aika-profile` | Library | Loads `profiles/*.toml` (built-in + optional user directory), resolves `extends` inheritance, and detects the active client family by weighted file/header signatures. |
| `aika-formats` | Library | Safe, clean-room binary parsers (`no unsafe`, typed errors with file/offset) for `.jit`, `.bin` tables, `.MS3`, `.bon`, `.msh`, `.an2`/`An2Chunk`, `.hgt`/`.akm`/`.att`/`.clr`/`z*.dat`/`z*.scl`/`.nvi`, `Effect/*.bin`, `UI/*`, and canonical `snake_case` naming. |
| `aika-ir` | Library | Version-agnostic Intermediate Representation (`TextureIr`, `StaticMeshIr`, `SkinnedCharacterIr`, `AnimationClipIr`, `SceneIr`, `NavMeshIr`) decoupling parsers from output formats. |
| `aika-convert` | Library + CLI | Converts IR into `PNG`, `glTF 2.0` (`.glb`), and `JSON`; handles coordinate conversion (D3D9 LH -> glTF RH), alpha-mode classification, terrain splat baking, procedural grass, and parallel batch conversion. |
| `aika-inspect` | CLI | Read-only inspection commands (`list`, `info`, `hex`, `profile`) for exploring client trees and debugging version profiles. |

## Data Flow

```mermaid
flowchart LR
    Client["Local Client Files (read-only)"] --> Profile["aika-profile (TOML signatures)"]
    Client --> Formats["aika-formats (safe binary parsers)"]
    Profile --> Formats
    Formats --> IR["aika-ir (version-agnostic IR)"]
    IR --> Convert["aika-convert (LH->RH, glTF/PNG/JSON)"]
    Formats --> Inspect["aika-inspect (list / info / hex / profile)"]
    Convert --> Out["out/ (.glb, .png, .json, manifest.json)"]
```

## Profile-Driven Multi-Version Design

Client generations differ in table header framing (`0` vs `12` bytes), record strides (`ItemList` `448`/`452`/`464` B, `SL.bin` `72`/`304` B), skeleton capacities (`160` vs `260`), `AniTable` slot counts, and string encodings (`cp1252` vs `cp949` fallback). Rather than branching on folder names or server names in Rust code:

- Every client family is declared as data in `profiles/<id>.toml`, inheriting shared defaults from `profiles/base.toml`.
- Detection scores every profile using weighted signatures (`file_exists`, `file_size`, `file_size_multiple_of`, `magic_at`, `table_header_tag`, `ini_key`, `dir_exists`, `file_count`).
- Ambiguous ties or unknown clients make conversion fail explicitly and require `--profile <id>` rather than guessing silently. `aika-inspect profile` prints candidate scores and matching rules for diagnosis.
- Adding support for a new client generation that reuses existing parsers requires only a TOML profile file (or one loaded through `ProfileRegistry::load_with_extra_dir`); a new binary layout still needs a parser.
