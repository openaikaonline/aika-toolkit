# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `aika-xtask` and the `cargo test-real --client-dir <PATH>` alias to run the feature-gated real-assets golden tests with an explicit client directory; `--update-goldens` refreshes golden hashes.

### Changed

- **Breaking (CLI)**: `--client-dir` is now the only way to select the client directory. For commands that access client assets, pass it on every run. Default output paths no longer come from configuration and always use `out/`, and additional profile directories are no longer configurable from the CLI.
- Updated the workspace crates, the fuzz crate, and the rustfmt configuration to Rust edition 2024.

### Removed

- **Breaking (CLI and library)**: removed `AIKA_CLIENT_DIR`, `aika.toml` discovery, `aika.example.toml`, the `--client` and `--config` flags, and the `aika-profile` items `ClientConfig`, `ConfiguredClient`, `CONFIG_FILE_NAME`, `ENV_CLIENT_DIR`, and `resolve_client_dir`. `resolve_client` now takes only the explicit directory option and returns `MissingClientDir` otherwise.

## [0.2.0] - 2027-01-01

### Added

- Export full parsed MeshEffects and BillEffect tables and register all eight effect-table JSON exports. `assets --copy-all` preserves traversed regular files regardless of inventory classification.
- Export the ItemList equipment slot mask at `0x14C` as `equipment_slot_mask`. Rust callers must rename `ItemRecord.class_bitmask` to `equipment_slot_mask`. The table CLI keeps `class_bitmask` as a JSON alias.
- Export the SetItem, PackItem, RandItem, MapAtt01, ZoneConnect01, and SetitemEffect tables through `aika-convert table` and `table all`; fixed-layout exporters reject truncated records and validate the 256-cell map and zone grids.
- `aika-convert assets`: deterministic per-file coverage report for the asset tree (handler, command, action, size, SHA-256) and optional byte-exact preservation of raw-handled files with `--copy-raw`.
- Support for the Alternative `Assets/` layout in every command and in profile detection (including asset-only clients without the old tables), with fallback to the Original top-level folders. `--client-dir` accepts either the client root or the `Assets/` folder itself.
- Standalone `.dds` (DXT1/3/5 and DX10 BC7), `.tga` and `.jit_old` textures are accepted by `aika-convert texture` and the texture batch pipeline.

### Changed

- Corrected Rust API field names: `ItemRecord.class_requirement`, `skin_index`, `tint_id`, `MeshEffectRecord.use_direction`, and `AkmEnvironmentFooter.sky_texture_id`. The item-table CLI JSON keeps the old item names as aliases; mesh-effect JSON retains the old `blend_mode` alias. Direct Rust callers must update field accesses and struct literals. ItemList JSON hashes change and real-asset golden fixtures need regeneration.
- Removed the misleading reference check between item skin indices and the static object mesh list.
- Added the field-level audit in `docs/FORMATS/FIELD-AUDIT.md` (91 format structs / 591 fields plus 88 derived structs) and marked historical/misleading field names in the format docs and code comments.
- **Breaking (`Effect/*` JSON)**: `MeshEffectRecord`, `BillEffectRecord`, `DecalEffectRecord` and `TailEffectRecord` header fields previously named `offset_xyz` are `u32 lifetime_ms`, `cycle_ms` and `texture_cycle_ms`; the effect JSON sidecar emits `timing_ms` directly and no longer emits `offset_xyz`.
- **Breaking (animation/table JSON)**: `.an2` header `skeleton_bone_count` is now `total_node_count`; `.msh` header `skeleton_bone_count` is now `skeleton_slot`; `SlRecord.is_pve` is now `channel_type`. `formats.akm.version` in profiles is now `formats.akm.zone_tag_len`.
- **Breaking (`ItemList`/`SkillData` JSON)**: completed both records to the full 464 B / 720 B layout from the game's `TItemFromList` / `T_SkillData` definitions. `ItemList` now also exposes `use_effect`, `delay_use`, `price_honor`, `price_medal`, `price_gold`, `set_id`, `expires`, `duration`, `atk_fis`, `def_fis`, `mag_atk`, `def_mag`, `hp`, `mp`, `rarity`, `trade_type`, `change`, `reduction`, `fortification`, `type_price_item`, `type_price_item_value`, and `can_sealed`; the mislabeled `patk`/`pdef`/`matk`/`mdef`/`quality`/`honor_cost`/`medal_cost` were replaced by `def_fis`/`mag_atk`/`def_mag` (the old `mdef` was padding) and `rarity`/`price_medal`/`price_gold`. `SkillData` now exposes `buff_group` (renamed from `icon_id`), `facion_cost`, `pre_cooldown`, `cooldown_type`, `target_type`, `unique_type`, `max_targets`, `unknown_0xcc`, `range`, `damage_range`, `success_rate`, `aggressive`, `buff_debuff`, `attribute`, `damage`, `additional_damage`, `effect_ids`, `effect_values`, `duration`, `passive_effect_ids`, `passive_effect_values`, `self_animation`, and `target_animation`, and decodes the full 288-byte description.
- **Breaking (`PartEffect.bin` JSON)**: corrected the header and curve field semantics against the client parser and original `Part*.txt.bak` templates. `0x58..0x60` are now `u32` milliseconds (`lifetime_ms`, `cycle_ms`, `texture_cycle_ms`), not floats; blocks 7..9 are `rotation_xyz`, blocks 10..12 are `cycle_radius_xyz`, and block 13 is `flip_loop_wave`. Added the client-parsed emitter header fields (`texture_count`, `alpha_mode`, `visible_term`, `use_direction`, etc.) and removed the misleading `blend_flags_0x14` grouping.
- `ContainEffect` children now export `color_argb` from bytes `452..516`; timing, phase, offset, and color roles were confirmed against the client.
- Map export now applies the generic client's uniform `+0x20` scale to placed objects; `.att` bit 12 is exposed as `FISHING_ALLOWED` (the client's fishing-permission bit).

