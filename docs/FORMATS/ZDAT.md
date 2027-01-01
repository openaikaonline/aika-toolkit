# Sector Object Placement (`Env/z01XXYY.dat`)

Placement files describe where static objects belong in a sector. Read this alongside [terrain](TERRAIN.md) when reconstructing a map.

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
| `0x10` | 12 | `[f32; 3]` | `rot_rad` | `[HYPOTHESIS]` | Euler angles in radians passed sequentially to the client's rotation setter. Empirical data supports `rot_rad[0]` as **yaw around `+Y`** (on `z011302`: `259` yaw-only vs `0` pitch-only / `0` roll-only). The exact pitch/roll axis mapping for `rot_rad[1]` and `rot_rad[2]` cannot be proven statically because the matrix builder is runtime-initialized. |
| `0x1C` | 4 | `u32` | `color_flags` | `[CONFIRMED]` | Two `u16` water-surface texture IDs (`0xFFFFFFFF` on `134,355 / 134,432` = `99.943%`; non-`0xFFFFFFFF` entries occur on `WATER00003.ms2` / `WATER00008.MS3` planes, values `401..494`, high word `0xFFFF` when single). Only the `JWater2` meshes `0x1452`/`0x1453` consume them as texture indices `< 0x800`. The historical name `color_flags` is misleading; they are not colors. |
| `0x20` | 4 | `f32` | `scale_xz` | `[CONFIRMED]` | For generic props the client copies this single value into both mesh-renderer scale fields, producing a uniform `(s, s, s)` scale. |
| `0x24` | 4 | `f32` | `scale_y` | `[CONFIRMED]` | Raw `+0x24` float, legacy field name. The generic client path ignores it; only the special object types `0x1452`, `0x1453`, `0x1458`, and `0x1459` read it. It is not a generic vertical scale. |

## Resolution & Procedural Grass Billboards (`GR*`) `[CONFIRMED]`

Across all `177` sectors in Client A (`134,432` placed instances):

- **`134,350 / 134,432` (`99.94%`)** resolve to a non-empty entry in `Objects/MeshList.bin`.
- **`52,023`** resolve to an existing `.MS3` mesh file on disk (`Objects/`, `Effect/`, or `Mesh/`) and are instanced in the exported glTF 2.0 `.glb` via shared `meshes` referenced by multiple `nodes`.
- **`72,402 / 72,402` (`100.0%`, `32` unique `Objects\GR*.MS3` names)** match `Texture/<stem>.jit` sprites on disk and are synthesized by `aika-convert map` as shared double-sided crossed-quad (X-card) `MASK` (`alphaCutoff = 0.5`) grass meshes instanced at each placement's exact transform (disable with `--no-grass`).
- Within the `134,350` placements with a resolved non-empty `MeshList` entry, **`9,925` (`164` unique IDs)** lack an `.MS3` or `GR*` sprite on disk (mostly effect/tree placeholders such as `efpartfirefly01.ms3`, `tr02010101.ms3`, `efconpacion01.ms3`) and are reported in `<sector>_objects.json` and `<sector>_report.json`.
- The remaining **`82`** placements have no resolved non-empty `MeshList` entry. Together with the `9,925` above, **`10,007` of `134,432` (`7.44%`)** placements have no exported mesh or `GR*` sprite.

## Objects-on-Terrain Validation `[CONFIRMED]`

Measuring `pos_y - terrain_y(pos_x, pos_z)` across all `134k+` placed objects in both clients yields:

- **Client A**: `p10 = -0.82 m`, **`median = -0.20 m`**, `p90 = +0.08 m`.
- **Client B**: `p10 = -0.81 m`, **`median = -0.20 m`**, `p90 = +0.08 m`.

The slight negative median (`-0.20 m`) is intentional artist grounding so buildings, rocks, and tree trunks embed cleanly into sloped terrain without floating.

## Optional Water-Plane Scale Overrides (`Env/z01XXYY.scl`) `[CONFIRMED]`

A sector may carry an optional companion `<client>/Env/z01XXYY.scl` file (`u32 count` + `count × [f32; 2]` `(scale_x, scale_z)` pairs) applied sequentially to water-plane placements in that sector. Across both official clients, `1` file (`Env/z011102.scl`, `2` entries: `(0.5, 0.5)` and `(0.8, 0.8)`) is present and applied automatically during `aika-convert map` assembly.
