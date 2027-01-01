# Visual Effects Formats (`Effect/*`, `Effect/STextures`)

This reference explains the effect tables and what their exported fields represent. The glTF previews are approximations; not every effect file or field has an independent structured export. See [extraction coverage](../EXTRACTION-COVERAGE.md).

All 20 `Effect/*.bin` files are stored **unencrypted (raw binary)** `[CONFIRMED]`.

## 1. Resource Lists `[CONFIRMED]`

- `Effect/EffectMeshList.bin` (`790,000` B): `7,900 × 100 B` records (`u32 id_or_flags`, `char[96]` CP1252 `.MS3` path).
- `Effect/EffectTextureList.bin` (`532,480` B): `2,048 × 260 B` (`MAX_PATH` CP1252 `.jit` path).
- `Effect/EffectSTextureList.bin` (`532,480` B): `2,048 × 260 B` (`MAX_PATH` `Effect/STextures/*.jit` path).

## 2. Core Effect Tables

| File | Record Size | Slots (A / B) | Active (A / B) | Status |
|---|---:|---|---|---|
| `MeshEffects.bin` | `624` B | `1,700` / `1,700` | `1,344` / `1,344` | `[CONFIRMED]` |
| `BillEffect.bin` | `352` B | `1,500` / `1,500` | `1,201` / `1,200` | `[CONFIRMED]` |
| `PartEffect.bin` | `6,820` B | `3,700` / `3,500` | `3,253` / `3,245` | `[CONFIRMED]` |
| `SkillEffect.bin` | `88` B | `2,560` / `2,560` | `2,560` / `2,560` | `[CONFIRMED]` |
| `DecalEffect.bin` | `256` B | `350` / `350` | `240` / `240` | `[CONFIRMED]` |
| `TailEffect.bin` | `932` B | `150` / `150` | `55` / `55` | `[CONFIRMED]` |
| `An2Info.bin` | `3,520` B (A) / `2,920` B (B) | `3,210` / `3,163` | `3,210` / `3,163` | `[CONFIRMED]` |

### Key fields

- **`MeshEffects.bin`**: `64` B header (`mesh_id @0x00`, `texture_id @0x04`, `sub_tex_or_type @0x08`, `use_direction @0x10`, `render_type @0x18`, `cull_distance @0x2C`, `keyframe_count @0x30`, `lifetime_ms @0x34`, `cycle_ms @0x38`, `texture_cycle_ms @0x3C`) + `14 × 40` B keyframe curve blocks (`0x40..0x270`, `10` keys/block).
- **`BillEffect.bin`**: `48` B header (`texture_id @0x00`, `sub_tex_or_type @0x04`, `blend_mode @0x0C`, `render_type @0x14`, `cull_distance @0x1C`, `keyframe_count @0x20`, `lifetime_ms @0x24`, `cycle_ms @0x28`, `texture_cycle_ms @0x2C`) + `9 × 32` B curve blocks (`0x30..0x150`, `8` keys/block) + `16` B tail.
- **`PartEffect.bin`**: `100` B emitter header (`mesh_id @0x00` [`-1` = billboard], `texture_id @0x04`, `texture_count @0x08`, `keyframe_count @0x4C`, `particle_count @0x50`, `cull_distance @0x54`, `lifetime_ms @0x58`, `cycle_ms @0x5C`, `texture_cycle_ms @0x60`) + **`14 × 480` B keyframe curve blocks (`0x0064..0x1AA4` exact EOF)**, each `[15 tracks][8 keyframes] × 4 B`.
- **`SkillEffect.bin`**: 16 type tags at `0x06` and 16 little-endian IDs at `0x16`, followed by two 16-byte attachment arrays at `0x36` and `0x46` (default `0x18`).
- **`DecalEffect.bin`**: Ground decal effects: `60` B header (`texture_id @0x00`, `blend_mode @0x08`, `cull_distance @0x1C`, `keyframe_count @0x2C`, `lifetime_ms @0x30`, `cycle_ms @0x34`, `texture_cycle_ms @0x38`) + `6 × 32` B curve blocks (`0x3C..0xFC`, `8` keys/block) + `4` B tail.
- **`TailEffect.bin`**: Weapon/projectile ribbon trails: `44` B header (`texture_id @0x00`, `blend_mode @0x08`, `cull_distance @0x14`, `keyframe_count @0x1C`, `lifetime_ms @0x20`, `cycle_ms @0x24`, `texture_cycle_ms @0x28`) + `12`-keyframe ribbon channel arrays (`0x2C..0x3A4`).
- **`An2Info.bin`**: Animation event -> effect/sound trigger table.

