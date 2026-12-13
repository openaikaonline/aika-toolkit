# Visual Effects Formats (`Effect/*`, `Effect/STextures`)

All 20 `Effect/*.bin` files are stored **unencrypted (raw binary)** `[CONFIRMED]`.

## 1. Resource Lists `[CONFIRMED]`

- `Effect/EffectMeshList.bin` (`790,000` B): `7,900 × 100 B` records (`u32 id_or_flags`, `char[96]` CP1252 `.MS3` path).
- `Effect/EffectTextureList.bin` (`532,480` B): `2,048 × 260 B` (`MAX_PATH` CP1252 `.jit` path).
- `Effect/EffectSTextureList.bin` (`532,480` B): `2,048 × 260 B` (`MAX_PATH` `Effect/STextures/*.jit` path).

## 2. Core Effect Tables

| File | Record Size | Slots (A / B) | Active (A / B) | Status | Key Fields |
|---|---:|---|---|---|
| `MeshEffects.bin` | `624` B | `1,700` / `1,700` | `1,344` / `1,344` | `[CONFIRMED]` | `mesh_id @0x00`, `texture_id @0x04`, `blend_mode @0x10` `[HYPOTHESIS]`, `duration_fps @0x2C`, `uv_scroll @0x30..0x34` `[HYPOTHESIS]`, remaining tail `[UNKNOWN]`. |
| `BillEffect.bin` | `352` B | `1,500` / `1,500` | `1,201` / `1,200` | `[CONFIRMED]` | `texture_id @0x00`, `blend_mode @0x08` `[HYPOTHESIS]`, `duration_fps @0x1C`, `size_xyz @0x24..0x2C` `[CONFIRMED]`, remaining tail `[UNKNOWN]`. |
| `PartEffect.bin` | `6,820` B | `3,700` / `3,500` | `3,253` / `3,245` | `[CONFIRMED]` | `100` B emitter header (`mesh_id @0x00` [`-1` = billboard], `texture_id @0x04`, `src_blend @0x4C`, `dst_blend @0x50`, `emit_rate @0x54`, `life_min_ms @0x58`, `life_max_ms @0x5C`, `duration_ms @0x60`) + **`14 × 480` B keyframe curve blocks (`0x0064..0x1AA4` exact EOF)**, each `[15 tracks][8 keyframes] × 4 B`. |
| `SkillEffect.bin` | `88` B | `2,560` / `2,560` | `2,560` / `2,560` | `[CONFIRMED]` | Skill-to-effect ID link table (`u16[8] effect_ids @0x10`; **`3,863 / 3,997` (`96.6%`)** resolve to active Mesh/Bill/Part effect IDs). |
| `DecalEffect.bin` | `224` B | `400` / `400` | audited | `[CONFIRMED]` | Ground decal effects. |
| `TailEffect.bin` | `466` B | `300` / `300` | audited | `[CONFIRMED]` | Weapon/projectile ribbon trails. |
| `An2Info.bin` | `3,520` B (A) / `2,920` B (B) | `3,210` / `3,163` | `3,210` / `3,163` | `[CONFIRMED]` | Animation event -> effect/sound trigger table (parsed in MT). |

## 2.1. `PartEffect.bin` Record Layout (`6,820` B = `100` B Header + `14 × 480` B Curve Blocks) `[CONFIRMED]`

Every `6,820`-byte record consists of a `100`-byte emitter header followed by `14` contiguous `480`-byte curve blocks (`15` sub-emitter tracks × `8` keyframes × `4` bytes = `480` B; `100 + 14 × 480 = 6,820` B exact EOF):

