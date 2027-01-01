# Skeletal Animation Format (`.an2` & `Ani/An2Chunk.bin`)

Looking for motion data? This reference covers loose animation clips and the packed animation cache. For assembling a model with those clips, see [character assembly](CHARACTER.md).

This document specifies the binary layout of Aika Online skeletal animation clips (`<client>/Ani/*.an2`, versions 2 and 3) and the consolidated animation cache (`<client>/Ani/An2Chunk.bin`), implemented in `aika-formats::an2`.

Validated byte-for-byte against **100%** of `.an2` files and `Ani/An2Chunk.bin` in both official clients:

- `header12_suffix6_sl304`: `3,247 / 3,247` loose `.an2` (`2,669` v2, `578` v3, `0` failed) and `An2Chunk.bin` (`260` slots, `152` active [`122` v2, `30` v3], `3,240` clips, `175,717,972 / 175,717,972` B exact EOF).
- `header12_suffix11_sl72`: `3,259 / 3,259` loose `.an2` (`2,675` v2, `584` v3, `0` failed) and `An2Chunk.bin` (`260` slots, `151` active [`121` v2, `30` v3], `3,228` clips, `175,182,892 / 175,182,892` B exact EOF).

---

## 1. Loose `.an2` Header (`0x00..0x4C`, 76 bytes) `[CONFIRMED]`

