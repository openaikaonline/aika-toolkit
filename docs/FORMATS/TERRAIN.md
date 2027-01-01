# Terrain & Sector Formats (`.hgt`, `.att`, `.clr`, `.akm`, `Env/*Tile`)

Terrain exports combine height, tile, color, and attribute data. This guide describes each input and its role in a sector; see [object placement](ZDAT.md) for buildings and props.

All world sectors are named `<client>/Env/z01XXYY.<ext>` where `(XX, YY)` are two-digit sector coordinates in `00..15` (`16 × 16` grid). Each sector spans **`256.0 × 256.0` world units** (`[CONFIRMED]`, proven by object positions in `z*.dat`, `NaviMeshData.nvi` coordinates, and `0.000 m` adjacent-sector seam continuity on `.akm`).

## 1. `.hgt` — Heightmap `[CONFIRMED]`

- **Sector `.hgt`** (`131,072` B exact): `256 × 256` little-endian **signed `i16`** samples, row-major (`row = Z`, `col = X`), `1.0` world unit per cell.
- **World `.hgt`** (`z01.hgt`, `33,554,436` B exact): `4`-byte `u32` header (`version = 1`) + `4096 × 4096` signed `i16` samples.
- **Vertical scale**: `world_y = raw_i16 * 0.1` (`0.1` world units per `i16` step) `[CONFIRMED]` by sub-centimeter correlation with `NaviMeshData.nvi` vertex Y values and `z*.dat` object heights. Negative values represent underwater terrain or deep floating-island cliffs (down to `-387.1 m`).

## 2. `.akm` — Aika Map Sector (`197,208` B exact) `[CONFIRMED]`

| Offset | Size | Type | Field | Status | Notes |
|---:|---:|---|---|---|---|
| `0x00000` | 1 | `u8` | `zone_tag_len` | `[CONFIRMED]` | Length prefix of the zone tag, always `3` across observed sectors. It is not a format version. |
| `0x00001` | 3 | `[u8; 3]` | `zone_tag` | `[CONFIRMED]` | ASCII `"z01"`. |
| `0x00004` | 1 | `u8` | `sector_x` | `[CONFIRMED]` | Matches `XX` in filename. |
| `0x00005` | 1 | `u8` | `sector_y` | `[CONFIRMED]` | Matches `YY` in filename. |
| `0x00006` | 163,840 | `128×128 × 10 B` | `tiles` | `[CONFIRMED]` | Two-layer tile grid (`2.0` world units per cell, row-major `row = Z/2, col = X/2`). |
| `0x28006` | 33,282 | `129×129 × i16` | `vertex_heights` | `[CONFIRMED]` | Signed `i16` height grid (`world_y = raw * 0.1`). Adjacent sectors share exact border rows/columns (`col 128 == next col 0`, `row 128 == next row 0`; median seam error **`0.000 m`**). |
| `0x30208` | 64 | `[[u8; 4]; 16]` | `light_params` | `[CONFIRMED]` | Raw lighting groups; `environment_footer()` combines them with `tail_floats` below to build `AkmEnvironmentFooter`: `+0x00` `fog_color` (`[u8; 4]`, client `D3DCOLOR` fog color), `+0x04` `sky_texture_id` (`u16`; the client fetches a sky texture when the value is `< 0x800` and `10000` disables it), `+0x06` `weather_kind` (`u8`, observed `0, 1, 2, 3, 128`), `+0x07` unused (`u8`, never read), `+0x08` **`fog_start`** (`f32`, observed `-50..200`), `+0x0C` **`fog_end`** (`f32`, observed `80..400`), `+0x10`/`+0x14` `sun_diffuse`/`sun_ambient` (`[u8; 4]` light colors), `+0x18..+0x24` **`ambient_rgb_scale`** (`[f32; 3]`, observed `0.0..0.5`), `+0x24..+0x40` seven unclassified `[u8; 4]` groups `[UNKNOWN]`. |
| `0x30248` | 16 | `4 × f32` | `tail_floats` | `[UNKNOWN]` | Four trailing zone-environment floats (e.g. `(100.0, 1.0, 100.0, 1.0)` or `(200.0, 2.0, 100.0, 0.0)`). The client copies only 80 bytes of its 84-byte runtime record from the file; the final runtime word keeps its default `1.0f`. The "two (distance, rate) pairs" reading is unproven. |

### 10-Byte Tile Cell Layout (`tiles[z * 128 + x]`)

