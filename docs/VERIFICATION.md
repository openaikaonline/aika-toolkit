# Client Behavior Verification Matrix

Use this matrix to trace documented observations back to a format and a client behavior. Findings and sample coverage are scoped to the client versions examined; see [extraction coverage](EXTRACTION-COVERAGE.md) for exporter limitations.

This document compares `aika-toolkit` parsers and format specifications against observed client loading and rendering behavior for each supported asset format. All findings are described in plain language; every mismatch was cross-checked against real client asset files before updating parsers or documentation.

Verdict categories:

- **`MATCH`**: Our parser and docs match client behavior.
- **`MISMATCH`**: Client behavior differed from our parser or documentation (resolved where confirmed on real data).
- **`NEW INFORMATION`**: Client behavior resolved a previous `[UNKNOWN]` or `[HYPOTHESIS]`, or revealed additional optional runtime behavior.
- **`CANNOT DETERMINE`**: Not directly observable in the analyzed client paths.

---

## 1. Data Table Container, Ciphers & Checksums (`.bin`)

| Item | Our Value / Implementation | Client Behavior | Verdict |
| :--- | :--- | :--- | :---: |
| `ItemList*.bin` framing | `12` B header + `31,000 × 464` B + `4` B checksum trailer | Reads `12` B header, `31,000 × 464` B body, `4` B checksum | **`MATCH`** |
| `ItemList*.bin` cipher (`bin_key_1`) | `b[i] - (K1[i % 102] + (u8)i)` | Identical byte-wise positional subtraction | **`MATCH`** |
| `ItemList*.bin` `checksum_start_k` | `192` (`0xC0`) in `profiles/base.toml` (docs previously said `0`) | Sums decrypted bytes from offset `192` (`0xC0`) to `464` per record | **`MISMATCH`** *(docs only; fixed)* |
| `SkillData*.bin` framing & cipher (`bin_key_2`) | `12` B header + `12,000 × 720` B + `4` B trailer; `b[i] - (K2[i % 107] + (u8)i)` | Identical framing and positional subtraction | **`MATCH`** |
| `SkillData*.bin` `checksum_start_k` | `72` (`0x48`) in `profiles/base.toml` (docs previously said `0`) | Sums decrypted bytes from offset `72` (`0x48`) to `720` per record | **`MISMATCH`** *(docs only; fixed)* |
| `UI/SetItem.bin` framing & checksum start | `bin_key_1`, docs had `[HYPOTHESIS] checksum_start_k = 4` | `0` B header, `1,024 × 216` B, `4` B trailer; `bin_key_1`; checksum starts at offset `64` (`0x40`) | **`MISMATCH`** *(docs only; fixed)* |
| `SL.bin` cipher (`mod5`) | `b[i] - (i % 5)` | Identical (`b[i] + ((i / 5) * 5 - i)`) | **`MATCH`** |
| `UI/MN.bin` cipher (`mn`) | `b[i] - (u8)i` (`[HYPOTHESIS]`) | Identical byte-wise positional subtraction | **`MATCH`** *(upgraded to `[CONFIRMED]`)* |
| `UI/curse.bin` cipher (`curse`) | Bitwise NOT (`~b`) (`[HYPOTHESIS]`) | Identical bitwise NOT over entire payload | **`MATCH`** *(upgraded to `[CONFIRMED]`)* |
| `Env/CData.bin` cipher (`bin_key_3`) | `plain[i] = enc[i] - key[i % klen] * (i8)i (mod 256)`; 4 × `[6,400 B payload][4 B int32 trailer]`; only the BR key is shipped | Client selects one of 9 NUL-terminated EUC-KR keys by the build's `DAT_0078834c` index (BR = index 6, 75 B; TK = index 11, 75 B; others 60..91 B), verifies each trailer as the signed-byte sum of the **still-encrypted** payload, then decrypts. 4/4 trailers match in both clients. | **`MATCH`** *(formula and framing `[CONFIRMED]`; TK key not implemented)* |