### `ContainEffect.bin` containers

[CONFIRMED] Each record occupies 516 bytes. Its zero-based row number is the container ID. The
parser skips all-zero rows and retains the original IDs of later rows. All multibyte values use
little-endian byte order.

| Byte offset | Type | Export | Evidence |
|---:|---|---|---|
| 0, 4, 8 | Three `u32` values | `lifetime_ms`, `period_ms`, `cycle_ms` | [CONFIRMED] Lifetime, repeat period and child-spawn cycle in the client's integer timebase (milliseconds; units not proven statically). Zero defaults: period→lifetime, cycle→period. Lifetime `0` never expires. The export keeps all three raw values. |
| 12 | `u8` | Omitted | [CONFIRMED] Outer loop bound (group count); `1` in every nonempty row of all five local variants. The client clamps text-parsed values above `1` to `1`. |
| 13 | `u8` | Length of `children` | [CONFIRMED] Children per group, up to 16 slots. A larger count is a structural error. |
| 100 | `f32[16]` | `phase` | [CONFIRMED] Child start threshold as a normalized fraction of the cycle: the client spawns the child only when the cycle phase is greater than this value. Observed `0..2.7`; values above `1` never satisfy the test and appear in every local variant. |
| 164 | `u8[16]` | `effect_type` | [CONFIRMED] Raw tag byte, including unrecognized values. |
| 180 | `u8[16]` | `flags` | [UNKNOWN] Per-slot byte passed as an integer/float parameter to child spawn routines. Observed values `0..3`; the exact client meaning is unresolved. |
| 196 | `u32[16]` | `effect_id` | [CONFIRMED] Row index in the target effect table. |
| 260, 324, 388 | Three `f32[16]` arrays | `offset_xyz` | [CONFIRMED] X, Y and Z child-position offsets in file order; the client adds them to the interpolated child position before spawning. |
| 452 | `u32[16]` | `color_argb` | [CONFIRMED] Per-child `D3DCOLOR` override. Zero falls back to the container's default color; the client unpacks the ARGB bytes in `FUN_0065b370`. |
| 14–99 | Other bytes | Omitted | [UNKNOWN] Outside this decoder's scope. |

The `effects` command writes `contain_effects.json` even with `--limit 0`. It records the mapping
from `ContainEffect.bin` to the exported filename in `manifest.json` with kind `effect`.
The command reports an error if it cannot write the manifest.

Child slot `i` uses element `i` from every array. Each child includes its zero-based `slot`.
Repeated IDs and empty slots within the count retain their positions. Non-finite floats
become zero, as in the other effect parsers.

[CONFIRMED] Three samples contained 2,200, 2,400 and 2,400 rows. All 6,505 nonempty rows
declared 1–16 slots. No nonzero tag or ID occurred beyond the declared count. A 2,400-row
file also divides into 3,870 blocks of 320 bytes, so divisibility alone cannot validate the layout.
The local client copies inspected during the audit contain `2,174` (`5F58C544…`),
`2,268` (`9A8FB00D…`), `2,275` (`ED7BC949…`), `2,205` (`704E46A8…`) and `1,960`
(`373A0BD9…`, the 2,200-row table) nonempty rows. Byte `12` is `1` in every nonempty row.

