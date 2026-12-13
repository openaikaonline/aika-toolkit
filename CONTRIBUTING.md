# Contributing to `aika-toolkit`

Thank you for your interest in contributing! Please follow these rules so the repository remains clean, legal, and reproducible.

## Strict Rules

1. **Never commit game assets or proprietary binaries.** Do not attach `.jit`, `.msh`, `.MS3`, `.bon`, `.an2`, `.akm`, `.hgt`, `.att`, `.clr`, `.nvi`, `.bin`, `.dat`, or converted images to commits, tests, or issues.
2. **Never commit local machine paths.** Keep `aika.toml` local (it is gitignored). Use `<client>/...` placeholders in documentation.
3. **Clean-room implementations only.** Parsers must be written in Rust from documented format specifications—do not copy code from third-party tools.
4. **In-scope formats only.** Contributions must stay strictly within game asset formats (textures, meshes, skeletons, animations, terrain, effects, and static data tables).
5. **Confidence labels in docs.** Tag format findings in `docs/` as `[CONFIRMED]`, `[HYPOTHESIS]`, or `[UNKNOWN]`.
6. **English everywhere.** Keep all code, comments, CLI output, errors, tests, and documentation in English.

## Tests & CI Checks

`aika-toolkit` tracks the latest stable Rust (configured via `rust-toolchain.toml`).

Unit tests must generate synthetic byte buffers in-memory so CI runs without game assets. Tests that inspect a real client installation must be gated behind `#[cfg(feature = "real-assets")]` and skip gracefully when `AIKA_CLIENT_DIR` / `aika.toml` is unset.

Before opening a pull request, run:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
