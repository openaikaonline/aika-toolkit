# Static Mesh Format (`.MS3`)

Static objects such as buildings and props use `.MS3` meshes. This reference covers the observed layout; see [object placement](ZDAT.md) for how meshes are placed in a map sector.

This document specifies the binary layout of Aika Online static mesh files (`.MS3`, located in `<client>/Objects/`, `<client>/Effect/`, and `<client>/Mesh/`), implemented in `aika-formats::ms3`.

The parser was checked against `2,879` `.MS3` files in `header12_suffix6_sl304` and `2,862` `.MS3` files in `header12_suffix11_sl72` (`5,741 / 5,741` parsed with `0` failures). A successful parse does not prove the meaning of every field. No `.MS3` file in either client carries skeletal bone/skinning data.

---

## 1. File Header (`0x00..0x1C`, 28 bytes) `[CONFIRMED]`

| Offset | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u32` | `magic` | `[CONFIRMED]` | Always `2222` (`0x000008AE`), read from `profile.formats.ms3.magic`. |
| `0x04` | `u32` | `render_flag_0x04` | `[CONFIRMED]` | Observed `0` or `1`; stored as a per-mesh render property by the client. |
| `0x08` | `i32` | `render_layer_0x08` | `[CONFIRMED]` | Observed `-1`, `0`, `1`, `2`, `3`, `4`, `5`, `6`; non-zero values switch the client's render bucket. |
| `0x0C` | `u32` | `has_lightmap` | `[CONFIRMED]` | `0` = single UV set; `1` = secondary lightmap UV (`TEXCOORD_1`) present. |
| `0x10` | `u32` | `texture_group_count` | `[CONFIRMED]` | Number of texture slot groups following the header (`1..4` observed). |
| `0x14` | `u32` | `mesh_count` | `[HYPOTHESIS]` | Editor hint for the number of sequential geometry chunks (`0` or `1` => 1 chunk; `2` observed in `Objects/MT08700006.MS3`). The inspected client loader parses a single geometry chunk and never reads this field; the toolkit uses it to parse multiple chunks. |
| `0x18` | `u32` (`u16` + `u16`) | `vertex_flags` | `[CONFIRMED]` | Two `u16` booleans: `has_normals` (`0x18`) and `has_colors` (`0x1A`), read together as `0x0`, `0x1`, `0x10000`, or `0x10001` (see §3). Combined with `has_lightmap`, selects D3D9 FVF `{0x102, 0x112, 0x142, 0x152, 0x202, 0x212, 0x242}`. |

---

## 2. Texture Slot Table (`0x1C..`) `[CONFIRMED]`

Repeated `texture_group_count` times:

| Field | Type | Status | Notes |
| :--- | :--- | :--- | :--- |
| `declared_count` | `u32` | `[CONFIRMED]` | Number of diffuse texture slots (`0` still stores 1 slot of 50 B). |
| `lightmap` | `char[50]` (optional) | `[CONFIRMED]` | Present **only** when `has_lightmap != 0` **and** `vertex_flags != 0x1`. Null-terminated CP1252 texture name (e.g. `200_F2LIGHTINGMAP.TGA`). |
| `textures` | `max(declared_count, 1) x char[50]` | `[CONFIRMED]` | Null-terminated CP1252 texture names (e.g. `lofd00044.tga`, `tr06030401_1.dds`). Trailing bytes past the first NUL are uninitialized heap padding (`0x00` or `0xCD`). |

Slot names retain **artist authoring source filenames** (`.psd`, `.tga`, `.dds`, `.jpg`, `.jit`), not on-disk client filenames; at runtime `aika-convert` strips the extension and resolves each slot by case-insensitive stem through `Texture/MeshTextureList.bin` (with a fallback scan of `<client>/Texture/`, `<client>/Effect/`, `<client>/Objects/`, and `<client>/UI/` for `.jit` files).

---

## 3. Geometry Chunks (`max(mesh_count, 1)` chunks) `[CONFIRMED]`

Each geometry chunk begins with a 34-byte header:

| Offset (chunk) | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u16` | `chunk_type` | `[CONFIRMED]` | Must be `0` across all valid `.MS3` files (client rejects non-zero values as invalid format). |
| `0x02` | `u32` | `position_count` | `[CONFIRMED]` | Number of unique 3D positions in indexed-position layouts. |
| `0x06` | `u32` | `vertex_count` | `[CONFIRMED]` | Number of vertices in the vertex buffer. |
| `0x0A` | `u32` | `triangle_count` | `[CONFIRMED]` | Number of triangles (`3 * triangle_count` `u16` indices). |
| `0x0E` | `u32` | `normal_count` | `[CONFIRMED]` | Normal count metadata word. |
| `0x12` | `[f32; 3]` | `bounding_center` | `[CONFIRMED]` | Local bounding-box center `[cx, cy, cz]` stored onto the mesh object. |
| `0x1E` | `u32` | `reserved_0x1e` | `[CONFIRMED-UNUSED]` | Skipped by the client when advancing `+0x22` bytes to the vertex stream. |

### Vertex Layouts by `(vertex_flags, has_lightmap)` `[CONFIRMED]`

Two storage paradigms are used depending on `vertex_flags`:

1. **Indexed-Position Layouts (`vertex_flags = 0x0` or `0x10000`)**:
   - First: `position_count x [f32; 3]` raw positions (`12` B each).
   - Second: `vertex_count` interleaved vertex records referencing `pos_idx: u32` into the position table.