| Offset | Type | Field | Status | Notes |
|---:|---|---|---|---|
| `0x00` | `u16` | `layer0_tile_id` | `[CONFIRMED]` | Base terrain tile ID; `0` is valid and resolves to `tile00000.jit`. IDs `>= 4095` have no shipped tile textures in the current assets. |
| `0x02` | `u8` | `layer0_rot` | `[CONFIRMED]` | 8-way tile rotation/flip code (`0..7`). |
| `0x03` | `u8` | `pad_0x03` | `[CONFIRMED-UNUSED]` | Uninitialized C++ struct padding byte (client never reads it; shares float-MSB distribution on void `4095` tiles). |
| `0x04` | `u16` | `layer1_tile_id` | `[CONFIRMED]` | Secondary overlay tile ID (`0` = none; blended via the `JT33`/`JT35` BC2/BC3 texture alpha channel — `167/750` `LTile` textures carry alpha). |
| `0x06` | `u8` | `layer1_rot` | `[CONFIRMED]` | 8-way tile rotation/flip code (`0..7`). |
| `0x07` | `u8` | `pad_0x07` | `[CONFIRMED]` | Layer-1 `TTile` texture ID (`0..39`; the client clamps values above `0x27` to texture `0`). The historical name `pad_0x07` is misleading; `0xCD` appears because the client clamps it. |
| `0x08` | `u8` | `pad_0x08` | `[CONFIRMED]` | Layer-1 `TTile` atlas UV sub-rect index (`0..97`; the client clamps values above `0x61` to `0`). The historical name `pad_0x08` is misleading. |
| `0x09` | `u8` | `pad_0x09` | `[CONFIRMED-UNUSED]` | Uninitialized padding byte (`0` in `94.1%` of `layer1 != 0` cells; identical distribution when `layer1 == 0`; client never reads it). |

### Tile ID -> `Env/{LTile,MTile,STile}/*.jit` Mapping `[CONFIRMED]`

Tile IDs `0..4094` use a **triangular index over `40` terrain materials** (`0 <= a <= b < 40`) with `5` variants (`v = 0..4`) per pair:

```text
pair_index = tile_id / 5      # triangular index over (a, b) with 0 <= a <= b < 40
variant    = tile_id % 5      # 0..4
filename   = tile{a:02}{b:02}{v}.jit  (or MTile{a:02}{b:02}{v}.jit)
```

IDs `4095` `(39, 39, 0)` and `4096` `(39, 39, 1)` (and up to the client-supported `4099`) are syntactically valid, but the current assets ship no matching `Tile3939*` textures; `aika-formats` treats `>= 4095` as the texture-availability cutoff. Across all observed sectors, **`640 / 645` (`99.2%`)** of unique tile IDs resolve to `LTile`/`MTile`/`STile` (5 orphan IDs totaling 6 cells across the entire world). `LTile`, `MTile`, and `STile` are high/medium/small resolution versions of the same 750 tile textures.

Because glTF 2.0 does not natively express a 2-layer per-cell tile splat shader, `aika-convert` bakes the `128 × 128` two-layer tile grid into a single per-sector RGB PNG (`--tile-px <N>`, default `8` -> `1024 × 1024`; supports `16` -> `2048 × 2048`, `32` -> `4096 × 4096`) embedded as `baseColorTexture`. Layer 1 overlays layer 0 using the decoded `JT33`/`JT35` BC2/BC3 texture alpha channel (`SRCALPHA` / `INVSRCALPHA`), preferring `LTile` (`256 × 256`) when `tile_px > 8`.

## 3. `.clr` — Ground Color / Lightmap (`131,072` B exact) `[CONFIRMED]`

- `256 × 256` little-endian `u16` **RGB565** values (`R5 G6 B5`), named `sz01XXYY.clr` (or `z01XXYY.clr`).
- Neutral sectors are filled with `0x8430` (`RGB8 ≈ [132, 134, 132]`), matching Direct3D 9 `D3DTOP_MODULATE2X` lighting where 50% grey = `1.0×` neutral brightness.
- Exported as glTF `COLOR_0` (`VEC4`, normalized `UNSIGNED_BYTE`) scaled by `2×` (clamped to `255`) so neutral grey maps to white (`1.0`).

## 4. `.att` — Cell Attribute Bitmask (`131,072` B exact) `[CONFIRMED]`

- `256 × 256` little-endian `u16` bitmasks (`1.0 × 1.0` world unit per cell).
- World consolidated file: `Env/AttributeS01.dat` (`33,554,432` B = `4096 × 4096 × u16`), identical to `169 / 177` sector `.att` files (`8` sectors have localized patch differences).
- Client B contains one `0`-byte empty `z01.att` file, which is skipped with a warning during audits.
- Bits `9 (0x0200)`, `13 (0x2000)`, `14 (0x4000)`, and `15 (0x8000)` are **never set** (`0` cells across `23.07M` cells in both official clients) `[CONFIRMED]`. Bit `9 (0x0200)` is a **runtime-only dynamic occupancy/gate flag** toggled in memory and checked during pathfinding.

