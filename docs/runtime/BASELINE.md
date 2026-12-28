# Phase 0 - Environment Baseline

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Recorded when the AIKA Runtime work started on branch `feature/aika-runtime`.

## Toolchain

| Item | Value |
| --- | --- |
| Rust | `stable` (configured via `rust-toolchain.toml`, host `x86_64-pc-windows-msvc`) |
| Target added | `i686-pc-windows-msvc` |
| MSVC | Visual Studio 18 Community, MSVC 14.52.37025 (x86 linker available) |
| OS | Windows (win32) |

The i686 target was validated with a compile-and-run smoke test of a
32-bit executable before any runtime code was written.

## Reference client

- Client root: `<client>` (local development copy, read-only)
- `AIKA.exe` SHA-256: `6c4721273c1387319e31f9b74d7314c66ca017c100173dd5ee34c5ca993cd1b1`
- Matching reference analysis: external static analysis of `AIKA_6c472127`
- Full per-file SHA-256 manifest of the client tree (28,084 files) was
  generated outside the repository. It is not committed because it
  describes a copyrighted game installation, not source code.

## Regression baseline

`cargo test --workspace` on the untouched workspace passed before any
change. The existing crates keep their behaviour for the whole branch.