2. **Split-Stream Direct Layouts (`vertex_flags = 0x1` or `0x10001`)**:
   - First: `vertex_count x ([f32; 3] pos, [f32; 3] normal)` (`24` B each).
   - Second: `vertex_count` UV records (`8` B or `16` B each); `0x10001` uses `12` B `(u, v, bgra)`.

| Variant Name | `vertex_flags` | `has_lightmap` | Stream Layout | Bytes / Vertex | Observed Count (Client A / B) |
| :--- | :---: | :---: | :--- | ---: | :---: |
| `pos_uv` | `0x0` | `0` | `npos*12` + `nvert * (u32 pos_idx, f32 u, f32 v)` | 12 B (+pos) | 126 / 120 |
| `pos_uv_lightmap` | `0x0` | `1` | `npos*12` + `nvert * (u32 pos_idx, f32 u, f32 v, f32 lu, f32 lv)` | 20 B (+pos) | 921 / 924 |
| `pos_color_uv` | `0x10000` | `0` | `npos*12` + `nvert * (u32 pos_idx, f32 u, f32 v, u32 bgra)` | 16 B (+pos) | 419 / 430 |
| `pos_color_uv_lightmap` | `0x10000` | `1` | `npos*12` + `nvert * (u32 pos_idx, f32 u, f32 v, f32 lu, f32 lv, u32 bgra)` | 24 B (+pos) | 137 / 137 |
| `pos_normal_uv` | `0x1` | `0` | `nvert * (pos[3], nrm[3])` + `nvert * (f32 u, f32 v)` | 32 B | 1,273 / 1,248 |
| `pos_normal_uv_lightmap` | `0x1` | `1` | `nvert * (pos[3], nrm[3])` + `nvert * (f32 u, f32 v, f32 lu, f32 lv)` | 40 B | 3 / 3 |
| `pos_normal_color_uv` | `0x10001` | `0` | `nvert * (pos[3], nrm[3])` + `nvert * (f32 u, f32 v, u32 bgra)` | 36 B | 0 / 0 (client-supported) |

Vertex colors (`bgra`) are stored in Direct3D 9 `D3DCOLOR` byte order (`[B, G, R, A]` in little-endian memory) and swizzled to `[R, G, B, A]` for glTF `COLOR_0`.

### Non-Finite UV Floats (`NaN`) in Raw `.MS3` Files `[CONFIRMED]`

A systematic scan of all `.MS3` files revealed raw `NaN` floats exclusively in UV fields (never in `position` or `normal`), concentrated in `pos_color_uv` and `pos_color_uv_lightmap` effect/prop meshes:

| Profile | Total `.MS3` | Files with `NaN` (any) | Files with `NaN` in `uv` (`TEXCOORD_0`) | Files with `NaN` in `lightmap_uv` (`TEXCOORD_1`) | `NaN` in `position` / `normal` |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `header12_suffix6_sl304` | 2,879 | **555** | 418 (`50,842` verts) | 137 (`29,527` verts) | 0 / 0 |
| `header12_suffix11_sl72` | 2,862 | **566** | 429 (`52,517` verts) | 137 (`29,527` verts) | 0 / 0 |

Because glTF 2.0 forbids `NaN`/`Infinity` in float accessors (`ACCESSOR_INVALID_FLOAT`), `aika-convert` sanitizes non-finite UV components to `0.0` during IR conversion.

---

## 4. Index Buffer & Subset Table `[CONFIRMED]`

- **Index buffer**: `triangle_count x [u16; 3]` (`6` bytes per triangle), indexing `0..vertex_count`.
- **Subset table**:
  - `u16 subset_count`
  - `subset_count` records of **40 bytes** each:

| Offset (subset) | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u16` | `texture_index` | `[CONFIRMED]` | Index into the primary texture group's diffuse slots. |
| `0x02` | `u16` | `num_faces` | `[CONFIRMED]` | Number of triangles drawn with this material. |
| `0x04` | `u32` | `start_face` | `[CONFIRMED]` | Starting triangle index in the index buffer. |
| `0x08` | `u32` | `num_verts` | `[CONFIRMED]` | Vertex count span for this subset. |
| `0x0C` | `u32` | `start_vert` | `[CONFIRMED]` | Starting vertex index span for this subset. |
| `0x10` | `[f32; 6]` | `bbox` | `[CONFIRMED]` | Per-subset AABB stored in order `[max_x, min_x, max_y, min_y, max_z, min_z]`. |

### Empty Effect Placeholders `[CONFIRMED]`

Two effect files (`Effect/MeshValhallaCircle00.MS3` and `Effect/MeshValhallaGate04.MS3`) have `vertex_count = 0` and omit `subset_count`, ending directly with a 24-byte uninitialized AABB (`±3.4e38`). `aika-formats::ms3` flags these as `is_empty_placeholder = true` and `aika-convert mesh` skips `.glb` emission for them while reporting their count.

---

## 5. Cross-Version Differences `[CONFIRMED]`

The `.MS3` binary structure (`magic = 2222`, 28-byte header, 50-byte texture slots, 7 vertex layouts (six observed plus one client-supported), 40-byte subsets) is **identical** between `header12_suffix6_sl304` and `header12_suffix11_sl72`. Only the set of shipped files and occasional texture assets differ between client versions.
