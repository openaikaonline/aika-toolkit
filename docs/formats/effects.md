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
| `PartEffect.bin` | `6,820` B | `3,700` / `3,500` | `3,253` / `3,245` | `[CONFIRMED]` | Particle emitter definitions (`texture_id @0x00`, `mesh_id @0x04`, `blend_mode @0x08`, `emit_rate @0x0C`, `lifetime @0x10` `[HYPOTHESIS]`, curve/emitter tail `[UNKNOWN]`). |
| `SkillEffect.bin` | `88` B | `2,560` / `2,560` | `2,560` / `2,560` | `[CONFIRMED]` | Skill-to-effect ID link table (`u16[8] effect_ids @0x10`; **`3,863 / 3,997` (`96.6%`)** resolve to active Mesh/Bill/Part effect IDs). |
| `DecalEffect.bin` | `224` B | `400` / `400` | audited | `[CONFIRMED]` | Ground decal effects. |
| `TailEffect.bin` | `466` B | `300` / `300` | audited | `[CONFIRMED]` | Weapon/projectile ribbon trails. |
| `An2Info.bin` | `3,520` B (A) / `2,920` B (B) | `3,210` / `3,163` | `3,210` / `3,163` | `[CONFIRMED]` | Animation event -> effect/sound trigger table (parsed in MT). |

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
