# Global Navigation Mesh (`Env/NaviMeshData.nvi`)

`<client>/Env/NaviMeshData.nvi` (`9,675,802` B in both reference clients) stores the triangulated walkable navigation mesh for all `146` navigable sectors, subdivided into `8 × 8` sub-cells per sector.

## Binary Layout `[CONFIRMED]`

| Offset / Structure | Type | Field | Status | Notes |
|---|---|---|---|---|
| `0x00` | `u32` | `magic` | `[CONFIRMED]` | `7777` (`0x00001E61`). |
| `0x04` | `u32` | `sector_groups` | `[CONFIRMED]` | `146` sector groups. |
| For each group: | `u32` | `inner_count` | `[CONFIRMED]` | Number of sub-cells in this sector group. |
| For each cell: | `u32` | `sector_x` | `[CONFIRMED]` | Sector `XX` (`1..15`). |
| | `u32` | `sector_y` | `[CONFIRMED]` | Sector `YY` (`1..15`). |
| | `u32` | `sub_x` | `[CONFIRMED]` | Sub-cell X (`0..7`). |
| | `u32` | `sub_y` | `[CONFIRMED]` | Sub-cell Y (`0..7`). |
| | `u32` | `vertex_count` | `[CONFIRMED]` | Number of `Vec3` vertices in this sub-cell. |
| | `[f32; 3] * vertex_count` | `vertices` | `[CONFIRMED]` | Sector-local D3D9 LH `[x, y_up, z]` (`x, z ∈ [0, 256]`, `y` matches `hgt * 0.1` on ground and bridge deck elevation on structures). |
| | `u32` | `tri_count` | `[CONFIRMED]` | Number of triangles. |
| | `[u16; 3] * tri_count` | `triangles` | `[CONFIRMED]` | 0-based indices into `vertices`. |

Both clients parse `9,675,802 / 9,675,802` bytes (`0` trailing bytes): `4,814` cells, `543,690` vertices, `505,899` triangles, `0` out-of-range indices.

## Coordinate Conversion & `.att` Overlap `[CONFIRMED]`

- Converted to glTF 2.0 RH by `(x, y, z) -> (x, y, -z)` and flipping triangle winding `(i0, i1, i2) -> (i0, i2, i1)`.
- Rasterizing all `505,899` NavMesh triangles onto the `256 × 256` `.att` grids (`1.68M` cells):
  - **`57.0%`** fall on cells with `.att` `WALKABLE | SAFE_OR_OBJECT_WALK | SPECIAL_WALKABLE` (the remainder are elevated bridges, stairs, and indoor dungeon floors where underlying terrain `.att` is `0`).
  - Only **`0.004%`** overlap `DEEP_WATER_BLOCKED` (`0x1000`).
