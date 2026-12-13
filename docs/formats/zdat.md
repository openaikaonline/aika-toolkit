# Sector Object Placement (`Env/z01XXYY.dat`)

Each sector placement file `<client>/Env/z01XXYY.dat` stores the static `.MS3` props, buildings, trees, rocks, and procedural grass billboards placed in sector `(XX, YY)`.

## Binary Layout `[CONFIRMED]`

- **Header (`2` B)**: `u8 sector_x`, `u8 sector_y` (matches `XX, YY` in filename).
- **Records (`N × 40` B)**: `N = (file_size - 2) / 40`. Every observed `z*.dat` across both clients (`177` in Client A, `175` in Client B) satisfies `(file_size - 2) % 40 == 0` with `0` trailing bytes.

### 40-Byte Placement Record

| Offset | Size | Type | Field | Status | Notes |
|---:|---:|---|---|---|---|
| `0x00` | 4 | `u32` | `mesh_id` | `[CONFIRMED]` | 0-based record index into `Objects/MeshList.bin` (`96`-byte records). |
| `0x04` | 4 | `f32` | `pos_x` | `[CONFIRMED]` | Sector-local X in `[0.0, 256.0]` (D3D9 LH). |
| `0x08` | 4 | `f32` | `pos_z` | `[CONFIRMED]` | Sector-local Z in `[0.0, 256.0]` (D3D9 LH). |
| `0x0C` | 4 | `f32` | `pos_y` | `[CONFIRMED]` | World elevation Y (`+Y` up, matches `hgt * 0.1` with median offset `-0.20 m`). |
| `0x10` | 12 | `[f32; 3]` | `rot_rad` | `[HYPOTHESIS]` | Euler angles in radians (`[yaw_y, pitch_x, roll_z]`). |
| `0x1C` | 4 | `u32` | `color_flags` | `[UNKNOWN]` | Almost always `0xFFFFFFFF` (`> 99.98%` of records). |
| `0x20` | 4 | `f32` | `scale_xz` | `[CONFIRMED]` | Horizontal scale factor (`X` and `Z`). |
| `0x24` | 4 | `f32` | `scale_y` | `[CONFIRMED]` | Vertical scale factor (`Y`). |

## Resolution & Procedural Grass Billboards (`GR*`) `[CONFIRMED]`

Across all `177` sectors in Client A (`134,432` placed instances):
- **`134,350 / 134,432` (`99.94%`)** resolve to a non-empty entry in `Objects/MeshList.bin`.
- **`52,023`** resolve to an existing `.MS3` mesh file on disk (`Objects/`, `Effect/`, or `Mesh/`) and are instanced in the exported glTF 2.0 `.glb` via shared `meshes` referenced by multiple `nodes`.
- **`82,409` (`206` unique IDs)** have no `.MS3` file on disk; the vast majority are `Objects\GR*.MS3` entries (procedural ground-grass billboards that only ship `Texture/GR*.jit` sprites and are synthesized by the engine at runtime). All unresolved IDs are reported in `<sector>_objects.json` and `<sector>_report.json`.

## Objects-on-Terrain Validation `[CONFIRMED]`

Measuring `pos_y - terrain_y(pos_x, pos_z)` across all `134k+` placed objects in both clients yields:
- **Client A**: `p10 = -0.82 m`, **`median = -0.20 m`**, `p90 = +0.08 m`.
- **Client B**: `p10 = -0.81 m`, **`median = -0.20 m`**, `p90 = +0.08 m`.

The slight negative median (`-0.20 m`) is intentional artist grounding so buildings, rocks, and tree trunks embed cleanly into sloped terrain without floating.
