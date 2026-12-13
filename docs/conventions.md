# Coordinate System, Winding, and UV Conventions

This document records the empirically and visually verified spatial, winding, and texture coordinate conventions used when converting Aika Online Direct3D 9 assets into glTF 2.0 (`.glb`).

---

## 1. Summary of Verified Conventions

All four conventions below (`+Y` up, `(x, y, -z)` handedness conversion with `(i0, i2, i1)` triangle winding flip, and no UV V-flip) were independently confirmed by importing the generated M2 `.glb` files directly into Blender.

| Convention | Source (`.MS3`, D3D9) | Target (`.glb`, glTF 2.0) | Applied Transform | Status |
| :--- | :--- | :--- | :--- | :--- |
| **Up Axis** | `+Y` up | `+Y` up | None (no axis swap) | `[CONFIRMED]` |
| **Handedness** | Left-handed (`+X` right, `+Y` up, `+Z` forward) | Right-handed (`+X` right, `+Y` up, `+Z` toward viewer) | `(x, y, z) -> (x, y, -z)` and `(nx, ny, nz) -> (nx, ny, -nz)` | `[CONFIRMED]` |
| **Triangle Winding** | `((p1 - p0) x (p2 - p0)) . n > 0` | CCW front-facing (`((p'2 - p'0) x (p'1 - p'0)) . n' > 0`) | `(i0, i1, i2) -> (i0, i2, i1)` | `[CONFIRMED]` |
| **UV Origin** | Top-left `(0, 0)`, `+V` downward | Top-left `(0, 0)`, `+V` downward (glTF 2.0 §3.7.2.1) | `(u, v) -> (u, v)` (**no V-flip**) | `[CONFIRMED]` |
| **Bone Matrices (`.msh`)** | Row-major D3D9 IBM (`v_bone = v_mesh * IBM_d3d`) | Column-major glTF IBM (`v_bone = IBM_gltf * v_mesh`) | `IBM_gltf = S * IBM_d3d^T * S` (negate indices `{2,6,8,9,11,14}`) | `[CONFIRMED]` |
| **Animation Keys (`.an2`)** | Local-to-parent D3D9 LH (`t`, `q_xyzw`, optional `s`) | Local-to-parent glTF RH (`30` FPS, `LINEAR`) | `t' = [tx, ty, -tz]`, `q' = normalize([-qx, -qy, qz, qw])`, `s' = s` | `[CONFIRMED]` |

For `.MS3` variants without stored normals (`pos_uv`, `pos_uv_lightmap`, `pos_color_uv`, `pos_color_uv_lightmap`), smooth area-weighted vertex normals are computed directly in right-handed glTF space from the flipped triangles `(i0, i2, i1)`.

Non-finite vertex floats (`NaN` / `±inf`) present in a subset of raw `.MS3` UV streams are sanitized to `0.0` (and normals to `[0.0, 1.0, 0.0]`) so all exported `.glb` accessors pass Khronos `gltf-validator` with zero errors.

---

## 2. Per-Mesh Verification Evidence Table

All meshes below were verified across both client profiles (`header12-suffix6-sl304` and `header12-suffix11-sl72`), inspected via the outward-normal test and/or visually in the 39-mesh orthographic (`Front | Side | Top`) software-rasterized contact sheet (`<output_dir>/meshes/contact_sheet_m2.png`, with CCW back-face culling enabled).