---

## 2. JoyImpact Textures (`.jit`)

| Item | Our Value / Implementation | Client Behavior | Verdict |
| :--- | :--- | :--- | :---: |
| `JT20` TGA framing | Strip 4 B magic, append 18 B `"TRUEVISION-XFILE.\0"` footer; 24-bit BGR / 32-bit BGRA | Identical; selects 32-bit `A8R8G8B8` when TGA byte +16 is `32`, else `X8R8G8B8` | **`MATCH`** |
| `JT31` / `JT33` / `JT35` BC1/BC2/BC3 | 12 B header (`magic[4] + u32 width + u32 height`), reconstructs DDS FourCC `"DXT" + magic[3]` | Identical; patches 4th FourCC byte with `magic[3]`, height at DDS +12, width at DDS +16 | **`MATCH`** |
| `JT41` vs `JT31` distinction | Identical BC1 payload (`[HYPOTHESIS]`) | Identical BC1 payload; `JT41` requests non-power-of-two single-mip texture creation with black color key (for UI/loading screens) | **`NEW INFORMATION`** *(resolved to `[CONFIRMED]`)* |
| `JT30` DX10 BC7 | 12 B JT header + 20 B `DDS_HEADER_DXT10` + BC7 mip chain | D3D9 client would patch FourCC `"DXT0"` (not `"DX10"`), confirming `JT30` is a newer tool export not natively decoded by D3D9 | **`NEW INFORMATION`** |
| Raw BMP fallback | Not implemented (no `.jit` file uses it) | Texture loader also accepts raw `"BM"` Windows BMP headers | **`NEW INFORMATION`** |

---

## 3. Skinned Meshes (`.msh`) & Static Meshes (`.MS3`)

| Item | Our Value / Implementation | Client Behavior | Verdict |
| :--- | :--- | :--- | :---: |
| `.msh` header (`36` B = `9 × u32`) | `version == 2`, `fvf`, `vertex_stride`, `num_influences`, `bone_count`, `vertex_count`, `index_count` | Identical sequential reads and exact field order | **`MATCH`** |
| `.msh` `reserved_0x04` (historically `unk_0x04`) | Exporter rig metadata (`0`, `0xFFFFFFFF`, or other values; not simply `skeleton_slot`) | Read into a 4-byte local and completely ignored by the client | **`NEW INFORMATION`** *(confirmed unused)* |
| `.msh` `0x08` (`skeleton_slot`) | Skeleton node / part slot index | Checked `< bone_count + part_count`; values `>= bone_count` select the attachable part slot (`val - bone_count`) | **`NEW INFORMATION`** |
| `.msh` bone palette & buffers | `bone_count × 64` B IBMs, `bone_count × 4` B bone IDs, VB, `u16` IB | Identical | **`MATCH`** |
| `.msh` `trailing_flags` byte 0 (`t0`) | `[HYPOTHESIS]` two-sided / cull flag | Non-zero `t0` sets `D3DRS_CULLMODE = D3DCULL_NONE` (double-sided) for the draw call and restores `D3DCULL_CCW` afterward | **`NEW INFORMATION`** *(resolved to `[CONFIRMED]`)* |
| `.msh` `trailing_flags` byte 1 (`t1`) | `[HYPOTHESIS]` shader / blend mode | Render blend mode selector: `0` = opaque/default, `1`/`10` = alpha-test + alpha-blend (`SRCALPHA`/`INVSRCALPHA`), `3` = translucent fade, `5` = additive (`DESTBLEND = ONE`). Value `2` also occurs (`333` files) but is not yet characterized. | **`NEW INFORMATION`** *(resolved to `[CONFIRMED]` for the listed modes)* |
| `.MS3` header (`28` B) | Magic `2222` (`0x8AE`), `has_lightmap`, `texture_group_count`, `mesh_count`, `vertex_flags` | Identical; `vertex_flags` at `0x18..0x1C` is read as two `u16` booleans (`has_normals` @ `0x18`, `has_colors` @ `0x1A`), mapping `(has_lightmap, has_normals, has_colors)` to D3D9 FVFs `{0x102, 0x112, 0x142, 0x152, 0x202, 0x212, 0x242}` | **`MATCH`** *(+ `NEW INFORMATION`)* |
| `.MS3` `0x04` / `0x08` | `render_flag_0x04` / `render_layer_0x08` | Stored as two per-mesh render properties; non-zero `0x08` switches the render bucket. The field name "render layer" is descriptive, not a client symbol. | **`NEW INFORMATION`** *(partial)* |
| `.MS3` texture slot names | 50-byte source filenames (`.tga`/`.psd`/etc.); strip extension and look up `.jit` | Identical: strips 4-char extension and resolves `Effect\<stem>.jit` or `Texture\<stem>.jit` | **`MATCH`** |

