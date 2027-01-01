# AGENTS.md - aika-toolkit

Shared instructions for AI coding agents (Claude Code, Codex CLI, Antigravity, and others).
Claude Code also reads `CLAUDE.md`, which points here.

## Project and scope

Profile-driven, open-source Rust toolkit (`aika-inspect`, `aika-convert`) that inspects and converts Aika Online client assets into open formats (PNG, glTF 2.0 `.glb`, JSON). It is **unofficial** and unaffiliated with the game's publisher or developers.

- **Assets:** No source game client files, binaries, original textures, or meshes are included. The reviewed preview images under `docs/images/` are renders of game artwork and remain the property of their respective owners. Never commit source game assets. Users point the tools at their own client installation.
- **Out of scope:** Anti-cheat, protection bypasses, and cracks.

Stack: Rust (`edition 2021`) on the stable toolchain (`rust-toolchain.toml`), with clap, serde/serde_json, toml, png, encoding_rs, thiserror, and tracing.

## Commands

Run these before finishing any change:

```bash
cargo build --release
cargo test --workspace          # asset-free by default
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

Stop and report on the first failure; never bypass a failing check.

Default tests must not depend on game files; use synthetic fixtures. Tests that require a real client must be behind `#[cfg(feature = "real-assets")]` and skip gracefully when no client directory was supplied through `cargo test-real --client-dir <PATH>`.

For Markdown or path-policy changes, also run:

```bash
python tools/check_local_paths.py
python -m unittest discover -s tests -p 'test_local_paths.py'
```

CI additionally checks relative Markdown links, Cargo Deny, and the fuzz build.

## Repository map

Data flow: client files -> `aika-profile` + `aika-formats` -> `aika-ir` -> `aika-convert` (and `aika-inspect` for read-only views).

- `aika-profile`: loads `profiles/*.toml`, resolves `extends`, detects the client family by weighted signatures, and resolves the explicit `--client-dir` selection.
- `aika-formats`: safe, clean-room parsers (`no unsafe`), typed errors carrying file/offset context, and canonical `snake_case` naming.
- `aika-ir`: version-agnostic intermediate representation; keep it decoupled from output formats.
- `aika-convert`: IR -> PNG / glTF / JSON, coordinate conversion, splat baking, effects, UI, audio, and parallel batch conversion.
- `aika-inspect`: read-only `list`, `info`, `hex`, and `profile` commands.

Put binary-layout work in `aika-formats`, format-independent transforms in `aika-ir`, and output or CLI behavior in `aika-convert` or `aika-inspect`.

## Profiles and detection

- Client differences are **data**, not Rust branches. Use `profiles/<id>.toml` (inheriting `profiles/base.toml`) when the difference fits the existing profile schema. A genuinely new binary layout still needs a parser.
- Ambiguous or unknown clients must fail explicitly and require `--profile <id>`. Never guess silently; `aika-inspect profile` reports candidate scores for diagnosis.
- Client-directory selection: `--client-dir` is the only source. There is no environment variable, configuration file, or implicit fallback; use `cargo test-real --client-dir <PATH>` for feature-gated real-assets tests.
- `docs/PROFILES.md` is generated. Do not hand-edit it; regenerate it with `aika-inspect profile --render-docs`.

## Conventions that must not drift

Full details and evidence are in `docs/CONVENTIONS.md`.

- D3D9 left-handed -> glTF right-handed: `(x, y, z) -> (x, y, -z)`, including normals.
- Triangle winding flip: `(i0, i1, i2) -> (i0, i2, i1)`.
- UV: **no V-flip**.
- Animation keys: `30` FPS, `LINEAR`; transforms are documented in `docs/CONVENTIONS.md`.
- Terrain heights: `world_y = raw_i16 * 0.1`, with `+Y` up.
- Asset-derived names use `aika_formats::naming::to_snake_case`. Preserve source names in glTF extras and `manifest.json` where the exporter provides them. Fixed report names (`assets-coverage.json`, `aika-pack.json`) and `--copy-all` raw paths are exceptions.
- Only exporters that use the shared name registry write `manifest.json`; table, map, skeleton, inventory, and pack commands use their own outputs.
- Exported JSON and text are UTF-8 without BOM, with LF line endings.
- Keep compatibility aliases in JSON unless a breaking change is explicit and documented (for example `class_mask`, `mesh_id_equip`, and `set_id` in item tables, and `blend_mode` in mesh-effect JSON).

## Workflow

1. Read this file, the relevant crate, and its `docs/FORMATS/<format>.md` before changing parsing or conversion. Check tests and profiles when the behavior depends on client variants.
2. Keep changes scoped; no drive-by refactors.
3. Parsers must stay safe and total: no `unsafe`, typed errors with file/offset context, and no panic on malformed input.
4. Add synthetic tests for new parsing or conversion behavior. Do not commit game files or client-specific paths.
5. Update code, tests, and current documentation together. `docs/FORMATS/FIELD-AUDIT.md` is a dated historical snapshot; put new findings in the current format pages instead.
6. `docs/STATUS.md` tag columns are literal occurrences in the 14 current format pages. If you add or remove a status tag, recalculate the row and total counts.
7. Run the full check list above. Stage only intended files and preserve work from other sessions.
8. Use Conventional Commits (for example `fix(formats): ...`, `docs(tables): ...`). Do not push or rewrite shared history unless explicitly requested.

## Documentation

- `docs/FORMATS/` contains the current per-format references; `docs/FORMATS/README.md` is the entry point.
- `docs/STATUS.md`, `docs/VERIFICATION.md`, `docs/LIMITATIONS.md`, and `docs/EXTRACTION-COVERAGE.md` record current coverage, observed behavior, and remaining gaps.
- `docs/INVENTORY.md` and `docs/PACK_REPORT.md` are recorded observations from particular clients/runs, not universal guarantees. `CHANGELOG.md` and `docs/FORMATS/FIELD-AUDIT.md` are historical records.
- Write documentation in English. Use blank lines around headings, lists, tables, and fenced blocks; keep GFM tables valid. Avoid indented display math inside list items; use top-level math or a short fenced text block for renderer compatibility.
- Use `<client>/...` placeholders instead of personal machine paths. Relative links must resolve.
- Prefer improving existing documents over adding another top-level Markdown file.
- Assets policy: reviewed documentation previews under `docs/images/` are the only client-derived images allowed in the repository; do not add new ones without review.

## FPS handling

`aika-convert` uses `AN2_DEFAULT_FPS` (`30.0`) by default and honors explicit `--fps` values. Across the five inspected client decompilations, `BoneAniList + 0x4AC` is read only as a zero/nonzero action-timing flag: for the parameter range `5..=8`, a nonzero value scales a computed timer by `0.6`. It is not a numeric `ms_per_subframe`. Do not reintroduce the old numeric FPS heuristic.
