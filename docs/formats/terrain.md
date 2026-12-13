# Terrain & Sector Formats (`.hgt`, `.att`, `.clr`, `.akm`, `Env/*Tile`)

All world sectors are named `<client>/Env/z01XXYY.<ext>` where `(XX, YY)` are two-digit sector coordinates in `00..15` (`16 × 16` grid). Each sector spans **`256.0 × 256.0` world units** (`[CONFIRMED]`, proven by object positions in `z*.dat`, `NaviMeshData.nvi` coordinates, and `0.000 m` adjacent-sector seam continuity on `.akm`).

## 1. `.hgt` — Heightmap `[CONFIRMED]`

- **Sector `.hgt`** (`131,072` B exact): `256 × 256` little-endian **signed `i16`** samples, row-major (`row = Z`, `col = X`), `1.0` world unit per cell.
- **World `.hgt`** (`z01.hgt`, `33,554,436` B exact): `4`-byte `u32` header (`version = 1`) + `4096 × 4096` signed `i16` samples.
- **Vertical scale**: `world_y = raw_i16 * 0.1` (`0.1` world units per `i16` step) `[CONFIRMED]` by sub-centimeter correlation with `NaviMeshData.nvi` vertex Y values and `z*.dat` object heights. Negative values represent underwater terrain or deep floating-island cliffs (down to `-387.1 m`).

## 2. `.akm` — Aika Map Sector (`197,208` B exact) `[CONFIRMED]`

| Offset | Size | Type | Field | Status | Notes |
|---:|---:|---|---|---|---|
| `0x00000` | 1 | `u8` | `version` | `[CONFIRMED]` | Always `3` across all observed sectors. |
| `0x00001` | 3 | `[u8; 3]` | `zone_tag` | `[CONFIRMED]` | ASCII `"z01"`. |
| `0x00004` | 1 | `u8` | `sector_x` | `[CONFIRMED]` | Matches `XX` in filename. |
| `0x00005` | 1 | `u8` | `sector_y` | `[CONFIRMED]` | Matches `YY` in filename. |
| `0x00006` | 163,840 | `128×128 × 10 B` | `tiles` | `[CONFIRMED]` | Two-layer tile grid (`2.0` world units per cell, row-major `row = Z/2, col = X/2`). |
| `0x28006` | 33,282 | `129×129 × i16` | `vertex_heights` | `[CONFIRMED]` | Signed `i16` height grid (`world_y = raw * 0.1`). Adjacent sectors share exact border rows/columns (`col 128 == next col 0`, `row 128 == next row 0`; median seam error **`0.000 m`**). |
| `0x30208` | 64 | `16 × [u8; 4]` | `light_params` | `[HYPOTHESIS]` | Ambient/diffuse/fog RGBA/parameter words. |
| `0x30248` | 16 | `4 × f32` | `tail_floats` | `[UNKNOWN]` | Observed values like `(100.0, 1.0, 100.0, 1.0)` or `(200.0, 3.0, 100.0, 1.0)` (likely fog/view distances). |

### 10-Byte Tile Cell Layout (`tiles[z * 128 + x]`)

| Offset | Type | Field | Status | Notes |
|---:|---|---|---|---|
| `0x00` | `u16` | `layer0_tile_id` | `[CONFIRMED]` | Base terrain tile ID (`0` = unused, `4095/4096` = void sentinel). |
| `0x02` | `u8` | `layer0_rot` | `[HYPOTHESIS]` | 8-way rotation/flip code (`0..7`). |
| `0x03` | `u8` | `layer0_blend` | `[UNKNOWN]` | Range `0..255`; detail/blend parameter. |
| `0x04` | `u16` | `layer1_tile_id` | `[CONFIRMED]` | Secondary overlay tile ID (`0` = none). |
| `0x06` | `u8` | `layer1_rot` | `[HYPOTHESIS]` | 8-way rotation/flip code (`0..7`). |
| `0x07` | `u8` | `unk_0x07` | `[UNKNOWN]` | Always `0` in observed clients. |
| `0x08` | `u8` | `unk_0x08` | `[UNKNOWN]` | Range `0..61`; observed on cells with secondary overlays. |
| `0x09` | `u8` | `layer1_blend` | `[HYPOTHESIS]` | Secondary layer blend weight (`0..255`). |