---

## 4. Animations (`.an2`, `An2Chunk.bin`) & Skeletons (`.bon`)

| Item | Our Value / Implementation | Client Behavior | Verdict |
| :--- | :--- | :--- | :---: |
| `.bon` layout | Flat array of `N × 8` B (`parent_id: i32`, `bone_id: i32`), `N = file_size / 8` | Identical | **`MATCH`** |
| `.an2` header (`76` B) | `version` (`2`/`3`), `total_node_count`, `num_frames`, `animated_bone_count`, `event_count`, `8 × 5` B `(u32 frame, u8 flags)`, `4 × 4` B `trail_windows` | Identical byte-for-byte; `total_node_count` is read and ignored; `animated_bone_count` is checked `<= bon_bone_count` | **`MATCH`** |
| `.an2` keyframes (v2 / v3) | v2 = `28` B (`trans[3]`, `quat_xyzw[4]`); v3 = `40` B (`scale[3]`, `trans[3]`, `quat_xyzw[4]`) | Identical | **`MATCH`** |
| `.an2` playback FPS / time units | `30.0` FPS default, configurable via `--fps`; `BoneAniList + 0x4AC` remains a legacy fallback heuristic in the converter | No FPS stored in `.an2`. Runtime computes `sub_frame = elapsed_ms / ms_per_subframe` (fallback `16` ms, overridden per action/entity) and `frame = sub_frame / subframe_div` (typically `4`, `8`, or `16` sub-steps per keyframe). Typical `8..9 ms × 4` ≈ `28..31` FPS; the inspected client paths do not use `0x4AC` as a speed override | **`MISMATCH`** *(docs corrected; legacy converter heuristic still present)* |
| `An2Chunk.bin` event tables (`0x0404..0x5804`, `21,504` B) | `event_counts[256]` (`1,024` B) + `events[256][8]` (`16,384` B, padded 8 B each) + `trail_windows[256][4]` (`4,096` B) | Identical layout and field order | **`MATCH`** |
| `An2Chunk.bin` slot header & stream order | Per-slot header is `22,540` B (`0x580C`) through `scale_bytes @0x5808`; payload begins at `0x580C` with optional `scale_stream`, `trans_stream`, a stored 4-byte `rot_bytes` word, and `rot_stream` | Client reads the same layout; `rot_bytes == (trans_bytes / 12) * 16` on all checked slots, and exact EOF holds across both clients | **`MATCH`** |

---

## 5. Terrain (`.akm`, `.att`), Placement (`z*.dat`), & Effects (`PartEffect.bin`)