| Bit | Mask | Constant (`att_flags`) | Cells (Client A) | Sectors | Status | Evidence (`npcpos`, `MobPos`, `NaviMeshData.nvi`, `.hgt`, `z*.dat`) |
|---:|---|---|---:|---:|---|---|
| `0` | `0x0001` | `BLOCKED` | 6,804,533 (58.7%) | 176 | `[CONFIRMED]` | **Impassable / blocked cell** (`bit 0 == 0` is walkable). `0 / 505` NPCs (`0.0%`), `19 / 9,915` mob spawns (`0.2%`), and `69.9%` of NavMesh triangle centroids (`345,446 / 494,216`) lie on `bit 0 == 0`. |
| `1` | `0x0002` | `NO_PVP_OR_CASTLE` | 182,684 (1.6%) | 14 | `[CONFIRMED]` | Client-read restriction: `(flags & 6) != 0` blocks duels, and attack/target validation rejects cells with bit 1 or 2. The "no-PvP / castle" label is provisional. |
| `2` | `0x0004` | `TOWN_SAFE_ZONE` | 263,392 (2.3%) | 8 | `[CONFIRMED]` | **Major town safe zone**: checked by client for town-only actions; `163 / 505` NPCs (`32.3%`); covers all 4 main towns (`z011302`, `z010608`, `z010314`, `z010614`). |
| `3` | `0x0008` | `BATTLE_SUBZONE` | 23,368 (0.2%) | 3 | `[CONFIRMED]` | Client-read flag that skips effect/object spawning in the mesh-array loader (`if (flags & 8) return`). The "battle subzone" label is provisional. |
| `4` | `0x0010` | `DUNGEON_OR_INDOOR` | 408,402 (3.5%) | 13 | `[CONFIRMED]` | **Sheltered / indoor no-weather zone**: weather particle rendering is skipped when set; covers dungeon/interior sectors (`z011110`, `z011212`, `z011314`, `99.1%` `hgt >= 0`, `95.8%` NavMesh coverage). |
| `5` | `0x0020` | `REGION_FLAG_A` | 4,349,141 (37.5%) | 68 (60 full) | `[HYPOTHESIS]` | No client read located in the inspected decompilation; the "region flag A" label is data-derived (`Y = 05..15`). |
| `6` | `0x0040` | `SECONDARY_BLOCKED` | 147,356 (1.3%) | 20 | `[CONFIRMED]` | **Secondary pathfinding block**: tested alongside `BLOCKED` (`(att & 0x41) == 0`) during movement/pathfinding (`99.6%` also have `BLOCKED` set; `0` NPCs, `0` mobs). |
| `7` | `0x0080` | `SPECIAL_TERRAIN_ZONE` | 63,679 (0.5%) | 10 | `[CONFIRMED]` | Special terrain zone tested directly (`att == 0x80`) by client; covers contiguous forest/swamp patches (`z010608..z010808`; `8` NPCs, `64` mobs). |
| `8` | `0x0100` | `REGION_FLAG_B` | 2,775,193 (23.9%) | 44 (36 full) | `[CONFIRMED]` | Client-read zone that blocks teleportation (`(att & 0x100) != 0` → "Impossible to teleport to the area"). The "region flag B / nation-war" label is provisional. |
| `10` | `0x0400` | `SUBMERGED_BASIN` | 103,500 (0.9%) | 6 | `[HYPOTHESIS]` | No client read located in the inspected decompilation; the "submerged basin" label is data-derived (`97.3%` `hgt < 0`, `1.6%` NavMesh, `0` NPCs, `154` mobs). |
| `11` | `0x0800` | `SPECIAL_WAR_PAD` | 26,056 (0.2%) | 4 | `[HYPOTHESIS]` | No client read located in the inspected decompilation; the "war/arena pad" label is data-derived (`z010814` lava arena + 3 dock/gate strips). |
| `12` | `0x1000` | `FISHING_ALLOWED` | 17,433 (0.2%) | 11 | `[CONFIRMED]` | Client checks `(flags & 0x1000) != 0` to allow fishing; when clear it reports "Fishing is not allowed here". Data correlates with deep water (`80.5%` `hgt < 0`, `0.4%` NavMesh, `0` NPCs, `1` mob), but the bit's client meaning is fishing permission. |