| Offset | Size | Type | Field | Status | Notes |
|---:|---:|---|---|---|---|
| `0x0000` | 4 | `i32` | `mesh_id` | `[CONFIRMED]` | `-1` (`0xFFFFFFFF`, `1,905×`) / `-2` / `-3` = billboard particle; `>= 0` = `EffectMeshList.bin` ID. |
| `0x0004` | 4 | `u32` | `texture_id` | `[CONFIRMED]` | Index into `EffectTextureList.bin`. |
| `0x0008` | 4 | `u32` | `sub_tex_or_shape` | `[HYPOTHESIS]` | `1` in `97.2%` of active records (`3,161 / 3,253`); sprite-sheet count or emitter shape. |
| `0x0014` | 4 | `u32` | `blend_flags_0x14` | `[HYPOTHESIS]` | Packed flags/blend word (`0x00010000`, `0x00030000`). |
| `0x0020` | 32 | `[f32; 8]` | `emitter_params` | `[HYPOTHESIS]` | Emitter angles (`-3.14..6.28` rad), radii, and speeds (`0.01..300`). |
| `0x004C` | 4 | `u32` | `src_blend` | `[CONFIRMED]` | Direct3D 9 `D3DBLEND` (`5` = `SRCALPHA`, `3` = `SRCCOLOR`, `4` = `INVSRCCOLOR`, `6` = `INVSRCALPHA`). |
| `0x0050` | 4 | `u32` | `dst_blend` | `[CONFIRMED]` | Direct3D 9 `D3DBLEND` (`2` = `ONE` additive, `6` = `INVSRCALPHA`, etc.). |
| `0x0054` | 4 | `f32` | `emit_rate` | `[HYPOTHESIS]` | Emission rate / scale (`-50..500`, median `50.0`). |
| `0x0058` | 4 | `u32` | `life_min_ms` | `[CONFIRMED]` | Minimum particle lifetime in ms (median `800..1,000`). |
| `0x005C` | 4 | `u32` | `life_max_ms` | `[CONFIRMED]` | Maximum particle lifetime in ms (median `1,000..1,200`). |
| `0x0060` | 4 | `u32` | `duration_ms` | `[CONFIRMED]` | Emitter duration in ms (median `800..1,000`). |
| `0x0064` | 480 | `[[f32; 8]; 15]` | `key_times` (block 0) | `[CONFIRMED]` | Normalized lifetime timestamps in `[0.0, 1.0]` (medians `0.25, 0.5, 0.75, 1.0`). |
| `0x0244` | 480 | `[[u32; 8]; 15]` | `key_colors` (block 1) | `[CONFIRMED]` | `D3DCOLOR` ARGB keyframe colors (`0xFFFFFFFF`, `0xAAFFFFFF`, `0x00FFFFFF`). |
| `0x0424` | 1,440 | `3 × 480 B` | `pos_xyz` (blocks 2..4) | `[HYPOTHESIS]` | Position / velocity `[x, y, z]` curves (`-59..+125`). |
| `0x09C4` | 960 | `2 × 480 B` | `size_xy` (blocks 5..6) | `[CONFIRMED]` | Width / height scale curves (active in `3,249 / 3,253` = `99.9%` of records, median `1.38 / 1.41`). |
| `0x0D84` | 480 | `[[f32; 8]; 15]` | `size_z_or_rot` (block 7) | `[HYPOTHESIS]` | Z scale / rotation curve (`1,541` active). |
| `0x0F64` | 960 | `2 × 480 B` | `rot_xy` (blocks 8..9) | `[HYPOTHESIS]` | Spin / rotation `[rx, ry]` curves. |
| `0x1324` | 1,440 | `3 × 480 B` | `uv_or_param_xyz` (blocks 10..12) | `[HYPOTHESIS]` | Secondary UV / parameter curves (`-0.7..+1.2`). |
| `0x18C4` | 480 | `[[f32; 8]; 15]` | `weight` (block 13) | `[HYPOTHESIS]` | Alpha / weight multiplier (`0.1..2.0`, median `1.0`). |

## 3. Special Effect Textures (`JT30` BC7 & `JT3\0` Corrupt) `[CONFIRMED]`

- **`JT30` (`Effect/S_DecalValhallaCircle.jit` & `Effect/STextures/S_DecalValhallaCircle.jit`, `87,440` B)**:
  - `12` B JT header (`"JT30"`, `256 × 256`) + `20` B `DDS_HEADER_DXT10` with `DXGI_FORMAT = 98` (`DXGI_FORMAT_BC7_UNORM`) + full BC7 mipmap chain (`65,536` B mip 0 + mips = `87,408` B; `32 + 87,408 = 87,440` B exact).
  - Decoded in pure Rust via `aika-formats::bc7` (all 8 BC7 modes). Visually verified: crisp Valhalla rune magic circle.
- **`JT3\0` (`Effect/STextures/S_AutoFishingBuff01.jit`, `4,096` B)**:
  - Header bytes `4A 54 33 00 5F 5F 43 4F 31 00 00 00 74 69 6E 67` (`"JT3\0__CO1\0\0\0ting"`).
  - **Confirmed corrupt in the source client**; rejected cleanly via `JitError::CorruptHeader`.

## 4. glTF 2.0 Export & Approximations

- **MeshEffects**: exported as `.glb` (reusing `.MS3` geometry + effect texture override + alpha-histogram material) alongside a `.json` sidecar containing `blend_mode`, `duration_fps`, and `uv_scroll`.
- **BillEffect**: approximated in glTF 2.0 as a double-sided textured quad `.glb` with `BLEND` alpha mode; camera-facing billboarding and additive shader blending are recorded in the `.json` sidecar.
- **PartEffect / TailEffect / DecalEffect**: exported as structured JSON; `tools/blender/render_m6_effects.py` renders effect `.glb` previews in headless Blender.
