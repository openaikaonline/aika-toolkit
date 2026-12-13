# Known Limitations & Open Hypotheses

This document lists intentional export approximations, client data quirks, and remaining `[UNKNOWN]` / `[HYPOTHESIS]` items at the end of Phase 1 (`M0–M6`).

## Export Approximations
- **Terrain tile splatting (`.akm`)**: glTF 2.0 has no native two-layer per-cell tile splat material; `aika-convert map` bakes the `128 × 128` `.akm` tile grid into a per-sector RGB PNG (`--tile-px <N>`, default `8` -> `1024 × 1024`, up to `32` -> `4096 × 4096`), compositing layer 1 via its `JT33`/`JT35` alpha channel, with `.clr` RGB565 lightmaps exported as `COLOR_0` vertex colors (`2×` clamped).
- **Procedural ground grass (`Objects\GR*.MS3`)**: `72,402 / 72,402` (`100.0%`) placed `GR*` instances in `z*.dat` resolve to `Texture/<stem>.jit` and are synthesized as shared double-sided crossed-quad (X-card) `MASK` meshes (`--no-grass` to omit); `9,925` remaining non-`GR*` meshless placeholders (`164` unique IDs) are reported in `<sector>_objects.json`.
- **Visual effects (`Effect/*.bin`)**: `MeshEffects` and `BillEffect` export `.glb` geometry/quads with textures and alpha modes; `PartEffect.bin` (`100` B header + `14 × 480` B keyframe curve blocks across `15` tracks × `8` keys) is decoded into structured JSON, while runtime UV scrolling, camera-facing billboarding, additive shader blending, and particle simulation cannot be represented natively in core glTF 2.0.

## Source Client Data Quirks
- **`Effect/STextures/S_AutoFishingBuff01.jit`**: `4,096`-byte file with corrupt `"JT3\0__CO1\0\0\0ting"` header; rejected via `JitError::CorruptHeader`.
- **Empty `.att` in Client B**: one `0`-byte `.att` file is skipped with a warning during audits.
- **Multi-part `.msh` bind-pose divergence**: some multi-part characters (`CH01..CH05`, `MT03`, `MT06`, `PR03`, `MT41`) contain `.msh` parts exported in different 3ds Max bind poses; `aika-convert` preserves per-part IBMs via multiple glTF `skins` sharing one joint hierarchy.
- **Meshless player armor entries (`120` in `header12_suffix6_sl304`, `165` in `header12_suffix11_sl72`)**: `100%` of player armor items with a shipped `.msh` file resolve via `class_mask` (`1..=59` across all 3 tiers) and slots `03/04/07/08`; the remaining entries are confirmed absent from disk (`6` intentionally invisible `mv = 99` helms, `48` unshipped `mv = 37/38` sets, and `66` numbered dev placeholders in `header12_suffix6_sl304`).

## Remaining `[HYPOTHESIS]` & `[UNKNOWN]` Fields
- `.an2` playback framerate (`30.0` FPS `[HYPOTHESIS]`, supported by 3ds Max 30 FPS `num_frames` peaks at 30/15/20/25/40 and configurable via `--fps`); `.an2` header `0x14..0x4C` layout (`8 × 5 B` packed events + `4 × 4 B` weapon-trail windows) is `[CONFIRMED]`, while individual event `flags` bit meanings remain `[HYPOTHESIS]`.
- `An2Chunk.bin` header fields `unk_0x0404` and `unk_0x580C` `[UNKNOWN]`.
- `.att` secondary bits (`1`, `3`, `4`, `5`, `6`, `7`, `8`, `10`, `11`) remain `[HYPOTHESIS]` (while `bit 0` `BLOCKED`, `bit 2` `TOWN_SAFE_ZONE`, `bit 12` `DEEP_WATER_HAZARD`, and unused bits `9/13/14/15` are `[CONFIRMED]`).
- `.akm` footer color slots (`fog_color`, `sun_diffuse`, `sun_ambient`, `extra_colors`) and `tail_floats` (`0x30248`) remain `[HYPOTHESIS]` (while tile cell bytes `0x03/0x07/0x08/0x09` are `[CONFIRMED]` uninitialized padding and `fog_start`/`fog_end`/`ambient_rgb_scale` are `[CONFIRMED]`).
- `z*.dat` `rot_rad[1..3]` pitch/roll Euler order remains `[HYPOTHESIS]` (while `rot_rad[0]` = `+Y` yaw and `0x1C` = `WATER*`-exclusive `[u16; 2]` params are `[CONFIRMED]`).
- `.msh` `trailing_flags` (`[t0, t1]` shader/blend mapping) remains `[HYPOTHESIS]` (while `unk_0x04` invariant `0 | 0xFFFFFFFF | skeleton_bone_count` is `[CONFIRMED]`).
- `MeshEffects.bin`, `BillEffect.bin`, `DecalEffect.bin`, and `TailEffect.bin` extended tails beyond their decoded headers remain `[UNKNOWN]` (while `PartEffect.bin`'s full `6,820`-byte layout — `100` B header + `14 × 480` B curve blocks — is `[CONFIRMED]`).
- `UI/*Scene*.bin` secondary widget types beyond Panel (`1`), Button (`4`), and EditBox (`15`) `[HYPOTHESIS]`.