### Tile ID -> `Env/{LTile,MTile,STile}/*.jit` Mapping `[CONFIRMED]`

Non-void tile IDs (`1..4094`) use a **triangular index over `40` terrain materials** (`0 <= a <= b < 40`) with `5` variants (`v = 0..4`) per pair:

```text
pair_index = tile_id / 5      # triangular index over (a, b) with 0 <= a <= b < 40
variant    = tile_id % 5      # 0..4
filename   = tile{a:02}{b:02}{v}.jit  (or MTile{a:02}{b:02}{v}.jit)
```

`4095` `(39, 39, 0)` and `4096` `(39, 39, 1)` are void/untextured sentinels. Across all observed sectors, **`640 / 645` (`99.2%`)** of unique non-void tile IDs resolve to `LTile`/`MTile`/`STile` (5 orphan IDs totaling 6 cells across the entire world). `LTile`, `MTile`, and `STile` are high/medium/small resolution versions of the same 750 tile textures.

Because glTF 2.0 does not natively express a 2-layer per-cell tile splat shader, `aika-convert` bakes the `128 × 128` two-layer tile grid into a single per-sector `1024 × 1024` RGB PNG (`tile_px = 8`) embedded as `baseColorTexture`.

## 3. `.clr` — Ground Color / Lightmap (`131,072` B exact) `[CONFIRMED]`

- `256 × 256` little-endian `u16` **RGB565** values (`R5 G6 B5`), named `sz01XXYY.clr` (or `z01XXYY.clr`).
- Neutral sectors are filled with `0x8430` (`RGB8 ≈ [132, 134, 132]`), matching Direct3D 9 `D3DTOP_MODULATE2X` lighting where 50% grey = `1.0×` neutral brightness.
- Exported as glTF `COLOR_0` (`VEC4`, normalized `UNSIGNED_BYTE`) scaled by `2×` (clamped to `255`) so neutral grey maps to white (`1.0`).

## 4. `.att` — Cell Attribute Bitmask (`131,072` B exact) `[CONFIRMED]`

- `256 × 256` little-endian `u16` bitmasks (world version: `Env/AttributeS01.dat`, `4096 × 4096 × u16`).
- Client B contains one `0`-byte empty `.att` file, which is skipped with a warning rather than failing the audit.

| Bit | Mask | Meaning | Status | Evidence (Rasterized NavMesh & Height) |
|---:|---|---|---|---|
| 0 | `0x0001` | Walkable terrain | `[CONFIRMED]` | Primary ground walkability flag. |
| 1 | `0x0002` | Safe zone / town / elevated walkable | `[HYPOTHESIS]` | `51.6%` NavMesh coverage (`0x0022` = `66.4%`). |
| 2 | `0x0004` | Shallow water | `[HYPOTHESIS]` | `80.5%` have `hgt < 0`. |
| 4 | `0x0010` | Deep water / submerged | `[HYPOTHESIS]` | `97.6%` have `hgt < 0`. |
| 5 | `0x0020` | Sector-wide zone flag A (field/PvP) | `[HYPOTHESIS]` | Always set on exact multiples of `65,536` (whole sectors). |
| 6 | `0x0040` | Underwater / riverbed | `[HYPOTHESIS]` | `99.9%` have `hgt < 0`. |
| 8 | `0x0100` | Sector-wide zone flag B (town/instance) | `[HYPOTHESIS]` | Always set on exact multiples of `65,536` (whole sectors). |
| 11 | `0x0800` | Special walkable pad / sanctuary | `[CONFIRMED]` | `100.0%` NavMesh coverage, `0.0%` underwater. |
| 12 | `0x1000` | Impassable deep water / ocean | `[CONFIRMED]` | `0.004%` NavMesh coverage, `100.0%` `hgt < 0`. |