| Item | Our Value / Implementation | Client Behavior | Verdict |
| :--- | :--- | :--- | :---: |
| `.akm` layout | `u8 name_len`, `name`, `(sector_x, sector_z)`, `128×128×10` B tiles, `129×129×2` B heights, `80` B env footer | Identical; client reads both tile layers plus the layer-1 `TTile` texture ID and UV sub-rect at `0x07`/`0x08`. Bytes `0x03` and `0x09` are unused padding | **`MATCH`** |
| `.att` bit `0` (`0x0001`) | `BLOCKED` (`bit 0 == 0` is walkable) | Pathfinding, movement, and debug grid all treat `(att & 1) == 0` as walkable and `!= 0` as blocked | **`MATCH`** |
| `.att` bit `2` (`0x0004`) | `TOWN_SAFE_ZONE` | Checked `(att & 4) != 0` for town-only actions | **`MATCH`** |
| `.att` bit `4` (`0x0010`) | `DUNGEON_OR_INDOOR` | Weather renderer checks `(att & 0x10) == 0` before drawing rain/snow particles (sheltered/indoor no-weather zone) | **`NEW INFORMATION`** *(resolved to `[CONFIRMED]`)* |
| `.att` bit `6` (`0x0040`) | `SECONDARY_BLOCKED` | Movement/pathfinding checks `(att & 0x41) == 0` (secondary impassable flag alongside bit 0) | **`NEW INFORMATION`** *(resolved to `[CONFIRMED]`)* |
| `.att` bit `9` (`0x0200`) | Never set (`0` cells on disk) | Runtime-only dynamic occupancy/gate flag toggled in memory (`att ^= 0x200`) and checked in pathfinding `(att & 0x200) == 0` | **`NEW INFORMATION`** *(explains 0 on disk)* |
| `.att` bits `1, 3, 5, 7, 8, 10, 11, 12` | Partial hypotheses (`7` and `8` observed in client checks) | Client reads bits `1` (duel/attack restriction), `3` (skip effect/object spawn), `7` (exact `att == 0x80` test), `8` (block teleportation) and `12` (fishing allowed when set). No client read was located for bits `5`, `10`, `11`. Several semantic labels remain provisional. | **`CANNOT DETERMINE`** *(partial; bits 1/3/7/8/12 client-read confirmed)* |
| `z*.dat` framing & coordinates | `(file_size - 2) / 40` records after `(sector_x, sector_z)`; world origin `(sector << 7) * cell_size` | Identical; also supports optional companion `Env/z01XXYY.scl` (`u32 count`, `(f32 scale_x, f32 scale_z)[]`) water-plane scale overrides | **`MATCH`** *(+ `NEW INFORMATION`)* |
| `PartEffect.bin` stride & header | `6,820` B; `mesh_id @0x00`, `texture_id @0x04`, `texture_count @0x08`, emitter header fields `0x0C..0x4C` (`[CONFIRMED]` against the client text parser and `Part*.txt.bak` templates), `emitter_params: [f32; 8] @0x20..0x40` with velocity/angle-Y/angle-Z/gravity/resistance roles | Identical | **`MATCH`** |
| `PartEffect.bin` `0x4C` & `0x50` | `0x4C` = `keyframe_count` (`3..=8` confirmed on real data); `0x50` = `particle_count` (`1..=15` confirmed on real data) | Identical; client reads `0x4C` as the keyframe count and the low byte of `0x50` as the particle count (clamped to `15`) | **`MISMATCH`** *(parser + docs fixed)* |
| `PartEffect.bin` `0x54` | Previously `emit_rate: f32` | `cull_distance: f32` (compared `dist_sq <= cull_distance^2` for camera culling; `-50..500` on real data) | **`MISMATCH`** *(parser + docs fixed)* |
| `PartEffect.bin` `0x58..0x60` | `lifetime_ms`, `cycle_ms`, `texture_cycle_ms`: three `u32` milliseconds (previously misread as `f32`) | Client reads them as integers; `0x58 == 0` means forever, `0x60` drives texture-frame cycling. Real records store e.g. `1000`, not `1000.0f`. | **`MISMATCH`** *(parser + docs fixed)* |
| `PartEffect.bin` curve blocks (`0x0064..0x1AA4`) | `14 × 480` B (`[15][8] × 4` B): Block 0 `f32` time, Block 1 `u32` ARGB, Blocks 2..4 `position_xyz`, 5..6 `size_xy`, 7..9 `rotation_xyz`, 10..12 `cycle_radius_xyz`, 13 `flip_loop_wave` | Identical channel order and types (`%f, %X, %f × 12` per keyframe); the client adds position/cycle-radius offsets and uses blocks 7..9 as a three-angle rotation | **`MATCH`** *(field names corrected)* |

