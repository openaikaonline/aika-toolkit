# Coordinate System, Winding, and UV Conventions

This document records the empirically verified spatial and texture conventions used when converting Aika Online Direct3D 9 assets into glTF 2.0 (`.glb`).

---

## 1. Up Axis: `+Y` Up `[CONFIRMED]`

Measured directly on official `.MS3` meshes:
- `Objects/aqdsF015.MS3` (building/courtyard): `X ∈ [-34.1, +35.5]`, **`Y ∈ [-0.6, +28.1]`** (ground near `0`, roof at `+28.1`), `Z ∈ [-34.2, +31.8]`.
- `Objects/kahlF0042.MS3` (structure): `X ∈ [-13.1, +13.0]`, **`Y ∈ [-1.0, +14.2]`**, `Z ∈ [-6.9, +7.7]`.
- `Objects/airship01.MS3` (airship): `X ∈ [-18.2, +18.2]` (port/starboard symmetric), **`Y ∈ [-8.0, +44.8]`** (keel to balloon top), `Z ∈ [-60.1, +24.1]` (bow/stern).

Both Aika Online (Direct3D 9) and glTF 2.0 use **`+Y` up**, so no X/Y/Z axis swap is required.

---

## 2. Handedness & Triangle Winding `[CONFIRMED]`

- **Source (Direct3D 9)**: Left-handed (`+X` right, `+Y` up, `+Z` forward/into screen).
- **Target (glTF 2.0)**: Right-handed (`+X` right, `+Y` up, `+Z` toward viewer), CCW front-facing triangles.

### Empirical Verification on Stored Normals
Across `39,725` triangles in five `pos_normal_uv` / `pos_normal_uv_lightmap` `.MS3` meshes (`airship01.MS3`, `aqdsF015.MS3`, `kahlF0042.MS3`, `FFSHD00017.MS3`, `FFSHD00020.MS3`), **100.00% (`39,725 / 39,725`)** satisfy:

$$((p_1 - p_0) \times_{\text{RH}} (p_2 - p_0)) \cdot n_{\text{avg}} > 0$$

### Applied Conversion (`aika-convert::meshes`)
To convert from left-handed D3D9 to right-handed glTF 2.0 without mirroring the scene:
1. **Position**: `(x, y, z) -> (x, y, -z)`
2. **Normal**: `(nx, ny, nz) -> (nx, ny, -nz)` (normalized to unit length)
3. **Triangle winding**: `(i0, i1, i2) -> (i0, i2, i1)`

Because reflecting one axis has determinant `-1` and swapping two triangle indices negates the cross product a second time, the converted right-handed geometric normal agrees 100% with the converted vertex normal:

$$((p'_2 - p'_0) \times_{\text{RH}} (p'_1 - p'_0)) \cdot n' = ((p_1 - p_0) \times_{\text{RH}} (p_2 - p_0)) \cdot n > 0$$

For `.MS3` variants without stored normals (`pos_uv`, `pos_uv_lightmap`, `pos_color_uv`, `pos_color_uv_lightmap`), smooth area-weighted vertex normals are computed directly in right-handed glTF space from the flipped triangles `(i0, i2, i1)`.

---

## 3. Texture Coordinates (UVs): No V-Flip for glTF 2.0 `[CONFIRMED]`

Measured on vertical wall/hull edges (`|Δy| > 0.5`, `0.05 < |Δv| < 0.9`):
- `Objects/aqdsF015.MS3`: **`5,522 / 6,922` (79.8%)** have `Δy > 0 ⇒ Δv < 0` (`V = 0` at top of wall, `V = 1` at bottom).
- `Objects/airship01.MS3`: **`6,038 / 9,676` (62.4%)** have `Δy > 0 ⇒ Δv < 0`.

This confirms `.MS3` uses the standard **Direct3D 9 top-left UV origin** (`(0, 0)` = top-left of texture, `+V` downward). Because the **glTF 2.0 specification (§3.7.2.1)** also defines `(0, 0)` at the **top-left** of the image (`+V` downward), UVs are exported directly as `(u, v)` with **no V-flip**. (Tools targeting OpenGL/OBJ, which use bottom-left `(0, 0)`, would flip `v -> 1.0 - v`; glTF 2.0 does not.)