The audit counts nonzero child IDs in `contain_effect_links_total`. A link contributes to
`contain_effect_links_resolved` only if its target row is nonempty in the matching table
(`M` mesh, `B` billboard, `P` particle, `S` skin, `D` decal, `T` tail). Tags outside that
set count toward `contain_effect_links_unknown_type`; missing or empty target rows leave
links unresolved. In three local samples, 43,374 nonzero links yielded 43,318 resolved,
46 with no matching row and 10 genuinely unknown tags. Missing tables leave links unresolved.
These counters describe direct children only. They do not measure playback or skill-to-container links.

## 2.1. `PartEffect.bin` Record Layout (`6,820` B = `100` B Header + `14 × 480` B Curve Blocks) `[CONFIRMED]`

Every `6,820`-byte record consists of a `100`-byte emitter header followed by `14` contiguous `480`-byte curve blocks (`15` sub-emitter tracks × `8` keyframes × `4` bytes = `480` B; `100 + 14 × 480 = 6,820` B exact EOF):

| Offset | Size | Type | Field | Status | Notes |
|---:|---:|---|---|---|---|
| `0x0000` | 4 | `i32` | `mesh_id` | `[CONFIRMED]` | `-1` (`0xFFFFFFFF`, `1,905×`) / `-2` / `-3` = billboard particle; `>= 0` = `EffectMeshList.bin` ID. |
| `0x0004` | 4 | `u32` | `texture_id` | `[CONFIRMED]` | Index into `EffectTextureList.bin`. |
| `0x0008` | 4 | `u32` | `texture_count` | `[CONFIRMED]` | Number of texture frames (`1` in `97.2%` of active records); the runtime consumes the low `u16` as the frame count. |
| `0x000C` | 1 | `u8` | `texture_coord_x` | `[CONFIRMED]` | Texture-coordination X (from the `(x,y,z)` source column). |
| `0x000D` | 1 | `u8` | `texture_coord_y` | `[CONFIRMED]` | Texture-coordination Y. |
| `0x000E` | 2 | `u16` | `texture_coord_z` | `[CONFIRMED]` | Texture-coordination Z. |
| `0x0010` | 3 | `[u8; 3]` | `rotation_random_xyz` | `[CONFIRMED]` | Per-axis rotation-random enables. |
| `0x0013` | 1 | `u8` | `position_random_mode` | `[CONFIRMED]` | `0` off, `1` on entity, `2` on particle. |
| `0x0014` | 1 | `u8` | `area` | `[CONFIRMED]` | Stored as a byte after the client scales the source value by `DAT_00763374`. |
| `0x0015` | 1 | `u8` | `height` | `[CONFIRMED]` | Stored as a byte after the client scales the source value by `DAT_00763374`. |
| `0x0016` | 2 | `u16` | `alpha_mode` | `[CONFIRMED]` | Source `nAlpha`: `0` normal, `1` bright, `2` specular, `3` diffuse. |
| `0x0018` | 1 | `u8` | `zurite` | `[CONFIRMED]` | Source label "Zurite": `0` on, `1` off. |
| `0x0019` | 1 | `u8` | `fog` | `[CONFIRMED]` | `0` off, `1` on. |
| `0x001A` | 1 | `u8` | `server_color` | `[CONFIRMED]` | `0` off, `1` on with alpha, `2` on without alpha. |
| `0x001B` | 1 | `u8` | `resistance_over` | `[CONFIRMED]` | `0` stop, `1` return. |
| `0x001C` | 1 | `u8` | `use_direction` | `[CONFIRMED]` | `0` none, `1` direction, `2` not-look-camera Y, `3` cycle motion, `4` sine wave, `5` direction variant. |
| `0x001D` | 2 | `[u8; 2]` | `use_direction_extra` | `[UNKNOWN]` | The client parses two extra integers after `use_direction`, but the `.txt.bak` templates provide only one value. |
| `0x0020` | 32 | `[f32; 8]` | `emitter_params` | `[CONFIRMED]` | `[velocity_min, velocity_max, angle_y_min, angle_y_max, angle_z_min, angle_z_max, gravity, resistance]`. |
| `0x0040` | 2 | `u16` | `visible_term` | `[CONFIRMED]` | `0` always, `1` daytime, `2` night, `3` flip loop. |
| `0x0042` | 2 | `u16` | `acceleration` | `[CONFIRMED]` | Source range `0..100`. |
| `0x0044` | 4 | `i32` | `bone_rotation` | `[CONFIRMED]` | Source "Bone Rotation" mode. |
| `0x0048` | 2 | `u16` | `flip_loop_time` | `[CONFIRMED]` | Texture-loop flip time. |
| `0x004A` | 2 | `u16` | `texture_loop_alpha` | `[CONFIRMED]` | Texture-loop alpha. |
| `0x004C` | 4 | `u32` | `keyframe_count` | `[CONFIRMED]` | Active keyframe count per track (`3..=8` observed across all active records). |
| `0x0050` | 4 | `u32` | `particle_count` | `[CONFIRMED]` | Particle/track count (`1..=15` observed; the runtime reads the low byte and clamps it to `15`). |
| `0x0054` | 4 | `f32` | `cull_distance` | `[CONFIRMED]` | Camera visibility cull radius in world units (`-50..500`, median `50.0`). |
| `0x0058` | 4 | `u32` | `lifetime_ms` | `[CONFIRMED]` | Lifetime in milliseconds (`0` = forever). The binary stores an integer, not an `f32`. |
| `0x005C` | 4 | `u32` | `cycle_ms` | `[CONFIRMED]` | Cycle time in milliseconds. |
| `0x0060` | 4 | `u32` | `texture_cycle_ms` | `[CONFIRMED]` | Texture-frame cycle time in milliseconds (ignored when `texture_count` is `0`). |
| `0x0064` | 480 | `[[f32; 8]; 15]` | `key_times` (block 0) | `[CONFIRMED]` | Normalized lifetime timestamps in `[0.0, 1.0]` (parsed `%f`). |
| `0x0244` | 480 | `[[u32; 8]; 15]` | `key_colors` (block 1) | `[CONFIRMED]` | `D3DCOLOR` ARGB keyframe colors (parsed `%X`, e.g. `0xFFFFFFFF`, `0xAAFF0000`). Format confirmed; a runtime read was not located in the inspected decompilation. |
| `0x0424` | 1,440 | `3 × 480 B` | `position_xyz` (blocks 2..4) | `[CONFIRMED]` | Three float keyframe channels (source `x,y,z`); the renderer adds them to the particle position as offsets. |
| `0x09C4` | 960 | `2 × 480 B` | `size_xy` (blocks 5..6) | `[CONFIRMED]` | Width / height scale curves (parsed `%f × 2`; active in `99.9%` of records). |
| `0x0D84` | 1,440 | `3 × 480 B` | `rotation_xyz` (blocks 7..9) | `[CONFIRMED]` | Three rotation-angle channels; the renderer interpolates all three and uses them together as a three-angle rotation. |
| `0x1324` | 1,440 | `3 × 480 B` | `cycle_radius_xyz` (blocks 10..12) | `[CONFIRMED]` | Cycle-motion radius `(x,y,z)`; used when `use_direction == 3` (cycle motion). |
| `0x18C4` | 480 | `[[f32; 8]; 15]` | `flip_loop_wave` (block 13) | `[CONFIRMED]` | Flip-loop wave endpoint; consumed only when `visible_term == 3` (flip loop), together with `texture_loop_alpha`. |