### Removed

- Moved the experimental Windows runtime, proxy, host, and MCP crates to a separate repository. This repository now focuses on the inspection and conversion toolkit.

### Fixed

- Removed the unsupported numeric `BoneAniList + 0x4AC` FPS heuristic from the animation helper. In the five inspected client builds the field is a zero/nonzero action-timing flag, not a numeric `ms_per_subframe`; conversions use `30.0` FPS by default or `--fps`.
- `SkillData` now exports all three instant effect IDs and values as `instant_effect_ids` and `instant_effect_values`, plus `cast_range`, `area_radius`, `raw_success_rate`, `aggressive_flag` and `cursor_texture_id`. Existing JSON keys retain their values. Rust callers constructing `SkillRecord` literals must supply the seven new fields.
- `aika-convert mesh`, `map`, `effects`, `ui`, `audio`, `animation`, `skin-audit`, `an2-audit`, table and asset lookups now resolve Alternative `Assets/` folders instead of assuming Original root paths.
- Corrected the `.ms3` diffuse-color vertex stream order (`pos_idx, u, v[, lu, lv], bgra`) for FVF `0x142`/`0x242`, added the client-supported `0x152` layout, and matched the client placeholder/chunk-type rules.
- Fixed `.an2` `An2Chunk.bin` slot header size (22,540 B), validated the stored rotation-stream length, and bounds-checked `An2File::key`.
- Fixed short `.jit` TGA tails to use the literal `TRUEVISION-XFILE.\0` footer prefix, and stopped UI colored-text parsing from inventing white entries for lines the client ignores.
- Fixed `.akm/.att/.zdat` helper semantics (`is_walkable`, runtime dynamic bit 9, `ZoneConnectCell` 2-bit values) and corrected the table/field documentation. `SkillData` now safely parses 672/684/716/720-byte records.
- Fixed `SkillEffect.bin` link checks to use the tagged target table. `S` links now resolve against the 50 x 4,852-byte `SkinEffect.bin` rows, and container children accept `S`. The effects command now reports unknown skill link types and exports both attachment arrays to `skill_effects.json`. Rust struct literals need `primary_attachments` and `secondary_attachments` on `SkillEffectRecord` and `skill_effect_links_unknown_type` on `ClientEffectAuditReport`.
- Corrected the `MobEffect.bin` audit stride from 64 to 52 bytes. The effects command now exports `mob_effects.json` with a manifest entry and checks positive visual links against `SkillEffect.bin`. Rust callers constructing `ClientEffectAuditReport` literals must supply the new `mob_effect_links_total` and `mob_effect_links_resolved` counters or use `..Default::default()`.
- Corrected the `.akm` environment footer (`sky_texture_id: u16` + `weather_kind: u8`), `.att` bit semantics, `CData.bin` regional-key/checksum documentation, `ItemList`/`SkillData` checksum start offsets, `.an2` event/histogram/`An2Chunk` header facts, `.jit` `JT3\0` error and overall decode counts, `.MS3` value ranges, `.msh` metadata/t1 notes, character/item-armor resolution denominators, UI scene/audio notes, and the three profile hypotheses. `STATUS.md` tag totals were recalculated from the documents.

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
- **Optional headless Blender render scripts** (`tools/blender/`) driven by `BLENDER_PATH`.