---

## 6. Additional Verified Formats

| Item | Our Value / Implementation | Client Behavior | Verdict |
| :--- | :--- | :--- | :---: |
| `.MS3` chunk header (`34` B) | `chunk_type == 0`, `position_count`, `vertex_count`, `triangle_count`, `normal_count`, `bounding_center[3]`, `reserved_0x1e` | Identical; non-zero `chunk_type` rejected, `reserved_0x1e` skipped (`+0x22`) | **`MATCH`** *(resolved `unk_pad`, `unk_0x0c`)* |
| `MeshEffects.bin` (`624` B) | `64` B header (`cull_distance @0x2C`, `keyframe_count @0x30`, `lifetime_ms @0x34`, `cycle_ms @0x38`, `texture_cycle_ms @0x3C`) + `14 × 40` B curves (`10` keys/block) | Identical (`%f, %X, %f × 12` per keyframe) | **`MISMATCH`** *(parser + docs fixed; the former `offset_xyz` fields were timing words)* |
| `BillEffect.bin` (`352` B) | `48` B header (`cull_distance @0x1C`, `keyframe_count @0x20`, `lifetime_ms @0x24`, `cycle_ms @0x28`, `texture_cycle_ms @0x2C`) + `9 × 32` B curves (`8` keys/block) + `16` B tail | Identical (`%f, %X, %f × 7` per keyframe) | **`MISMATCH`** *(parser + docs fixed; the former `offset_xyz` fields were timing words)* |
| `DecalEffect.bin` (`256` B × `350`) | Previously `224` B × `400`; updated to `256` B × `350` (`60` B header + `6 × 32` B curves + `4` B tail) | Identical (`240` active in both clients) | **`MISMATCH`** *(parser + docs fixed)* |
| `TailEffect.bin` (`932` B × `150`) | Previously `466` B × `300`; updated to `932` B × `150` (`44` B header + `12`-keyframe ribbon arrays) | Identical (`55` active in both clients) | **`MISMATCH`** *(parser + docs fixed)* |
| `BoneAniList.bin` (`+0x88`, `+0x4AC`) | `reserved_ptr_0x88` (`[CONFIRMED-UNUSED]`), `speed_override_0x4ac` (historical name; `8` non-zero skeletons in both clients) | `+0x88` is overwritten with a heap pointer; the low `u16` of `+0x4AC` supplies an actor model-state ID and the dword is used as a flag, not as `ms_per_subframe` | **`MISMATCH`** *(docs corrected; legacy converter heuristic still present)* |
| `AniTable.bin` (`+0x02`) | Previously `variant_id`; updated to `sound_id: i16` | Passed directly to audio trigger | **`MISMATCH`** *(parser + docs fixed)* |
| `Env/z01XXYY.scl` | `u32 count` + `count × [f32; 2]` `(scale_x, scale_z)` applied to water planes (`z011102.scl`: `2` entries) | Identical | **`NEW INFORMATION`** *(implemented)* |
| `NaviMeshData.nvi` (`0x1E61`) | `magic = 7777`, `16×16` sectors × `8×8` subcells | Identical | **`MATCH`** |
| `UI/strdef<suffix>.bin` | `3,096 × 128` B CP1252 null-terminated string table (`396,288` B) | Identical | **`MATCH`** |