The header names and layout above come from the client's `PartEffect` text parser and the original
`Part*.txt.bak` templates shipped with the BR and rafinhakartss clients. The earlier interpretation
of `0x58..0x60` as floats was wrong: real records store integer milliseconds there (for example
`1000` at `0x58`), and the runtime reads them as `int`.

## 2.2. `SkillEffect.bin` link slots [CONFIRMED]

For each slot `i` from 0 to 15, pair the byte at `0x06 + i` with the little-endian `u16` at `0x16 + 2 * i`. The last ID occupies `0x34..0x36` (end exclusive). Across three independent samples of 2,560 records each, every nonzero tag had a nonzero ID in the same slot and vice versa. Each sample included three records with all 16 slots populated.

[CONFIRMED] Each slot also has two attachment bytes. The JSON arrays share the same
slot index, including zeros, unknown tags and repeated IDs. The export preserves both
attachment bytes even when one or both contain the common value `0x18`.

| Field in `skill_effects.json` | Offset of slot `i` | Type |
|---|---|---|
| `effect_types` | `0x06 + i` | `u8` |
| `effect_ids` | `0x16 + 2 * i` | `u16` LE |
| `primary_attachments` | `0x36 + i` | `u8` |
| `secondary_attachments` | `0x46 + i` | `u8` |

