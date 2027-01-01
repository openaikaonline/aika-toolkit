# Skinned Mesh Format (`.msh`)

Skinned `.msh` parts are used with a [skeleton](BON.md) to assemble characters and creatures. This page describes their observed vertex, bone, and index data.

This document specifies the binary layout of Aika Online skinned mesh files (`<client>/Mesh/*.msh`), implemented in `aika-formats::msh`.

Validated byte-for-byte against **100%** of `.msh` files in both official clients (`11,888 / 11,888` exact size & structural pass, `0` bind-pose identity failures):

- `header12_suffix6_sl304`: `5,937 / 5,937` OK (`0` failed).
- `header12_suffix11_sl72`: `5,951 / 5,951` OK (`0` failed).

---

## 1. File Header (`0x00..0x24`, 36 bytes = `9 x u32`) `[CONFIRMED]`

| Offset | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u32` | `version` | `[CONFIRMED]` | Always `2` (`profile.formats.msh.version`). |
| `0x04` | `u32` | `reserved_0x04` | `[CONFIRMED]` | Unused exporter rig-metadata integer (historically named `unk_0x04`; read into a local and never used by the client). Client A: `0` in `5,390` files, `0xFFFFFFFF` in `413`, other values in `134`. Client B: `0` in `5,408`, `0xFFFFFFFF` in `413`, other values in `130`. The other values are not simply a copy of `skeleton_slot` (only `16/134` match); their origin is unresolved. |
| `0x08` | `u32` | `skeleton_slot` | `[CONFIRMED]` | Skeleton node / part slot index: validated `< bone_count + part_count`; values `>= bone_count` select the attachable part slot (`val - bone_count`, so base slot `0` equals `bone_count`). It is not the mesh-local `bone_count`. |
| `0x0C` | `u32` | `fvf` | `[CONFIRMED]` | Direct3D 9 FVF bitmask: `0x1116`, `0x1118`, `0x111A`, or `0x111C`. |
| `0x10` | `u32` | `vertex_stride` | `[CONFIRMED]` | Vertex stride in bytes: `36`, `40`, `44`, or `48`. |
| `0x14` | `u32` | `num_influences` | `[CONFIRMED]` | Bone influences per vertex: `1`, `2`, `3`, or `4`. |
| `0x18` | `u32` | `bone_count` | `[CONFIRMED]` | Number of bones in this mesh's local bone palette. |
| `0x1C` | `u32` | `vertex_count` | `[CONFIRMED]` | Number of vertices in the vertex buffer. |
| `0x20` | `u32` | `index_count` | `[CONFIRMED]` | Number of `u16` triangle-list indices (`index_count / 3` triangles). |

Exact file size invariant (`100%` of all `11,888` files):

```text
file_size == 36 + bone_count * 64 + bone_count * 4 + vertex_count * vertex_stride + index_count * 2 + 2
```

---

## 2. Bone Palette & Inverse Bind Matrices `[CONFIRMED]`

1. **`inverse_bind_matrices` (`bone_count x 64` bytes)**: `bone_count` 4x4 `f32` matrices in **Direct3D 9 row-major, row-vector post-multiply** layout (`v_bone = v_mesh * IBM_d3d`, with translation in row 3 `m[12..15]`).
   - Verified empirically on `CH01010101.msh` (head vertices at `Y ≈ 1.774 m`; `v_mesh * IBM[0]` maps directly into local bone origin `(0.047, 0.069, 0.023)`).
   - **glTF 2.0 RH conversion**: Because row-major memory equals column-major transpose (`IBM_d3d^T`), applying the LH->RH reflection `S = diag(1, 1, -1, 1)` gives `IBM_gltf = S * IBM_d3d^T * S` (negating entries `{2, 6, 8, 9, 11, 14}`).
   - **Shear handling**: `16` monster/effect `.msh` files in each client have slight shear in their authored D3D9 bone matrices (causing up to `0.47` bind-pose error if TRS decomposition is paired with raw sheared IBMs). `aika-convert` decomposes local bone transforms to unit TRS and recomputes exact `IBM_gltf = inv(G_trs[b])`, bringing bind-pose identity error down to `max_err = 0.001014` (`0` failures across all `11,888` files).
2. **`bone_ids` (`bone_count x 4` bytes)**: `i32` skeleton bone IDs mapping mesh-local palette indices `0..bone_count` into the owning `.bon` hierarchy.

---

## 3. Vertex Buffer (`vertex_count x vertex_stride`) `[CONFIRMED]`

All four FVF variants combine `D3DFVF_XYZB1..4 | D3DFVF_LASTBETA_UBYTE4 | D3DFVF_NORMAL | D3DFVF_TEX1`:

| FVF | Stride | Influences (`K`) | Stored `f32` Weights (`K - 1`) | Layout | Count (Client A / B) |
| :--- | ---: | ---: | ---: | :--- | :---: |
| `0x1116` | 36 B | 1 | 0 | `pos[3]`, `bi[4]`, `nrm[3]`, `uv[2]` | 1,572 / 1,578 |
| `0x1118` | 40 B | 2 | 1 | `pos[3]`, `w0`, `bi[4]`, `nrm[3]`, `uv[2]` | 3,020 / 3,034 |
| `0x111A` | 44 B | 3 | 2 | `pos[3]`, `w0, w1`, `bi[4]`, `nrm[3]`, `uv[2]` | 1,199 / 1,199 |
| `0x111C` | 48 B | 4 | 3 | `pos[3]`, `w0, w1, w2`, `bi[4]`, `nrm[3]`, `uv[2]` | 146 / 140 |

- **Implicit final weight**: `w_{K-1} = max(0, 1.0 - sum(w_0..w_{K-2}))`. Only `1` file (`8` vertices) in each client had weights deviating from `1.0` by `> 1e-3` and was normalized.
- **Bone index byte order (`[CONFIRMED]`)**: `bi` is raw little-endian `UBYTE4` (`[b0, b1, b2, b3]`), verified on `CH01043101.msh` (`mean dist = 0.1792` for LE byte 0 vs `0.3984` for BGRA byte 2). Duplicate joint indices on the same vertex are merged by summing their weights to satisfy glTF 2.0 `ACCESSOR_JOINTS_INDEX_DUPLICATE`.
- **Coordinate/winding/UV conversion (`[CONFIRMED]`)**: Identical to `.MS3` (`(x, y, -z)`, `(nx, ny, -nz)`, `(i0, i2, i1)`, UVs unchanged). Verified `100%` outward normal agreement on `CH01010101.msh` (`464/464`), `CH01032301.msh` (`1,468/1,468`), and `CH01043101.msh` (`1,302/1,302`).

---

## 4. Index Buffer & Trailing Flags

- **`indices` (`index_count x 2` bytes) `[CONFIRMED]`**: `u16` triangle list indices (`0..vertex_count`).
- **`trailing_flags` (`u16` = `[t0, t1]` LE, last 2 bytes) `[CONFIRMED]`**:
  - `t0` (byte 0): **`double_sided`** — `0` uses backface culling (`D3DCULL_CCW`), non-zero disables culling (`D3DCULL_NONE`) for the draw call (`t0 = 1` in `873` files on hair/capes/cloth/wings; `t0 = 2` on `MT05010101.msh`).
  - `t1` (byte 1): **`render_blend_mode`** — `0` = opaque/default, `1`/`10` = alpha-test + alpha-blend (`SRCALPHA`/`INVSRCALPHA`), `3` = translucent fade blend, `5` = additive (`DESTBLEND = ONE`, used on `EF07*`/`FL14*`/`TR14*`). Values observed in the reference files are `0, 1, 2, 3, 5, 10`; the `t1 = 2` mode (`333` files) is present but not yet characterized `[HYPOTHESIS]`.