| Mesh (relative to `<client>/`) | Category | Up Axis (`+Y`) Evidence | Winding / Outward Normal Evidence | UV Orientation Evidence | Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `Effect/MeshPCMarkSelling02.MS3` | Emblem / readable text (`PCMarkSelling.jit`) | `Y ∈ [-0.30, +0.30]`, coin stands vertically | Visually solid under CCW culling; reads mirrored from one side **by design** (artist applied identical planar UV projection `u = f(z)` to both `+X` and `-X` faces, so `-X` reads forwards and `+X` reads mirrored in RH space) | **Visual `[CONFIRMED]`** (contact sheet + Blender import): `"AIKA"` and `"AIKA ONLINE"` render **upright** (`y=+0.30 -> v=0.033`, `y=-0.30 -> v=0.967`), gold tail loop at bottom | `[CONFIRMED]` |
| `Objects/airship01.MS3` | Airship (18 subsets, `pos_normal_uv`) | `X ∈ [-18.2, +18.2]` symmetric, `Y ∈ [-8.0, +44.8]` (keel to balloon), `Z ∈ [-60.1, +24.1]` | `20,397 / 20,397` triangles (`100.0%`) outward normal match; visually intact in contact sheet | `6,038 / 9,676` (`62.4%`) vertical edges have `Δy > 0 ⇒ Δv < 0` | `[CONFIRMED]` |
| `Objects/aqdsF015.MS3` | Courtyard/building (`pos_normal_uv`) | `X ∈ [-34.1, +35.5]`, `Y ∈ [-0.6, +28.1]` (ground to roof), `Z ∈ [-34.2, +31.8]` | `17,676 / 17,676` triangles (`100.0%`) outward normal match | `5,522 / 6,922` (`79.8%`) vertical edges have `Δy > 0 ⇒ Δv < 0` | `[CONFIRMED]` |
| `Objects/kahlF0042.MS3` | Structure (`pos_normal_uv_lightmap`) | `X ∈ [-13.1, +13.0]`, `Y ∈ [-1.0, +14.2]`, `Z ∈ [-6.9, +7.7]` | `1,090 / 1,090` triangles (`100.0%`) outward normal match | Visually upright walls/trim in contact sheet | `[CONFIRMED]` |
| `Mesh/FFSHD00017.MS3` | Paladin shield (`pos_normal_uv`) | Top-edge normals `mean(ny) = +1.00` | `198 / 198` triangles (`100.0%`) outward normal match | — | `[CONFIRMED]` |
| `Objects/FFSHD00020.MS3` | Shield (`pos_normal_uv`) | `Y ∈ [0.0, +0.1]` | `364 / 364` triangles (`100.0%`) outward normal match | — | `[CONFIRMED]` |
| `Objects/lakiac0001.MS3` | Town building (27 subsets, `pos_uv_lightmap`) | Pointed gables & roofs at `+Y`, ground floor at `Y ≈ 0` (visual) | Smooth RH normals from flipped winding; exterior walls solid under CCW culling | Roof tiles on top, timber framing & windows upright on lower stories (visual) | `[CONFIRMED]` |
| `Objects/latower001.MS3` | Watchtower (`pos_uv_lightmap`) | Conical thatched roof at `+Y`, stone base at bottom (visual) | Exterior cylindrical hull solid under CCW culling | Stone base / timber mid-section / thatch roof aligned vertically (visual) | `[CONFIRMED]` |
| `Objects/eventF001.MS3` | Decorated Christmas tree (`pos_uv`) | Red bow at top (`+Y`), wide foliage base at bottom (visual) | Conical foliage solid under CCW culling | Ornaments & top bow upright (visual) | `[CONFIRMED]` |
| `Objects/lakbridge1.MS3` | Stone bridge (`pos_uv_lightmap`) | Roadway at `+Y`, arch underneath (visual) | Bridge deck & arch solid under CCW culling | Masonry & moss hanging downward (visual) | `[CONFIRMED]` |
| `Objects/SFRIF00001.MS3` | Asymmetric rifle (`pos_normal_uv`) | Scope/sights on `+Y`, trigger guard below (visual) | Outward normals & CCW culling clean | Barrel/stock textures aligned (visual) | `[CONFIRMED]` |

---

## 3. Algebraic Justification of Winding Flip

Let $M = \operatorname{diag}(1, 1, -1)$ be the Z-reflection from D3D9 left-handed coordinates to glTF right-handed coordinates ($\det M = -1$). For any triangle $(p_0, p_1, p_2)$ with edges $e_1 = p_1 - p_0$ and $e_2 = p_2 - p_0$:

$$(M e_2) \times_{\text{RH}} (M e_1) = -(\det M)\, M (e_1 \times_{\text{RH}} e_2) = +M (e_1 \times_{\text{RH}} e_2)$$

Taking the dot product with the transformed vertex normal $n' = M n$:

$$((p'_2 - p'_0) \times_{\text{RH}} (p'_1 - p'_0)) \cdot n' = (e_1 \times_{\text{RH}} e_2) \cdot n > 0$$

Thus negating `Z` and swapping `(i1, i2)` preserves outward normal orientation on 100% of triangles while producing right-handed glTF geometry.

## Terrain, Placed Objects & NavMesh (`M5`) `[CONFIRMED]`

- **Sector footprint**: `256.0 × 256.0` world units (`col = X`, `row = Z`), mapped to glTF RH `[x, y, -z]` (`x ∈ [0, 256]`, `z_gltf ∈ [-256, 0]`).
- **Height scale**: `.hgt` (`256×256` `i16`) and `.akm` (`129×129` `i16`) use signed 16-bit heights with `world_y = raw_i16 * 0.1` (`+Y` up). Adjacent `.akm` sectors share exact border rows/columns (`median seam error = 0.000 m`).
- **Terrain winding**: CCW triangles `(v00, v10, v11)` and `(v00, v11, v01)` with `Z = -wz` produce strictly upward-facing normals (`avg_ny = 0.68..1.00` across all exported sectors).
- **Placed objects (`z*.dat`)**: sector-local `[pos_x, pos_y, -pos_z]`, scale `[scale_xz, scale_y, scale_xz]`, Euler `[yaw, pitch, roll]` converted under Z-reflection (`-yaw, -pitch, +roll`). Median vertical offset relative to terrain is `-0.20 m` across `134k+` objects in both clients.
- **NavMesh (`NaviMeshData.nvi`)**: sector-local `[x, y, -z]` with flipped winding `(i0, i2, i1)`.