Across the three samples, 573 positive slots had `0x18` in the first array and a
different byte in the second. In 585 groups of slots sharing a row, tag and ID,
the attachment pairs differed. The exporter keeps the original `id` and `raw_u32_head`.

Regenerate older exports with eight IDs. The old read at `0x10` included six bytes
of tags and only the first five IDs.

The audit counts every positive ID in `skill_effect_links_total`, including repeats.
Only a nonempty row at that index in the tagged table contributes to
`skill_effect_links_resolved`. The targets are `M` (mesh), `B` (billboard), `P` (particle),
`S` (skin), `D` (decal), `T` (tail) and `C` (container). Missing or malformed tables leave links
unresolved. A link to a container checks only the container row. Its children have
their own audit.

[CONFIRMED] `SkinEffect.bin` is 50 rows of 4,852 bytes (`0x12F4`). The client's `S`
initializer accepts row IDs below 50, and the audit indexes only those rows. In each local
2,560-record SkillEffect table, all 13 `S` links (IDs 5..13 and 15) target nonempty rows.
Across the same three local samples, 12,429 positive slots yielded 12,426 resolved links
and three links to an empty container row; all 39 `S` links resolved.
Genuinely unknown tags are reported in `skill_effect_links_unknown_type` and the total,
leaving them unresolved.

[UNKNOWN] The runtime interpretation of the attachment bytes remains open. The exporter
assigns no bone names or fallback rules.

## 2.3. `MobEffect.bin` records

[CONFIRMED] Each row occupies 52 bytes. The zero-based row index is the mob name ID.
Five distinct samples each contain 4,096 slots (212,992 bytes). The same length also fits
3,328 blocks of 64 bytes, so divisibility alone cannot distinguish the two strides.

[CONFIRMED] The client table writer stores 16 little-endian words, one byte and four
aligned floats. The first four source columns (index, name, face and skin type) are
absent from the record. The field names below follow the source CSV.

| Offset | Stored as | JSON field | Source |
|---:|---|---|---|
| 0 | 4 pairs of 16-bit words | `animation_effects` | `Ani1Effect1` through `Ani4Effect2`, in pair order |
| 16 | 4 × 16-bit word | `idle_times` | `IdleTime1` through `IdleTime4` |
| 24 | 2 × `i16` | `visual_effect_ids` | `Veffect1`, `Veffect2` |
| 28 | 16-bit word | `blade` | `Blade` |
| 30 | 16-bit word | `die_effect` | `DieEffect` |
| 32 | `i8` | `scale_type` | `ScaleType` |
| 33 | 3 bytes | Omitted | Alignment |
| 36 | `f32` | `v_scale` | `Vscale` |
| 40 | `f32` | `offset_scale` | `OffsetScale` |
| 44 | `f32` | `pf_scale` | `PFScale` |
| 48 | `f32` | `dam_scale` | `DamScale` |

