# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-28

### Added
- **CLI binaries (`aika-inspect`, `aika-convert`)** for inspecting and converting Aika Online client assets into open formats (`PNG`, `glTF 2.0` `.glb`, `JSON`).
- **Signature-detected TOML version profiles** (`profiles/*.toml`) supporting multiple client generations with zero hardcoded paths or region names, plus `aika.toml` `output_dir` and `profile` configuration.
- **Texture decoder (`.jit` -> PNG)**: pure-Rust decoders for `JT31`/`JT41` (BC1), `JT33` (BC2), `JT35`/`JT45` (BC3), `JT30` (DX10 BC7), and `JT20` (footerless 24/32-bit raw & RLE TGA).
- **Binary data table exporter (`.bin` -> JSON)**: container unwrapping, positional ciphers, checksum verification (with `--warn-checksum` for modified clients), profile-driven CP1252/CP949 string decoding, and cross-reference auditing for 12 core tables.
- **Static mesh converter (`.MS3` -> glTF 2.0 `.glb`)**: all 6 observed vertex layouts, Direct3D 9 LH -> glTF RH coordinate/winding conversion, automatic texture resolution, alpha-histogram material classification, and `DXT5` specular alpha `metallicRoughnessTexture` export.
- **Skeleton & skinned character converter (`.bon` + `.msh` -> glTF 2.0 `.glb`)**: full armature hierarchy, inverse bind matrices, multi-part character assembly, player armor resolution across all tiers/slots, and `.msh` `doubleSided` / `alphaMode` export.
- **Skeletal animation converter (`.an2` v2/v3 & `An2Chunk.bin` -> glTF 2.0 `.glb`)**: local-to-parent keyframe conversion, event & weapon-trail metadata export, `--fps` (with per-skeleton `BoneAniList` speed overrides), and `--lock-root`.
- **World map & terrain converter (`Env/*` -> glTF 2.0 `.glb` + PNG + JSON)**: `.hgt`/`.akm` terrain grids with baked two-layer + Layer-2 `TTile` splat textures (`--tile-px`, UV rotations, tile feathering), `.clr` vertex lightmaps, `.att` bitmask exports, `z*.dat` instanced props, `z*.scl` water-plane scale overrides, `TR`/`FL` multi-part trees, procedural `GR*` grass billboards, and `NaviMeshData.nvi` navigation meshes.
- **Visual effects, UI, & audio tools**: full JSON decoders for `MeshEffects`, `BillEffect`, `DecalEffect`, `TailEffect`, `PartEffect`, and `SkillEffect`; `.glb` exports for mesh/billboard effects; `UI/ItemIcons*` atlas cropping, `strdef` strings, UI scene layouts, and audio extraction.
- **Parallel resumable batch & pack conversion** (`aika-convert all --jobs N --resume`, `aika-convert convert`) with deterministic `snake_case` naming and `manifest.json` / `aika-pack.json` mappings.
- **Experimental Windows 32-bit in-process runtime (`aika-runtime*`, `publish = false`)**: event bus, Lua 5.4 sandbox, named-pipe IPC, `aika-runtime-host`, `aika-runtime-mcp`, and reversible `dinput8.dll` / optional `d3d9p.dll` proxies.
- **Optional headless Blender render scripts** (`tools/blender/`) driven by `BLENDER_PATH`.
