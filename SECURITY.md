# Security Policy

## Scope

`aika-toolkit` parses binary files supplied by users (textures, meshes, skeletons, animations, terrain, effects, UI, and encrypted tables). Because parsers may be run on untrusted or malformed binary inputs, memory safety, bounded allocations, and panic-free error handling are security priorities:

- The five asset-pipeline crates (`aika-profile`, `aika-formats`, `aika-ir`, `aika-convert`, `aika-inspect`) are written in safe Rust (`no unsafe`).
- Parsers use typed errors, and property-based tests (`proptest`) and `cargo-fuzz` targets exercise supported inputs. Coverage varies by parser; these tests do not prove the absence of vulnerabilities.

## Supported Versions

Only the latest release on `main` is actively supported with security fixes.

## Reporting a Vulnerability

Please **do not** report security vulnerabilities (such as denial-of-service panics, unbounded allocations, path traversal during batch extraction, or integer overflows on untrusted inputs) through public GitHub issues.

Instead, use **GitHub Security Advisories** ("Report a vulnerability" on the repository's **Security** tab) and include:

1. A description of the issue and potential impact.
2. Minimal synthetic reproduction steps or a small synthetic reproducer (do **not** attach copyrighted game files).
3. The version / commit hash and target OS.

We aim to acknowledge reports within 72 hours and coordinate a fix and disclosure once resolved.
