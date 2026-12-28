# Security Policy

## Scope

`aika-toolkit` parses binary files supplied by users (textures, meshes, skeletons, animations, terrain, effects, UI, and encrypted tables). Because parsers may be run on untrusted or malformed binary inputs, memory safety, bounded allocations, and panic-free error handling are security priorities:

- The five asset-pipeline crates (`aika-profile`, `aika-formats`, `aika-ir`, `aika-convert`, `aika-inspect`) are written in safe Rust (`no unsafe`).
- The experimental Windows-only `aika-runtime*` crates (`publish = false`) intentionally use `unsafe` for Win32 FFI, named pipes, and IAT/vtable instrumentation.
- Every parser returns typed errors with file/offset context and is covered by property-based fuzz tests (`proptest`) and `cargo-fuzz` targets.

## Supported Versions

Only the latest release on `main` is actively supported with security fixes.

## Reporting a Vulnerability

Please **do not** report security vulnerabilities (such as denial-of-service panics, unbounded allocations, path traversal during batch extraction, or integer overflows on untrusted inputs) through public GitHub issues.

Instead, use **GitHub Security Advisories** ("Report a vulnerability" on the repository's **Security** tab) and include:

1. A description of the issue and potential impact.
2. Minimal synthetic reproduction steps or a small synthetic reproducer (do **not** attach copyrighted game files).
3. The version / commit hash and target OS.

We aim to acknowledge reports within 72 hours and coordinate a fix and disclosure once resolved.
