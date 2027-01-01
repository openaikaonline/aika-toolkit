# AGENTS.md - aika-toolkit

Shared instructions for AI coding agents (Claude Code, Codex CLI, Antigravity, and others).
Claude Code also reads `CLAUDE.md`, which points here.

## Project

Profile-driven, open-source Rust toolkit (`aika-inspect`, `aika-convert`) that inspects and converts Aika Online client assets into open formats (PNG, glTF 2.0 `.glb`, JSON). **Unofficial** and unaffiliated with the game's publisher or developers. It contains no source game client files, binaries, original textures, or meshes. The preview images under `docs/images/` are renders of game artwork and remain the property of their respective owners; never commit source game assets. Users point the tools at their own client installation. Anti-cheat, protection bypasses, and cracks are out of scope.

## Stack

- Rust, `edition 2021`, resolver 2, toolchain `stable` with `rustfmt` and `clippy` (`rust-toolchain.toml`).
- clap (derive), serde, serde_json, toml, png, encoding_rs, thiserror, tracing.
- Crates: `aika-profile`, `aika-formats`, `aika-ir`, `aika-convert`, `aika-inspect` (plus `fuzz/`, `profiles/`, `tools/`, `tests/`).

## Commands (run before finishing any change)

```bash
cargo build --release
cargo test --workspace          # no client files required
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

Stop and report on the first failure; never bypass a failing check.

## Architecture (`docs/ARCHITECTURE.md`)

Data flow: client files -> `aika-profile` + `aika-formats` -> `aika-ir` -> `aika-convert` (and `aika-inspect` for read-only views).

- `aika-profile`: loads `profiles/*.toml`, resolves `extends`, detects the client family by weighted signatures.
- `aika-formats`: safe, clean-room parsers (`no unsafe`), typed errors carrying file/offset, canonical `snake_case` naming.
- `aika-ir`: version-agnostic intermediate representation; keep parsers decoupled from output formats.
- `aika-convert`: IR -> PNG / glTF / JSON, coordinate conversion, splat baking, parallel batch conversion.
- `aika-inspect`: read-only `list`, `info`, `hex`, `profile`.

### Profile-driven design

- Client differences are **data**, not Rust branches: add `profiles/<id>.toml` (inheriting `profiles/base.toml`) instead of `if` on folder/server names.
- Ambiguous or unknown clients must fail explicitly and require `--profile <id>`. Never guess silently; `aika-inspect profile` reports candidate scores for diagnosis.
- Lookup order for the client directory: `--client-dir`, then `--client <name>`, then `AIKA_CLIENT_DIR`, then `aika.toml` (`default_client`, or the first `[[client]]` entry when it is unset).

## Conventions (`docs/CONVENTIONS.md`) - verified, do not change casually

- D3D9 left-handed -> glTF right-handed: `(x, y, z) -> (x, y, -z)` (normals too).
- Triangle winding flip `(i0, i1, i2) -> (i0, i2, i1)`.
- UV: **no V-flip**.
- Animation keys at 30 FPS, `LINEAR`; bone matrix and animation-key transforms are documented there.
- Terrain heights: `world_y = raw_i16 * 0.1`, `+Y` up.
- Asset-derived user-visible names use `aika_formats::naming::to_snake_case`; preserve originals in glTF extras and `manifest.json` where the exporter provides them. Fixed report names (`assets-coverage.json`, `aika-pack.json`) and `--copy-all` raw paths are exceptions.
- Exported JSON/text: UTF-8 without BOM, LF line endings.
- Document every new format under `docs/FORMATS/` with evidence, not assumptions.

## Workflow

1. Read the relevant crate and its `docs/FORMATS/<format>.md` before changing parsing or conversion.
2. Keep changes scoped; no drive-by refactors.
3. Parsers must stay safe and total: no `unsafe`, return typed errors with file/offset context, never panic on malformed input.
4. Tests must not depend on game files; use synthetic fixtures.
5. Run the full command list above.
6. Never commit secrets or source game assets; only reviewed documentation previews may be checked in.

## Key docs

- `docs/ARCHITECTURE.md`, `docs/CONVENTIONS.md`, `docs/INDEX.md`.
- `docs/FORMATS/` - one file per format.
- `docs/VERIFICATION.md`, `docs/LIMITATIONS.md`, `docs/STATUS.md`, `docs/INVENTORY.md`.
- `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`.
