# Contributing to aika-toolkit

Thanks for helping improve the toolkit. Fixes, documentation, and carefully supported format findings are welcome. Start with the [architecture](docs/ARCHITECTURE.md) and the relevant [format reference](docs/FORMATS/README.md), then keep your change focused on the problem you are solving.

## Before you start

- **Keep game files private.** Do not commit source game assets or proprietary binaries, or attach `.jit`, `.msh`, `.MS3`, `.bon`, `.an2`, `.akm`, `.hgt`, `.att`, `.clr`, `.nvi`, `.bin`, `.dat`, or converted images to commits, tests, or issues. The reviewed documentation previews under `docs/images/` are the only exception; do not add new client-derived images without review.
- **Keep machine paths private.** Leave machine-specific paths out of the repository and use `<client>/...` placeholders in documentation.
- **Use clean-room implementations.** Write parsers in Rust from documented format specifications; do not copy code from third-party tools.
- **Stay within the project scope.** Contributions should concern game asset formats, including textures, models, skeletons, animation, terrain, effects, and static tables.
- **Show the evidence.** Label format findings `[CONFIRMED]`, `[HYPOTHESIS]`, or `[UNKNOWN]`, and distinguish observed bytes from unverified meanings.
- **Write in English.** This applies to code, comments, CLI output, errors, tests, and documentation.

## Build and test

The workspace uses stable Rust. Tests should use synthetic data and run without a client installation. Tests that require a real client must use `#[cfg(feature = "real-assets")]` and read the client directory from the test-only handoff supplied by `cargo test-real --client-dir <PATH>`, skipping when it is absent. There is no user-facing environment variable or configuration file for the client path.

Run these checks before submitting a change:

```sh
cargo build --release
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

Run the real-assets checks with `cargo test-real --client-dir /path/to/client`; add `--update-goldens` to refresh golden hashes.

## Open a pull request

Describe the problem, the change, and how you verified it. Update the relevant format or profile documentation when behavior changes, and include only synthetic examples in the report. For a security issue, follow the private reporting instructions in the [security policy](SECURITY.md).