[CONFIRMED] When building the binary from CSV, the writer replaces zero in the first
slot of each animation pair with 16 and zero in each scale with 1.0. Applying these
defaults reproduced all 2,493 source rows byte for byte in three samples. In the other
two, only one row differed, in `v_scale`. The binary parser preserves stored zeros
and maps non-finite floats to zero.

[UNKNOWN] The signedness of the remaining words and the playback rules for animation,
idle, blade and death fields are unverified. The parser exports these words as raw
`u16` values. It does not interpret the scale modes.

[CONFIRMED] The client reads both visual IDs as signed words and starts positive IDs
through `SkillEffect.bin`. All 3,366 positive slots across the five samples point to
nonempty skill rows.

The `effects` command exports every nonempty row to `mob_effects.json` with its original
`id`, even with `--limit 0`. The manifest maps `MobEffect.bin` to this file as an `effect`.
The audit counts each positive visual slot in `mob_effect_links_total`, including repeats.
Only a nonempty `SkillEffect.bin` row at that index contributes to `mob_effect_links_resolved`.
Missing or malformed skill tables leave these links unresolved. The audit checks row presence only.
Playback remains outside its scope.

## 3. Special Effect Textures (`JT30` BC7 & `JT3\0` Corrupt) `[CONFIRMED]`

- **`JT30` (`Effect/S_DecalValhallaCircle.jit` & `Effect/STextures/S_DecalValhallaCircle.jit`, `87,440` B)**:
  - `12` B JT header (`"JT30"`, `256 × 256`) + `20` B `DDS_HEADER_DXT10` with `DXGI_FORMAT = 98` (`DXGI_FORMAT_BC7_UNORM`) + full BC7 mipmap chain (`65,536` B mip 0 + mips = `87,408` B; `32 + 87,408 = 87,440` B exact).
  - Decoded in pure Rust via `aika-formats::bc7` (all 8 BC7 modes). Visually verified: crisp Valhalla rune magic circle.
- **`JT3\0` (`Effect/STextures/S_AutoFishingBuff01.jit`, `4,096` B)**:
  - Header bytes `4A 54 33 00 5F 5F 43 4F 31 00 00 00 74 69 6E 67` (`"JT3\0__CO1\0\0\0ting"`).
  - **Confirmed corrupt in the source client**; rejected cleanly via `JitError::CorruptHeader`.

## 4. glTF 2.0 Export & Approximations

- **MeshEffects and BillEffect**: the command exports all nonempty parsed rows
  to `mesh_effects.json` and `bill_effects.json`, and up to `--limit` resolved
  samples as `.glb` plus JSON sidecars. The sidecar fields are `kind`, `id`,
  mesh and texture IDs and paths, `blend_mode`, `cull_distance`,
  `keyframe_count`, `timing_ms`, `keyframes`, and `approximation_note`.
  Mesh samples use resolved `.MS3` geometry; billboard samples use a textured
  quad. For mesh effects, `use_direction` is the confirmed direction selector;
  the old `blend_mode` key remains as a compatibility alias for that value. The
  billboard field's semantics remain unverified. Runtime billboarding and
  blending behavior are approximations.
- **PartEffect / TailEffect / DecalEffect / SkillEffect / ContainEffect /
  MobEffect**: nonempty parsed rows are written to their respective structured
  JSON files. All eight table exports are registered in the manifest and
  propagate read, parse, serialization, and write errors. Missing input tables
  are skipped. JSON includes the fields currently decoded by each parser; it
  is not a byte-for-byte representation of unparsed data.
- `--limit 0` disables sample GLBs and their sidecars, not the full-table JSON
  exports. Classification as `effect / effects / convert` does not mean that
  every table is independently exported; see [extraction coverage](../EXTRACTION-COVERAGE.md).