| Offset | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u32` | `version` | `[CONFIRMED]` | `2` (`28 B/key`, no scale) or `3` (`40 B/key`, with scale), checked against `profile.formats.an2.versions`. |
| `0x04` | `u32` | `total_node_count` | `[CONFIRMED]` | Per-clip total node count (keyed bones plus helper nodes), not a rig-wide skeleton bone count. The client reads and discards this word; the same skeleton varies per clip (e.g. `CH01` stores `76` and `68`). |
| `0x08` | `u32` | `num_frames` | `[CONFIRMED]` | Number of uniformly sampled frames (`30.0` FPS default, configurable via `--fps`). |
| `0x0C` | `u32` | `animated_bone_count` | `[CONFIRMED]` | Number of keyframed bones (`0..animated_bone_count - 1`), matching the owning `.bon` bone count (`68` on `CH01`). |
| `0x10` | `u32` | `event_count` | `[CONFIRMED]` | Number of active animation events (`0..=8`; `644` clips / `828` events in Client A and `674` clips / `857` events in Client B). |
| `0x14..0x3C` | `[(u32, u8); 8]` | `events` (`8 x 5 B` packed) | `[CONFIRMED]` | Unaligned 5-byte records: `(frame: u32 LE, flags: u8)`. First `event_count` entries are active; `827/828` in Client A and `856/857` in Client B satisfy `frame < num_frames`. The single violation is `MT590306.an2` event 0 (`frame = 19`, `num_frames = 19`, flags `4`) in both clients. `flags` is an 8-bit combat/effect trigger bitmask shifted into bits `8..15` of the runtime event word (`0x10` primary hit `460x`; `0x20`/`0x08` alternating L/R hand/gunfire; `0x04`, `0x80`, `0x02`, `0x28`, `0x38`, `0x7F`, `0xFF`). |
| `0x3C..0x4C` | `[[u8; 4]; 4]` | `trail_windows` (`4 x 4 B`) | `[CONFIRMED]` | Up to 4 weapon-trail active windows `[trail0_start, trail1_start, trail0_end, trail1_end]` (frame indices). `478/479` (`99.79%`) active windows satisfy `start <= end <= num_frames` in both clients (only outlier: `CH030255.an2` with `start=13, end=0`). Example: `CH010306.an2` (2H sword) = `[7, 0, 17, 0]`; `CH020206.an2` (sword in hand 1, shield in hand 0) = `[0, 6, 0, 14]`. |

Exact file size invariant (`100%` of all `6,506` loose `.an2` files):

```text
file_size == 76 + num_frames * animated_bone_count * key_size
```

where `key_size = 28` for `version == 2` and `40` for `version == 3`.

### Playback Frame Rate (`30.0` FPS default, runtime-driven `[CONFIRMED]`)

The `.an2` binary format stores only integer frame counts (`num_frames`) and no explicit FPS or duration field. At runtime, the client advances animations via `sub_frame = elapsed_ms / ms_per_subframe` (fallback `16` ms, overridden per entity/action) and `keyframe = sub_frame / subframe_div` (typically `4`, `8`, or `16` interpolated sub-steps per keyframe; typical `8..9 ms × 4` yields ~28–31 FPS). `BoneAniList + 0x4AC` is exported under the historical name `speed_override_0x4ac`. Across the five inspected client decompilations, the record field is read only as a zero/nonzero action-timing flag: a nonzero value scales a computed timer by `0.6` for the parameter range `5..=8`. It is not read as a numeric `ms_per_subframe` value (see [TABLE.md](TABLE.md)). The converter does not use this field; it uses `30.0` FPS by default, or the explicit `--fps` value. Across all `3,247` loose `.an2` files in `header12_suffix6_sl304`, the `num_frames` histogram peaks sharply at `30` (`364` clips) and `15` (`329` clips), followed by `20` (`268`), `25` (`253`), `10` (`150`), `12` (`145`), `1` (`137`), `40` (`111`), `35` (`109`), `45` (`91`), `22` (`80`), and `50` (`71`). The earlier values after the top two were inaccurate. `aika-convert` defaults to `30.0` FPS and exposes `--fps <RATE>` on `animation` and `character --animations`.

---

## 2. Keyframe Array (`0x4C..EOF`) `[CONFIRMED]`

Keyframes are stored in **frame-major** order (`index = frame * animated_bone_count + bone`) and represent **local-to-parent** bone transforms in Direct3D 9 left-handed space:

### Version 2 (`28` bytes / key) `[CONFIRMED]`

| Offset | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `[f32; 3]` | `translation` | `[CONFIRMED]` | Local `[tx, ty, tz]` relative to parent bone. |
| `0x0C` | `[f32; 4]` | `rotation_xyzw` | `[CONFIRMED]` | Unit quaternion `[qx, qy, qz, qw]` (`w` last, active rotation). |

### Version 3 (`40` bytes / key) `[CONFIRMED]`

| Offset | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `[f32; 3]` | `scale` | `[CONFIRMED]` | Local `[sx, sy, sz]` bone scale. |
| `0x0C` | `[f32; 3]` | `translation` | `[CONFIRMED]` | Local `[tx, ty, tz]` relative to parent bone. |
| `0x18` | `[f32; 4]` | `rotation_xyzw` | `[CONFIRMED]` | Unit quaternion `[qx, qy, qz, qw]`. |

### D3D9 LH -> glTF 2.0 RH Conversion `[CONFIRMED]`

Under the Z-reflection `S = diag(1, 1, -1)`:

- `translation_gltf = [tx, ty, -tz]`
- `rotation_gltf = normalize([-qx, -qy, qz, qw])` (with hemisphere sign continuity `dot(q_prev, q_cur) < 0 => negate q_cur` for glTF `LINEAR` interpolation)
- `scale_gltf = [sx, sy, sz]` (unchanged; omitted for v2 clips)

Verified mathematically (`S * R(q) * S == R([-qx, -qy, qz, qw])`), via rest-pose consistency (`MT14` idle mean dev = `0.000`, `MT05` v3 idle = `0.010`, `CH01..CH06` idle = `0.061..0.171`), and visually across 20 animated characters/mobs rendered from the converted glTF files.

---

## 3. Consolidated Cache (`Ani/An2Chunk.bin`) `[CONFIRMED]`

`Ani/An2Chunk.bin` packs all active skeleton clips sequentially across `skeleton_capacity` (`260`) slots for fast client loading. Each slot consists of:

| Offset (slot) | Size | Field | Status | Notes |
| :--- | ---: | :--- | :--- | :--- |
| `0x0000` | `4` B | `bone_count` | `[CONFIRMED]` | Animated bone count (`0` for empty slots). |
| `0x0004` | `1,024` B | `frames[256]` | `[CONFIRMED]` | Per-clip frame count (`0` for unused clip slots). |
| `0x0404` | `1,024` B | `event_counts[256]` | `[CONFIRMED]` | Per-clip active event count (`256 × u32`). |
| `0x0804` | `16,384` B | `events[256][8]` | `[CONFIRMED]` | Per-clip event arrays (`256 × 8` padded 8-byte `{u32 frame, u8 flags, pad[3]}`). |
| `0x4804` | `4,096` B | `trail_windows[256][4]` | `[CONFIRMED]` | Per-clip weapon-trail windows (`256 × 4 × 4` B). |
| `0x5804` (`22,532`) | `4` B | `trans_bytes` | `[CONFIRMED]` | Byte size of split-stream translations (`bone_count * sum(frames) * 12`). |
| `0x5808` (`22,536`) | `4` B | `scale_bytes` | `[CONFIRMED]` | Byte size of split-stream scales (`0` for v2 skeletons; equals `trans_bytes` for v3 skeletons). |
| `0x580C` (`22,540`) | payload | `scale_stream` | `[CONFIRMED]` | Optional scale stream (`scale_bytes` B; v3 only). The header is `22,540` B (`0x580C`); the first payload word is not an unknown header word. |
| after `scale_stream` | payload | `trans_stream` | `[CONFIRMED]` | Translation stream (`trans_bytes` B). |
| after `trans_stream` | `4` B | `rot_bytes` | `[CONFIRMED]` | Stored rotation-stream length, equal to `(trans_bytes / 12) * 16` on all checked slots. |
| after `rot_bytes` | payload | `rot_stream` | `[CONFIRMED]` | Rotation stream (`rot_bytes` B). |

---

## 4. `Ani/AniTable.bin` Resolution Breakdown `[CONFIRMED]`

Breakdown of `AniTable.bin` clip name resolution across both reference profiles:

| Metric | Client A (`header12_suffix6_sl304`) | Client B (`header12_suffix11_sl72`) |
| :--- | ---: | ---: |
| Active `AniTable.bin` records | 139,260 | 137,660 |
| `"0"` placeholder records | 11,050 | 11,050 |
| Unique non-`"0"` clip names | 25,643 | 25,557 |
| Resolved to loose `Ani/*.an2` | **3,144** | **3,104** |
| Unresolved synthetic matrix slots (not on disk and not in `An2Chunk.bin`) | **22,499** | **22,453** |

`An2Chunk.bin` (`3,240` clips in Client A, `3,228` in Client B) matches the non-zero `Ani/ValidIndex.bin` entries (`3,240` / `3,228`) and is a cache keyed by `ValidIndex`, not a complete mirror of loose `Ani/*.an2` files. In Client A all 3,240 packed clips match a loose file on header fields (frames, events, trail windows), but 7 loose clips are not packed: `MT310535`, `MT450336`, `MT790133`, `MT790135`, `PW010105`, `PW010144`, `PW010301`. In Client B, 9 loose clips in active slots are not packed (`MT310535`, `MT450336`, `MT750107`, `MT750133`, `MT790133`, `MT790135`, `PW010105`, `PW010144`, `PW010301`), 22 loose clips are in inactive skeleton slots (`MT88` 18, `MT61` 3, `TR17` 1), and 7 packed clips differ from their loose counterpart in event data (`MT14` ×3, `MT21`, `MT24`, `MT40`, `MT69`). Keyframe payload bytes were not compared. The `22,499` unresolved names in `AniTable.bin` are auto-generated `<SKEL><STANCE><ACTION>` matrix defaults (e.g. weapon stances `02..08` for non-combat props like `BX01`) with no authored animation data.

## 5. Multi-Part `.msh` Inverse Bind Matrices `[CONFIRMED]`

Some multi-part characters have individual `.msh` pieces exported from 3ds Max in slightly different bind poses (for example, `CH03` hair vs. torso differs by ~0.33 m on `bone 7` and `bone 32`, and `MT41` parts differ by ~0.30 m on `bones 34/44/45/46`). Because the game engine skins each `.msh` part using that part's own `inverse_bind_matrices`, `aika-convert` preserves per-part IBMs whenever a part diverges from the unified skeleton (`> 1e-3`): glTF 2.0 emits an additional `skin` referencing the exact same `joints` node array so Blender still imports a single armature while evaluating every part accurately.

## 6. Root Translation & `--lock-root` `[CONFIRMED]`

In 3ds Max Biped exports, `bone 1` (`Bip01`, direct child of `bone 0`) carries root translation:

- Some mobs (e.g. `MT03`) are authored in bind pose centered around `Y = 0` (pelvis at `Y = -0.536`, mesh `Y ∈ [-1.350, +1.370]`) and rely on `bone 1` frame-0 translation (`Y = +0.861`) to lift their feet onto `Y ≈ 0` (yielding a frame-0 vs. bind-pose `rest_mean = 1.438`).
- Combat clips (e.g. `attack_1`) often include forward root-bone lunges (`0.20–0.62 m` in Z).

Passing `--lock-root` to `aika-convert animation` or `aika-convert character --animations` locks `X/Y/Z` translation to frame 0 across all frames for every parentless root and every direct child of `bone 0`. This includes secondary roots such as `bone 79` in `MT86.bon`, not only `bone 0`/`bone 1`, so clips play in-place without drifting while preserving frame-0 standing height.
