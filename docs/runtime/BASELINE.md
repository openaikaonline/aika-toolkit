# Phase 0 - Environment Baseline

Recorded when the AIKA Runtime work started on branch `feature/aika-runtime`.

## Toolchain

| Item | Value |
| --- | --- |
| Rust | nightly 1.102.0 (host `x86_64-pc-windows-msvc`) |
| Target added | `i686-pc-windows-msvc` |
| MSVC | Visual Studio 18 Community, MSVC 14.52.37025 (x86 linker available) |
| OS | Windows (win32) |

The i686 target was validated with a compile-and-run smoke test of a
32-bit executable before any runtime code was written.

## Reference client

- Client root: `C:\CBMgames\Data\local-runtime\Client`
- `AIKA.exe` SHA-256: `6c4721273c1387319e31f9b74d7314c66ca017c100173dd5ee34c5ca993cd1b1`
- Matching decompilation: `C:\CBMgames\_decomp\out\AIKA_6c472127\AIKA.c`
- Full per-file SHA-256 manifest of the client tree (28,084 files) was
  generated outside the repository at
  `C:\CBMgames\baseline_sha256_client.csv`. It is not committed because it
  describes a copyrighted game installation, not source code.

## Regression baseline

`cargo test --workspace` on the untouched workspace passed before any
change. The existing crates keep their behaviour for the whole branch.
