//! Skeleton (`.bon`) and skinned mesh (`.msh`) assembly, matrix conversion,
//! linear blend skinning (LBS) evaluation, and character linking pipeline.
//!
//! Coordinate & Matrix Convention (`[CONFIRMED]`):
//! - `.msh` stores Direct3D 9 **row-major** inverse bind matrices (`v_bone = v_mesh * IBM_d3d`).
//! - In column-major memory, the same 16 floats equal `IBM_d3d^T`.
//! - Converting D3D9 LH -> glTF RH via `S = diag(1, 1, -1, 1)`:
//!   `IBM_gltf = S * IBM_d3d^T * S` (negates indices `{2, 6, 8, 9, 11, 14}`).
//! - World bind pose: `W[b] = inv(IBM_gltf[b])`.
//! - Local joint transform: `L[b] = IBM_gltf[parent] * W[b]` (or `W[b]` for root bones).
//! - Vertices/normals: `(x, y, -z)`, `(nx, ny, -nz)`; triangle winding: `(i0, i2, i1)`.

use crate::glb::classify_texture_alpha;
use crate::meshes::{TextureResolver, PLACEHOLDER_GREY};
use crate::{decode_jit_file, ConvertError};
use aika_formats::bon::{parse_bon, BonFile};
use aika_formats::msh::{parse_msh_with_profile, MshFile};
use aika_formats::naming::{matches_snake_case, to_snake_case};
use aika_formats::table::parse_item_list;
use aika_ir::{
    AlphaModeIr, BoneIr, MaterialIr, MeshPrimitiveIr, SkinnedCharacterIr, SkinnedPrimitiveIr,
    StaticMeshIr, TextureIr,
};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// 4x4 Column-Major Matrix & Quaternion Math (pure Rust, no external deps)
// ---------------------------------------------------------------------------

pub const MAT4_IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, // col 0
    0.0, 1.0, 0.0, 0.0, // col 1
    0.0, 0.0, 1.0, 0.0, // col 2
    0.0, 0.0, 0.0, 1.0, // col 3
];

/// Converts a D3D9 row-major 4x4 matrix (LH) into a glTF column-major 4x4 matrix (RH).
///
/// Since a row-major buffer equals its transpose in column-major order, applying
/// `S * M^T * S` with `S = diag(1, 1, -1, 1)` negates entries `{2, 6, 8, 9, 11, 14}`.
pub fn d3d9_row_major_to_gltf_col_major(raw: &[f32; 16]) -> [f32; 16] {
    let mut m = *raw;
    for &idx in &[2usize, 6, 8, 9, 11, 14] {
        m[idx] = -m[idx];
    }
    for v in &mut m {
        if !v.is_finite() {
            *v = 0.0;
        }
    }
    m
}

/// Multiplies two column-major 4x4 matrices (`a * b`).
pub fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

/// Transforms a 3D point `(x, y, z, 1)` by a column-major 4x4 matrix.
pub fn mat4_transform_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

/// Transforms a 3D direction `(x, y, z, 0)` by the upper 3x3 of a column-major 4x4 matrix.
pub fn mat4_transform_vec(m: &[f32; 16], v: [f32; 3]) -> [f32; 3] {
    [
        m[0] * v[0] + m[4] * v[1] + m[8] * v[2],
        m[1] * v[0] + m[5] * v[1] + m[9] * v[2],
        m[2] * v[0] + m[6] * v[1] + m[10] * v[2],
    ]
}

/// General 4x4 column-major matrix inverse via Gauss-Jordan elimination in `f64`.
/// Returns `None` if singular.
pub fn mat4_inverse(m: &[f32; 16]) -> Option<[f32; 16]> {
    let mut aug = [[0.0f64; 8]; 4];
    for row in 0..4 {
        for col in 0..4 {
            aug[row][col] = m[col * 4 + row] as f64;
        }
        aug[row][4 + row] = 1.0;
    }

    for col in 0..4 {
        let mut pivot_row = col;
        let mut max_val = aug[col][col].abs();
        for (r, row_vals) in aug.iter().enumerate().skip(col + 1) {
            let v = row_vals[col].abs();
            if v > max_val {
                max_val = v;
                pivot_row = r;
            }
        }
        if max_val < 1e-12 {
            return None;
        }
        if pivot_row != col {
            aug.swap(col, pivot_row);
        }
        let piv = aug[col][col];
        for v in &mut aug[col] {
            *v /= piv;
        }
        for r in 0..4 {
            if r == col {
                continue;
            }
            let factor = aug[r][col];
            if factor.abs() > 0.0 {
                let piv_row = aug[col];
                for c in 0..8 {
                    aug[r][c] -= factor * piv_row[c];
                }
            }
        }
    }

    let mut out = [0.0f32; 16];
    for row in 0..4 {
        for col in 0..4 {
            out[col * 4 + row] = aug[row][4 + col] as f32;
        }
    }
    Some(out)
}

/// Decomposes a column-major 4x4 affine matrix into `(translation, unit_quat_xyzw, scale)`.
pub fn decompose_trs(m: &[f32; 16]) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let t = [m[12], m[13], m[14]];
    let mut c0 = [m[0] as f64, m[1] as f64, m[2] as f64];
    let mut c1 = [m[4] as f64, m[5] as f64, m[6] as f64];
    let mut c2 = [m[8] as f64, m[9] as f64, m[10] as f64];

    let mut sx = (c0[0] * c0[0] + c0[1] * c0[1] + c0[2] * c0[2]).sqrt();
    let sy = (c1[0] * c1[0] + c1[1] * c1[1] + c1[2] * c1[2]).sqrt();
    let sz = (c2[0] * c2[0] + c2[1] * c2[1] + c2[2] * c2[2]).sqrt();

    if sx < 1e-8 || sy < 1e-8 || sz < 1e-8 {
        return (t, [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
    }

    // Check determinant sign for reflection.
    let det = c0[0] * (c1[1] * c2[2] - c1[2] * c2[1]) - c1[0] * (c0[1] * c2[2] - c0[2] * c2[1])
        + c2[0] * (c0[1] * c1[2] - c0[2] * c1[1]);
    if det < 0.0 {
        sx = -sx;
    }

    for k in 0..3 {
        c0[k] /= sx;
        c1[k] /= sy;
        c2[k] /= sz;
    }

    // Orthonormalize (Gram-Schmidt) so rotation matrix is strictly SO(3).
    let dot01 = c0[0] * c1[0] + c0[1] * c1[1] + c0[2] * c1[2];
    for k in 0..3 {
        c1[k] -= dot01 * c0[k];
    }
    let l1 = (c1[0] * c1[0] + c1[1] * c1[1] + c1[2] * c1[2])
        .sqrt()
        .max(1e-12);
    for v in &mut c1 {
        *v /= l1;
    }
    c2 = [
        c0[1] * c1[2] - c0[2] * c1[1],
        c0[2] * c1[0] - c0[0] * c1[2],
        c0[0] * c1[1] - c0[1] * c1[0],
    ];

    // Rotation matrix R (row r, col c) = c_c[r].
    let (r00, r01, r02) = (c0[0], c1[0], c2[0]);
    let (r10, r11, r12) = (c0[1], c1[1], c2[1]);
    let (r20, r21, r22) = (c0[2], c1[2], c2[2]);

    let trace = r00 + r11 + r22;
    let (qx, qy, qz, qw) = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        ((r21 - r12) / s, (r02 - r20) / s, (r10 - r01) / s, 0.25 * s)
    } else if r00 > r11 && r00 > r22 {
        let s = (1.0 + r00 - r11 - r22).sqrt() * 2.0;
        (0.25 * s, (r01 + r10) / s, (r02 + r20) / s, (r21 - r12) / s)
    } else if r11 > r22 {
        let s = (1.0 + r11 - r00 - r22).sqrt() * 2.0;
        ((r01 + r10) / s, 0.25 * s, (r12 + r21) / s, (r02 - r20) / s)
    } else {
        let s = (1.0 + r22 - r00 - r11).sqrt() * 2.0;
        ((r02 + r20) / s, (r12 + r21) / s, 0.25 * s, (r10 - r01) / s)
    };

    let qlen = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt().max(1e-12);
    let q = [
        (qx / qlen) as f32,
        (qy / qlen) as f32,
        (qz / qlen) as f32,
        (qw / qlen) as f32,
    ];
    (t, q, [sx as f32, sy as f32, sz as f32])
}

/// Composes `(translation, unit_quat_xyzw, scale)` into a column-major 4x4 matrix.
pub fn compose_trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> [f32; 16] {
    let [x, y, z, w] = q;
    let x2 = x + x;
    let y2 = y + y;
    let z2 = z + z;
    let xx = x * x2;
    let xy = x * y2;
    let xz = x * z2;
    let yy = y * y2;
    let yz = y * z2;
    let zz = z * z2;
    let wx = w * x2;
    let wy = w * y2;
    let wz = w * z2;

    [
        (1.0 - (yy + zz)) * s[0],
        (xy + wz) * s[0],
        (xz - wy) * s[0],
        0.0,
        (xy - wz) * s[1],
        (1.0 - (xx + zz)) * s[1],
        (yz + wx) * s[1],
        0.0,
        (xz + wy) * s[2],
        (yz - wx) * s[2],
        (1.0 - (xx + yy)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

pub fn quat_from_axis_angle(axis: [f32; 3], angle_rad: f32) -> [f32; 4] {
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2])
        .sqrt()
        .max(1e-8);
    let half = angle_rad * 0.5;
    let s = half.sin() / len;
    [axis[0] * s, axis[1] * s, axis[2] * s, half.cos()]
}

pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let q = [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3])
        .sqrt()
        .max(1e-8);
    [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let x = if v[0].is_finite() { v[0] } else { 0.0 };
    let y = if v[1].is_finite() { v[1] } else { 0.0 };
    let z = if v[2].is_finite() { v[2] } else { 0.0 };
    let len = (x * x + y * y + z * z).sqrt();
    if len > 1e-8 {
        [x / len, y / len, z / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn is_face_or_hair_part(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("CH") && upper.len() >= 6 && matches!(&upper[4..6], "01" | "02")
}

fn detect_alpha_mode(rgba: &[u8]) -> AlphaModeIr {
    classify_texture_alpha(rgba).mode
}

// ---------------------------------------------------------------------------
// Assembly: (.bon + Vec<.msh>) -> SkinnedCharacterIr
// ---------------------------------------------------------------------------

/// Input part for character assembly.
pub struct SkinnedPartInput {
    /// Name assigned to the part.
    pub name: String,
    /// Decoded skinned mesh for the part.
    pub msh: MshFile,
    /// Optional path to the part texture.
    pub texture_path: Option<PathBuf>,
}

/// Assembles a skeleton (`.bon`, optional) and zero or more skinned `.msh` parts
/// into a single right-handed glTF [`SkinnedCharacterIr`] with one unified armature.
pub fn assemble_skinned_character(
    name: &str,
    bon: Option<&BonFile>,
    parts: &[SkinnedPartInput],
) -> SkinnedCharacterIr {
    // 1. Determine bone list & parent indices.
    let mut bone_ids: Vec<i32> = Vec::new();
    let mut parent_indices: Vec<Option<usize>> = Vec::new();
    let mut id_to_bone_idx: HashMap<i32, usize> = HashMap::new();

    if let Some(b) = bon {
        for (i, entry) in b.bones.iter().enumerate() {
            bone_ids.push(entry.bone_id);
            parent_indices.push(entry.parent_index);
            id_to_bone_idx.insert(entry.bone_id, i);
        }
    }

    // Ensure every bone_id referenced by any part exists in the skeleton.
    for part in parts {
        for &bid in &part.msh.bone_ids {
            id_to_bone_idx.entry(bid).or_insert_with(|| {
                let idx = bone_ids.len();
                bone_ids.push(bid);
                parent_indices.push(None);
                idx
            });
        }
    }

    if bone_ids.is_empty() {
        bone_ids.push(0);
        parent_indices.push(None);
        id_to_bone_idx.insert(0, 0);
    }

    let n_bones = bone_ids.len();

    // 2. Collect converted glTF inverse bind matrices from parts (first part wins per bone).
    let mut ibm_opt: Vec<Option<[f32; 16]>> = vec![None; n_bones];
    let mut world_opt: Vec<Option<[f32; 16]>> = vec![None; n_bones];
    for part in parts {
        for (local_i, &bid) in part.msh.bone_ids.iter().enumerate() {
            if let Some(&b_idx) = id_to_bone_idx.get(&bid) {
                if ibm_opt[b_idx].is_none() {
                    let ibm =
                        d3d9_row_major_to_gltf_col_major(&part.msh.inverse_bind_matrices[local_i]);
                    if let Some(world) = mat4_inverse(&ibm) {
                        ibm_opt[b_idx] = Some(ibm);
                        world_opt[b_idx] = Some(world);
                    }
                }
            }
        }
    }

    // 3. Fill unreferenced bones topologically (world = parent world, or identity for root).
    let order = topological_bone_order(&parent_indices);
    let mut worlds = vec![MAT4_IDENTITY; n_bones];
    let mut ibms = vec![MAT4_IDENTITY; n_bones];
    for &b_idx in &order {
        if let (Some(w), Some(ibm)) = (world_opt[b_idx], ibm_opt[b_idx]) {
            worlds[b_idx] = w;
            ibms[b_idx] = ibm;
        } else if let Some(p) = parent_indices[b_idx] {
            worlds[b_idx] = worlds[p];
            ibms[b_idx] = ibms[p];
        }
    }

    // 4. Compute local TRS per bone (`L[b] = IBM[parent] * W[b]`), then re-derive
    //    exact inverse bind matrices from the composed TRS hierarchy so bind-pose
    //    `G_trs[b] * IBM[b] == I` holds even when authored D3D9 matrices have slight shear.
    let mut bones = Vec::with_capacity(n_bones);
    for i in 0..n_bones {
        let local_mat = if let Some(p) = parent_indices[i] {
            mat4_mul(&ibms[p], &worlds[i])
        } else {
            worlds[i]
        };
        let (t, r, s) = decompose_trs(&local_mat);
        bones.push(BoneIr {
            bone_id: bone_ids[i],
            name: format!("bone_{:03}", bone_ids[i]),
            parent_index: parent_indices[i],
            local_translation: t,
            local_rotation_xyzw: r,
            local_scale: s,
            inverse_bind_matrix: ibms[i],
        });
    }
    let mut trs_globals = vec![MAT4_IDENTITY; n_bones];
    for &i in &order {
        let local = compose_trs(
            bones[i].local_translation,
            bones[i].local_rotation_xyzw,
            bones[i].local_scale,
        );
        trs_globals[i] = if let Some(p) = bones[i].parent_index {
            mat4_mul(&trs_globals[p], &local)
        } else {
            local
        };
        if let Some(exact_ibm) = mat4_inverse(&trs_globals[i]) {
            bones[i].inverse_bind_matrix = exact_ibm;
        }
    }

    // 5. Build primitives, materials, and embedded textures.
    let mut textures: Vec<TextureIr> = Vec::new();
    let mut materials: Vec<MaterialIr> = Vec::new();
    let mut primitives: Vec<SkinnedPrimitiveIr> = Vec::new();
    let mut tex_cache: HashMap<PathBuf, usize> = HashMap::new();

    for part in parts {
        let mat_idx = materials.len();
        let msh_double_sided = part.msh.double_sided();
        let msh_blend_mode = part.msh.render_blend_mode();
        let resolve_msh_alpha = |hist: AlphaModeIr| -> AlphaModeIr {
            match msh_blend_mode {
                3 | 5 => AlphaModeIr::Blend,
                1 | 10 => match hist {
                    AlphaModeIr::Opaque => AlphaModeIr::Mask { cutoff: 0.5 },
                    other => other,
                },
                _ => hist,
            }
        };
        if let Some(ref tpath) = part.texture_path {
            let is_cutout = is_face_or_hair_part(&part.name) || {
                let u = part.name.to_ascii_uppercase();
                u.starts_with("GR")
                    || u.starts_with("FL")
                    || u.starts_with("TR")
                    || u.starts_with("GT")
                    || u.starts_with("EF")
                    || u.starts_with("BX")
            };
            if let Some(&existing_tex) = tex_cache.get(tpath) {
                let alpha_mode = if is_cutout {
                    match resolve_msh_alpha(detect_alpha_mode(&textures[existing_tex].rgba8)) {
                        AlphaModeIr::Blend => AlphaModeIr::Mask { cutoff: 0.5 },
                        other => other,
                    }
                } else {
                    AlphaModeIr::Opaque
                };
                materials.push(MaterialIr {
                    name: part.name.clone(),
                    base_color_factor: [1.0, 1.0, 1.0, 1.0],
                    base_color_texture: Some(existing_tex),
                    alpha_mode,
                    double_sided: msh_double_sided
                        || matches!(alpha_mode, AlphaModeIr::Mask { .. } | AlphaModeIr::Blend),
                    unresolved_texture: None,
                });
            } else if let Ok((_hdr, tex_ir)) = decode_jit_file(tpath) {
                let alpha_mode = if is_cutout {
                    match resolve_msh_alpha(detect_alpha_mode(&tex_ir.rgba8)) {
                        AlphaModeIr::Blend => AlphaModeIr::Mask { cutoff: 0.5 },
                        other => other,
                    }
                } else {
                    AlphaModeIr::Opaque
                };
                let tidx = textures.len();
                textures.push(tex_ir);
                tex_cache.insert(tpath.clone(), tidx);
                materials.push(MaterialIr {
                    name: part.name.clone(),
                    base_color_factor: [1.0, 1.0, 1.0, 1.0],
                    base_color_texture: Some(tidx),
                    alpha_mode,
                    double_sided: msh_double_sided
                        || matches!(alpha_mode, AlphaModeIr::Mask { .. } | AlphaModeIr::Blend),
                    unresolved_texture: None,
                });
            } else {
                materials.push(MaterialIr {
                    name: format!("{}_placeholder", part.name),
                    base_color_factor: PLACEHOLDER_GREY,
                    base_color_texture: None,
                    alpha_mode: AlphaModeIr::Opaque,
                    double_sided: msh_double_sided,
                    unresolved_texture: Some(tpath.display().to_string()),
                });
            }
        } else {
            materials.push(MaterialIr {
                name: format!("{}_placeholder", part.name),
                base_color_factor: PLACEHOLDER_GREY,
                base_color_texture: None,
                alpha_mode: AlphaModeIr::Opaque,
                double_sided: msh_double_sided,
                unresolved_texture: Some(format!("{}.jit", part.name)),
            });
        }

        // Remap mesh-local bone palette indices -> unified skeleton joint indices.
        let local_to_skel: Vec<u16> = part
            .msh
            .bone_ids
            .iter()
            .map(|bid| id_to_bone_idx.get(bid).copied().unwrap_or(0) as u16)
            .collect();

        let vcount = part.msh.vertices.len();
        let mut positions = Vec::with_capacity(vcount);
        let mut normals = Vec::with_capacity(vcount);
        let mut uvs = Vec::with_capacity(vcount);
        let mut joints = Vec::with_capacity(vcount);
        let mut weights = Vec::with_capacity(vcount);

        for v in &part.msh.vertices {
            let px = if v.position[0].is_finite() {
                v.position[0]
            } else {
                0.0
            };
            let py = if v.position[1].is_finite() {
                v.position[1]
            } else {
                0.0
            };
            let pz = if v.position[2].is_finite() {
                v.position[2]
            } else {
                0.0
            };
            positions.push([px, py, -pz]);
            normals.push(normalize3([v.normal[0], v.normal[1], -v.normal[2]]));
            let u = if v.uv[0].is_finite() { v.uv[0] } else { 0.0 };
            let vv = if v.uv[1].is_finite() { v.uv[1] } else { 0.0 };
            uvs.push([u, vv]);

            let mut j4 = [0u16; 4];
            for (k, slot) in j4.iter_mut().enumerate() {
                if v.weights[k] > 0.0 {
                    *slot = local_to_skel
                        .get(v.bone_indices[k] as usize)
                        .copied()
                        .unwrap_or(0);
                }
            }
            joints.push(j4);
            weights.push(v.weights);
        }

        // Flip triangle winding `(i0, i1, i2) -> (i0, i2, i1)` to match `(x, y, -z)`.
        let mut indices = Vec::with_capacity(part.msh.indices.len());
        for tri in part.msh.indices.as_chunks::<3>().0 {
            indices.push(tri[0] as u32);
            indices.push(tri[2] as u32);
            indices.push(tri[1] as u32);
        }

        // Check whether this part's authored IBMs diverge from the unified skeleton's IBMs
        // (some multi-part characters have parts exported in different 3ds Max bind poses).
        let mut part_diverges = false;
        for (local_i, &bid) in part.msh.bone_ids.iter().enumerate() {
            if let Some(&b_idx) = id_to_bone_idx.get(&bid) {
                let p_ibm =
                    d3d9_row_major_to_gltf_col_major(&part.msh.inverse_bind_matrices[local_i]);
                let base_ibm = &bones[b_idx].inverse_bind_matrix;
                let max_diff = p_ibm
                    .iter()
                    .zip(base_ibm.iter())
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max);
                if max_diff > 1e-3 {
                    part_diverges = true;
                    break;
                }
            }
        }
        let inverse_bind_matrices = if part_diverges {
            let mut part_ibms: Vec<[f32; 16]> =
                bones.iter().map(|b| b.inverse_bind_matrix).collect();
            for (local_i, &bid) in part.msh.bone_ids.iter().enumerate() {
                if let Some(&b_idx) = id_to_bone_idx.get(&bid) {
                    part_ibms[b_idx] =
                        d3d9_row_major_to_gltf_col_major(&part.msh.inverse_bind_matrices[local_i]);
                }
            }
            Some(part_ibms)
        } else {
            None
        };

        primitives.push(SkinnedPrimitiveIr {
            name: part.name.clone(),
            positions,
            normals,
            uvs,
            joints,
            weights,
            indices,
            material_index: mat_idx,
            inverse_bind_matrices,
        });
    }

    SkinnedCharacterIr {
        name: name.to_string(),
        bones,
        primitives,
        materials,
        textures,
        animations: Vec::new(),
    }
}

fn topological_bone_order(parents: &[Option<usize>]) -> Vec<usize> {
    let n = parents.len();
    let mut visited = vec![false; n];
    let mut order = Vec::with_capacity(n);

    fn visit(i: usize, parents: &[Option<usize>], visited: &mut [bool], order: &mut Vec<usize>) {
        if visited[i] {
            return;
        }
        if let Some(p) = parents[i] {
            if !visited[p] {
                visit(p, parents, visited, order);
            }
        }
        visited[i] = true;
        order.push(i);
    }

    for i in 0..n {
        visit(i, parents, &mut visited, &mut order);
    }
    order
}

// ---------------------------------------------------------------------------
// LBS Pose Evaluation, Bind-Pose Identity Check & Stretch-Ratio Metric
// ---------------------------------------------------------------------------

/// Evaluates linear blend skinning (LBS) for `character` given optional per-bone
/// local rotation overrides (`bone_index -> (axis, angle_rad)`), returning a static mesh.
pub fn evaluate_skinned_pose(
    ch: &SkinnedCharacterIr,
    rotations: &[(usize, [f32; 3], f32)],
) -> StaticMeshIr {
    let n = ch.bones.len();
    let parents: Vec<Option<usize>> = ch.bones.iter().map(|b| b.parent_index).collect();
    let order = topological_bone_order(&parents);

    let mut rot_map: HashMap<usize, [f32; 4]> = HashMap::new();
    for &(idx, axis, angle) in rotations {
        if idx < n {
            let dq = quat_from_axis_angle(axis, angle);
            rot_map
                .entry(idx)
                .and_modify(|q| *q = quat_mul(*q, dq))
                .or_insert(dq);
        }
    }

    let mut globals = vec![MAT4_IDENTITY; n];
    for &i in &order {
        let b = &ch.bones[i];
        let q = if let Some(&dq) = rot_map.get(&i) {
            quat_mul(b.local_rotation_xyzw, dq)
        } else {
            b.local_rotation_xyzw
        };
        let local = compose_trs(b.local_translation, q, b.local_scale);
        globals[i] = if let Some(p) = b.parent_index {
            mat4_mul(&globals[p], &local)
        } else {
            local
        };
    }

    let skin_mats: Vec<[f32; 16]> = (0..n)
        .map(|i| mat4_mul(&globals[i], &ch.bones[i].inverse_bind_matrix))
        .collect();

    let mut primitives = Vec::with_capacity(ch.primitives.len());
    for prim in &ch.primitives {
        let vcount = prim.positions.len();
        let mut positions = Vec::with_capacity(vcount);
        let mut normals = Vec::with_capacity(vcount);

        for i in 0..vcount {
            let p = prim.positions[i];
            let nrm = prim.normals[i];
            let j = prim.joints[i];
            let w = prim.weights[i];

            let mut out_p = [0.0f32; 3];
            let mut out_n = [0.0f32; 3];
            for k in 0..4 {
                if w[k] > 0.0 {
                    let sm = &skin_mats[j[k] as usize];
                    let tp = mat4_transform_point(sm, p);
                    let tn = mat4_transform_vec(sm, nrm);
                    for c in 0..3 {
                        out_p[c] += w[k] * tp[c];
                        out_n[c] += w[k] * tn[c];
                    }
                }
            }
            positions.push(out_p);
            normals.push(normalize3(out_n));
        }

        primitives.push(MeshPrimitiveIr {
            positions,
            normals,
            uvs: prim.uvs.clone(),
            uvs1: None,
            colors_rgba8: None,
            indices: prim.indices.clone(),
            material_index: prim.material_index,
        });
    }

    StaticMeshIr {
        name: ch.name.clone(),
        primitives,
        materials: ch.materials.clone(),
        textures: ch.textures.clone(),
    }
}

/// Verifies the bind-pose identity: evaluates LBS with zero joint rotations and returns
/// `(max_position_error, mean_position_error)` against the unskinned rest vertices.
pub fn measure_bind_pose_error(ch: &SkinnedCharacterIr) -> (f32, f32) {
    let posed = evaluate_skinned_pose(ch, &[]);
    let mut max_err = 0.0f32;
    let mut sum_err = 0.0f64;
    let mut total_verts = 0usize;

    for (orig, skin) in ch.primitives.iter().zip(posed.primitives.iter()) {
        for (a, b) in orig.positions.iter().zip(skin.positions.iter()) {
            let dx = a[0] - b[0];
            let dy = a[1] - b[1];
            let dz = a[2] - b[2];
            let err = (dx * dx + dy * dy + dz * dz).sqrt();
            if err > max_err {
                max_err = err;
            }
            sum_err += err as f64;
            total_verts += 1;
        }
    }
    let mean = if total_verts > 0 {
        (sum_err / total_verts as f64) as f32
    } else {
        0.0
    };
    (max_err, mean)
}

/// Picks up to 4 active non-root joints with vertices weighted to them and returns
/// deterministic ±30° (`±0.5236 rad`) test rotations for deformation verification.
pub fn default_test_pose_rotations(ch: &SkinnedCharacterIr) -> Vec<(usize, [f32; 3], f32)> {
    let mut weight_sum = vec![0.0f32; ch.bones.len()];
    for prim in &ch.primitives {
        for (j, w) in prim.joints.iter().zip(prim.weights.iter()) {
            for k in 0..4 {
                if w[k] > 0.0 {
                    weight_sum[j[k] as usize] += w[k];
                }
            }
        }
    }
    let mut active: Vec<(usize, f32)> = weight_sum
        .iter()
        .enumerate()
        .filter(|&(i, &w)| w > 1.0 && ch.bones[i].parent_index.is_some())
        .map(|(i, &w)| (i, w))
        .collect();
    active.sort_by(|a, b| b.1.total_cmp(&a.1));

    let angle = 30.0f32.to_radians();
    let axes = [
        ([0.0f32, 0.0, 1.0], angle),
        ([1.0, 0.0, 0.0], -angle),
        ([0.0, 1.0, 0.0], angle),
        ([0.0, 0.0, 1.0], -angle),
    ];
    active
        .into_iter()
        .take(4)
        .enumerate()
        .map(|(k, (bone_idx, _))| (bone_idx, axes[k].0, axes[k].1))
        .collect()
}

/// Measures maximum triangle edge-length stretch ratio `max(len_posed / len_rest)`
/// across all non-degenerate edges (`len_rest > 1e-3`).
pub fn measure_edge_stretch_ratio(rest: &StaticMeshIr, posed: &StaticMeshIr) -> f32 {
    let mut max_ratio = 1.0f32;
    for (rp, pp) in rest.primitives.iter().zip(posed.primitives.iter()) {
        for tri in rp.indices.as_chunks::<3>().0 {
            let edges = [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])];
            for (ia, ib) in edges {
                let (ia, ib) = (ia as usize, ib as usize);
                let ra = rp.positions[ia];
                let rb = rp.positions[ib];
                let rlen =
                    ((ra[0] - rb[0]).powi(2) + (ra[1] - rb[1]).powi(2) + (ra[2] - rb[2]).powi(2))
                        .sqrt();
                if rlen <= 1e-3 {
                    continue;
                }
                let pa = pp.positions[ia];
                let pb = pp.positions[ib];
                let plen =
                    ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2))
                        .sqrt();
                let ratio = plen / rlen;
                if ratio > max_ratio {
                    max_ratio = ratio;
                }
            }
        }
    }
    max_ratio
}

// ---------------------------------------------------------------------------
// Character / Skeleton / Item Resolution from Client Files
// ---------------------------------------------------------------------------

/// Resolves a skeleton name (e.g. `CH01`, `MT01`, `NP01`) or `.bon` path to its `.bon` file.
pub fn resolve_bon_path(target: &str, client_dir: Option<&Path>) -> Result<PathBuf, ConvertError> {
    let direct = PathBuf::from(target);
    if direct.is_file() {
        return Ok(direct);
    }
    if let Some(cdir) = client_dir {
        let rel = aika_profile::asset_layout::resolve(cdir, target);
        if rel.is_file() {
            return Ok(rel);
        }
        let ani = aika_profile::asset_layout::dir(cdir, "Ani");
        if ani.is_dir() {
            if let Ok(entries) = fs::read_dir(&ani) {
                let mut paths: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|x| x.path()))
                    .filter(|p| {
                        p.extension()
                            .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case("bon"))
                    })
                    .collect();
                paths.sort();
                for p in paths {
                    if p.file_name()
                        .is_some_and(|s| matches_snake_case(&s.to_string_lossy(), target))
                    {
                        return Ok(p);
                    }
                }
            }
        }
    }
    Err(ConvertError::InvalidArgument(format!(
        "could not resolve skeleton target '{target}'"
    )))
}

/// Resolves a character/mob/NPC/item/msh target into `(name, Option<BonFile>, Vec<SkinnedPartInput>)`.
pub fn load_character_from_target(
    target: &str,
    client_dir: &Path,
    profile: &VersionProfile,
    tex_resolver: &TextureResolver,
) -> Result<(String, Option<BonFile>, Vec<SkinnedPartInput>), ConvertError> {
    // 1. Direct `.msh` file path
    let direct = PathBuf::from(target);
    let msh_path = if direct.is_file()
        && direct
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("msh"))
    {
        Some(direct)
    } else {
        let rel = aika_profile::asset_layout::resolve(client_dir, target);
        if rel.is_file()
            && rel
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("msh"))
        {
            Some(rel)
        } else {
            // Strict snake_case `.msh` stem match under `Mesh/`.
            let mesh_dir = aika_profile::asset_layout::dir(client_dir, "Mesh");
            fs::read_dir(&mesh_dir).ok().and_then(|rd| {
                let mut paths: Vec<PathBuf> = rd
                    .filter_map(|e| e.ok().map(|x| x.path()))
                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("msh")))
                    .collect();
                paths.sort();
                paths.into_iter().find(|p| {
                    p.file_name()
                        .is_some_and(|f| matches_snake_case(&f.to_string_lossy(), target))
                })
            })
        }
    };

    if let Some(mp) = msh_path {
        let stem = mp
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mesh".into());
        let skel_prefix = if stem.len() >= 4 { &stem[..4] } else { &stem };
        let bon = resolve_bon_path(&to_snake_case(skel_prefix), Some(client_dir))
            .ok()
            .and_then(|bp| fs::read(bp).ok())
            .and_then(|raw| parse_bon(&raw).ok());
        let raw = fs::read(&mp).map_err(|source| ConvertError::Io {
            path: mp.clone(),
            source,
        })?;
        let msh = parse_msh_with_profile(&raw, profile).map_err(|source| ConvertError::Msh {
            path: mp.clone(),
            source,
        })?;
        let tex = resolve_msh_texture(&stem, tex_resolver);
        return Ok((
            stem.clone(),
            bon,
            vec![SkinnedPartInput {
                name: stem,
                msh,
                texture_path: tex,
            }],
        ));
    }

    // 2. Numeric ItemList ID (e.g. `1690` armor piece or `10` face)
    if let Ok(item_id) = target.parse::<usize>() {
        let item_path = aika_profile::asset_layout::resolve(
            client_dir,
            &crate::tables::TableKind::ItemList
                .resolve_path(client_dir, profile)
                .to_string_lossy(),
        );
        if let Ok(raw) = fs::read(&item_path) {
            let parsed_table = parse_item_list(&raw, profile).or_else(|err| {
                if matches!(
                    err,
                    aika_formats::table::TableError::ChecksumMismatch { .. }
                ) {
                    eprintln!(
                        "warning: {} checksum mismatch; falling back to lenient decode",
                        item_path.display()
                    );
                    aika_formats::table::parse_item_list_with_policy(
                        &raw,
                        profile,
                        aika_formats::table::ChecksumPolicy::Warn,
                    )
                } else {
                    Err(err)
                }
            });
            if let Ok(table) = parsed_table {
                if let Some(it) = table.records.iter().find(|r| r.id == item_id) {
                    if let Some((skel, msh_stem)) = resolve_item_msh_stem(it, client_dir) {
                        let mp = aika_profile::asset_layout::dir(client_dir, "Mesh")
                            .join(format!("{msh_stem}.msh"));
                        let raw_msh = fs::read(&mp).map_err(|source| ConvertError::Io {
                            path: mp.clone(),
                            source,
                        })?;
                        let msh = parse_msh_with_profile(&raw_msh, profile).map_err(|source| {
                            ConvertError::Msh {
                                path: mp.clone(),
                                source,
                            }
                        })?;
                        let bon = resolve_bon_path(&to_snake_case(&skel), Some(client_dir))
                            .ok()
                            .and_then(|bp| fs::read(bp).ok())
                            .and_then(|b| parse_bon(&b).ok());
                        let tex = if it.texture_id > 0 && msh_stem.len() >= 10 {
                            let tex_stem =
                                format!("{}{:02}", &msh_stem[..msh_stem.len() - 2], it.texture_id);
                            tex_resolver
                                .resolve_slot(&tex_stem)
                                .map(|p| p.to_path_buf())
                                .or_else(|| {
                                    if it.item_type == 1 && &msh_stem[4..8] == "0211" {
                                        let alt =
                                            format!("{}0201{:02}", &msh_stem[..4], it.texture_id);
                                        tex_resolver.resolve_slot(&alt).map(|p| p.to_path_buf())
                                    } else {
                                        None
                                    }
                                })
                                .or_else(|| resolve_msh_texture(&msh_stem, tex_resolver))
                        } else {
                            resolve_msh_texture(&msh_stem, tex_resolver)
                        };
                        let mut parts = vec![SkinnedPartInput {
                            name: msh_stem.clone(),
                            msh,
                            texture_path: tex.clone(),
                        }];
                        // Chest armor (item_type == 3 -> slot 04) often has companion pants/skirt meshes (slots 05/06)
                        if it.item_type == 3 && msh_stem.len() >= 10 {
                            let skel_prefix = &msh_stem[..4];
                            let var_suffix = &msh_stem[6..8];
                            for sub_slot in ["05", "06"] {
                                let sub_stem = format!("{skel_prefix}{sub_slot}{var_suffix}01");
                                let sub_path = aika_profile::asset_layout::dir(client_dir, "Mesh")
                                    .join(format!("{sub_stem}.msh"));
                                if let Ok(sub_raw) = fs::read(&sub_path) {
                                    if let Ok(sub_msh) = parse_msh_with_profile(&sub_raw, profile) {
                                        parts.push(SkinnedPartInput {
                                            name: sub_stem,
                                            msh: sub_msh,
                                            texture_path: tex.clone(),
                                        });
                                    }
                                }
                            }
                        }
                        return Ok((format!("item_{item_id}_{msh_stem}"), bon, parts));
                    }
                }
            }
        }
    }

    // 3. Skeleton / Character / Mob / NPC prefix (e.g. `CH01`, `MT01`, `MT05:02`, `PR01`, `BD01`)
    let (base_target, variant_opt): (&str, Option<String>) =
        if let Some((b, v)) = target.split_once(':') {
            (b.trim(), Some(format!("{:0>2}", v.trim())))
        } else {
            (target, None)
        };
    let bon_path = resolve_bon_path(base_target, Some(client_dir))?;
    let skel_name = bon_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| target.to_string());
    let bon_raw = fs::read(&bon_path).map_err(|source| ConvertError::Io {
        path: bon_path.clone(),
        source,
    })?;
    let bon = parse_bon(&bon_raw).map_err(|source| ConvertError::Bon {
        path: bon_path.clone(),
        source,
    })?;

    // Collect default LOD-0 parts (`*01.msh`) for each distinct part slot `<SKEL><PART>`.
    let mesh_dir = aika_profile::asset_layout::dir(client_dir, "Mesh");
    let skel_upper = skel_name.to_ascii_uppercase();
    let mut by_part: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    if let Ok(entries) = fs::read_dir(&mesh_dir) {
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("msh"))
            })
            .collect();
        paths.sort();
        for p in paths {
            let Some(stem) = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_uppercase())
            else {
                continue;
            };
            if !stem.starts_with(&skel_upper) || stem.len() < skel_upper.len() + 2 {
                continue;
            }
            // Prefer LOD-0 (`01` suffix) when 10-char `<SKEL4><PART2><MODEL2><LOD2>` naming is used.
            let part_key = stem[skel_upper.len()..skel_upper.len() + 2].to_string();
            by_part.entry(part_key).or_default().push(p);
        }
    }

    let mut parts = Vec::new();
    for (_part_key, candidates) in by_part {
        // If a `:VAR` suffix was requested (e.g. `MT05:02`), prefer `*01.msh` matching that 2-digit style variant.
        let variant_match = variant_opt.as_deref().and_then(|var| {
            candidates
                .iter()
                .find(|p| {
                    p.file_stem().is_some_and(|s| {
                        let st = s.to_string_lossy();
                        st.len() >= 8
                            && &st[6..8] == var
                            && st.ends_with("01")
                            && resolve_msh_texture(&st, tex_resolver).is_some()
                    })
                })
                .or_else(|| {
                    candidates.iter().find(|p| {
                        p.file_stem().is_some_and(|s| {
                            let st = s.to_string_lossy();
                            st.len() >= 8 && &st[6..8] == var && st.ends_with("01")
                        })
                    })
                })
                .or_else(|| {
                    candidates.iter().find(|p| {
                        p.file_stem().is_some_and(|s| {
                            let st = s.to_string_lossy();
                            st.len() >= 8 && &st[6..8] == var
                        })
                    })
                })
        });
        // Prefer first `*01.msh` (LOD 0) that has a resolvable texture (avoids dummy cubes like CH05020101.msh),
        // falling back to first `*01.msh`, then first candidate.
        let chosen = variant_match
            .or_else(|| {
                candidates.iter().find(|p| {
                    p.file_stem().is_some_and(|s| {
                        let st = s.to_string_lossy();
                        st.ends_with("01") && resolve_msh_texture(&st, tex_resolver).is_some()
                    })
                })
            })
            .or_else(|| {
                candidates.iter().find(|p| {
                    p.file_stem()
                        .is_some_and(|s| s.to_string_lossy().ends_with("01"))
                })
            })
            .unwrap_or(&candidates[0]);
        let stem = chosen
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "part".into());
        let raw = fs::read(chosen).map_err(|source| ConvertError::Io {
            path: chosen.clone(),
            source,
        })?;
        let msh = parse_msh_with_profile(&raw, profile).map_err(|source| ConvertError::Msh {
            path: chosen.clone(),
            source,
        })?;
        let tex = resolve_msh_texture(&stem, tex_resolver);
        parts.push(SkinnedPartInput {
            name: stem,
            msh,
            texture_path: tex,
        });
    }

    Ok((skel_name, Some(bon), parts))
}

fn resolve_msh_texture(msh_stem: &str, resolver: &TextureResolver) -> Option<PathBuf> {
    if let Some(p) = resolver.resolve_slot(msh_stem) {
        return Some(p.to_path_buf());
    }
    // Fallback: if `<SKEL><PART><MODEL><LOD>` has LOD != 01, try `<prefix>01`.
    if msh_stem.len() >= 10 {
        let base = format!("{}01", &msh_stem[..msh_stem.len() - 2]);
        if let Some(p) = resolver.resolve_slot(&base) {
            return Some(p.to_path_buf());
        }
        // Player pants/lower slots (05/06) share the chest (04) texture.
        let upper = msh_stem.to_ascii_uppercase();
        if upper.starts_with("CH") && matches!(&upper[4..6], "05" | "06") {
            let chest_base = format!("{}04{}01", &upper[..4], &upper[6..8]);
            if let Some(p) = resolver.resolve_slot(&chest_base) {
                return Some(p.to_path_buf());
            }
        } else if upper.starts_with("CH") && &upper[4..6] == "02" {
            if &upper[7..8] == "2" {
                let alt = format!("{}02{}101", &upper[..4], &upper[6..7]);
                if let Some(p) = resolver.resolve_slot(&alt) {
                    return Some(p.to_path_buf());
                }
            }
            if matches!(&upper[6..8], "11" | "12") {
                let alt = format!("{}020101", &upper[..4]);
                if let Some(p) = resolver.resolve_slot(&alt) {
                    return Some(p.to_path_buf());
                }
            }
        } else if !upper.starts_with("CH") && &upper[4..6] != "01" {
            // Non-CH multi-part skeletons (e.g. MT01020101) share the primary part 01 texture.
            let part01_var = format!("{}01{}01", &upper[..4], &upper[6..8]);
            if let Some(p) = resolver.resolve_slot(&part01_var) {
                return Some(p.to_path_buf());
            }
            let part01_base = format!("{}010101", &upper[..4]);
            if let Some(p) = resolver.resolve_slot(&part01_base) {
                return Some(p.to_path_buf());
            }
        }
    }
    None
}

/// Resolves a player equipment `ItemRecord` into `(skeleton_name, msh_stem)` under `<client>/Mesh/`.
///
/// Confirmed player armor mapping (`[CONFIRMED]` across both official clients):
/// - `class_requirement` `1..=59` -> player class `CH{(class_requirement / 10) + 1:02}` (covers tiers 1/2/3:
///   `1..=3 -> CH01`, `11..=13 -> CH02`, ..., `51..=53 -> CH06`); `class_requirement == 0` checks `CH01..=CH06`.
/// - `item_type` -> part slot: `0 -> 01` (Face), `1 -> 02` (Hair), `2 -> 03` (Helm),
///   `3 -> 04` (Armor/Chest), `4 -> 07` (Gloves/Gauntlets), `5 -> 08` (Boots).
/// - `mesh_id_variant == 99` on helms (`item_type == 2`) is intentionally meshless (invisible helm).
pub fn resolve_item_msh_stem(
    item: &aika_formats::table::ItemRecord,
    client_dir: &Path,
) -> Option<(String, String)> {
    let part: u16 = match item.item_type {
        0 => 1, // Face
        1 => 2, // Hair
        2 => 3, // Helm
        3 => 4, // Armor / Chest
        4 => 7, // Gloves / Gauntlets
        5 => 8, // Boots
        _ => return None,
    };
    if item.item_type == 2 && item.mesh_id_variant == 99 {
        return None;
    }

    let mesh_dir = aika_profile::asset_layout::dir(client_dir, "Mesh");
    let var = item.mesh_id_variant.max(1);
    let candidate_classes: Vec<u16> = if item.skin_index > 0 && item.skin_index <= 6 {
        vec![item.skin_index]
    } else if (1..=59).contains(&item.class_requirement) {
        vec![(item.class_requirement / 10) + 1]
    } else if item.class_requirement == 0 {
        vec![1, 2, 3, 4, 5, 6]
    } else {
        return None;
    };

    for c in candidate_classes {
        let skel = format!("CH{c:02}");
        let cand = format!("{skel}{part:02}{var:02}01");
        if mesh_dir.join(format!("{cand}.msh")).is_file() {
            return Some((skel, cand));
        }
    }
    None
}

/// Summary of 100% structural + bind-pose audit across all `.bon` and `.msh` files in a client.
#[derive(Debug, Default, Clone, Serialize)]
pub struct ClientSkinAuditReport {
    /// Number of skeleton files examined.
    pub bon_total: usize,
    /// Number of skeleton files parsed successfully.
    pub bon_ok: usize,
    /// Number of skeletons with a self-parented root.
    pub bon_self_parent_root: usize,
    /// Number of skeletons with multiple roots.
    pub bon_multi_root: usize,
    /// Number of skeleton files that failed parsing.
    pub bon_failed: usize,
    /// Number of skinned mesh files examined.
    pub msh_total: usize,
    /// Number of skinned mesh files parsed successfully.
    pub msh_ok: usize,
    /// Number of skinned mesh files that failed parsing.
    pub msh_failed: usize,
    /// Counts of parsed meshes by vertex format.
    pub msh_by_fvf: BTreeMap<String, usize>,
    /// Number of mesh files with normalized weights.
    pub msh_weights_normalized_files: usize,
    /// Number of vertices whose weights were normalized.
    pub msh_weights_normalized_verts: usize,
    /// Largest measured bind-pose error.
    pub bind_pose_max_err: f32,
    /// Number of bind-pose checks that failed.
    pub bind_pose_failures: usize,
    /// Descriptions of audit failures.
    pub failures: Vec<String>,
}

/// Audits 100% of `.bon` and `.msh` files in `client_dir` (structural + bind-pose identity).
pub fn audit_client_bon_and_msh(
    client_dir: &Path,
    profile: &VersionProfile,
) -> ClientSkinAuditReport {
    let mut rep = ClientSkinAuditReport::default();

    // 1. Audit all .bon files in Ani/
    let ani_dir = aika_profile::asset_layout::dir(client_dir, "Ani");
    if let Ok(entries) = fs::read_dir(&ani_dir) {
        let mut bons: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("bon"))
            })
            .collect();
        bons.sort();
        for p in bons {
            rep.bon_total += 1;
            match fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|raw| parse_bon(&raw).map_err(|e| e.to_string()))
            {
                Ok(b) => {
                    rep.bon_ok += 1;
                    if b.has_self_parent_root {
                        rep.bon_self_parent_root += 1;
                    }
                    if b.root_indices.len() > 1 {
                        rep.bon_multi_root += 1;
                    }
                }
                Err(e) => {
                    rep.bon_failed += 1;
                    rep.failures.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }

    // 2. Audit all .msh files in Mesh/ (including bind-pose identity check!)
    let mesh_dir = aika_profile::asset_layout::dir(client_dir, "Mesh");
    if let Ok(entries) = fs::read_dir(&mesh_dir) {
        let mut mshs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("msh"))
            })
            .collect();
        mshs.sort();
        for p in mshs {
            rep.msh_total += 1;
            let raw = match fs::read(&p) {
                Ok(r) => r,
                Err(e) => {
                    rep.msh_failed += 1;
                    rep.failures.push(format!("{}: {e}", p.display()));
                    continue;
                }
            };
            match parse_msh_with_profile(&raw, profile) {
                Ok(msh) => {
                    rep.msh_ok += 1;
                    *rep.msh_by_fvf.entry(msh.fvf.hex_name().into()).or_insert(0) += 1;
                    if msh.normalized_weight_count > 0 {
                        rep.msh_weights_normalized_files += 1;
                        rep.msh_weights_normalized_verts += msh.normalized_weight_count;
                    }
                    // Bind-pose identity check on every .msh!
                    let stem = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "msh".into());
                    let ch = assemble_skinned_character(
                        &stem,
                        None,
                        &[SkinnedPartInput {
                            name: stem.clone(),
                            msh,
                            texture_path: None,
                        }],
                    );
                    let (max_err, _mean) = measure_bind_pose_error(&ch);
                    if max_err > rep.bind_pose_max_err {
                        rep.bind_pose_max_err = max_err;
                    }
                    if max_err > 1e-2 {
                        rep.bind_pose_failures += 1;
                        rep.failures
                            .push(format!("{}: bind-pose max_err={max_err:.5}", p.display()));
                    }
                }
                Err(e) => {
                    rep.msh_failed += 1;
                    rep.failures.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }

    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mat4_inverse_and_trs_roundtrip_preserve_bind_pose() {
        let rot = quat_from_axis_angle([0.0, 1.0, 0.0], 0.75);
        let m = compose_trs([1.5, -2.25, 3.0], rot, [1.0, 1.0, 1.0]);
        let inv = mat4_inverse(&m).expect("invertible");
        let prod = mat4_mul(&m, &inv);
        for i in 0..16 {
            assert!(
                (prod[i] - MAT4_IDENTITY[i]).abs() < 1e-5,
                "prod[{i}]={} != {}",
                prod[i],
                MAT4_IDENTITY[i]
            );
        }

        let (t, q, s) = decompose_trs(&m);
        let recomposed = compose_trs(t, q, s);
        for i in 0..16 {
            assert!((m[i] - recomposed[i]).abs() < 1e-4);
        }
    }

    #[test]
    fn resolves_player_armor_across_all_tiers_slots_and_invisible_helm() {
        let tmp = std::env::temp_dir().join("aika_test_armor_resolve");
        let _ = fs::remove_dir_all(&tmp);
        let mesh_dir = aika_profile::asset_layout::dir(&tmp, "Mesh");
        fs::create_dir_all(&mesh_dir).expect("mkdir");

        // Create synthetic .msh files for all 4 armor slots across tiers 1/2/3 and class 0..6.
        for name in [
            "CH01030501.msh", // Warrior Helm (tier 1, slot 03, var 05)
            "CH02040601.msh", // Crusader Armor (tier 2, slot 04, var 06)
            "CH04070801.msh", // Dual Gunner Gloves (tier 3, slot 07, var 08)
            "CH06081201.msh", // Cleric Boots (tier 3, slot 08, var 12)
            "CH03039901.msh", // Even if a dummy 99 file existed, helm mv=99 is invisible
        ] {
            fs::write(mesh_dir.join(name), b"stub").expect("write");
        }

        let mk =
            |item_type: u16, class_requirement: u16, mv: u16| aika_formats::table::ItemRecord {
                id: 1,
                name: String::new(),
                name_alt: String::new(),
                description: String::new(),
                is_stackable: 0,
                item_type,
                use_flag_0x104: 0,
                subtype_0x108: 0,
                use_effect: 0,
                effect_group_0x10c: 0,
                delay_use: 0,
                price_honor: 0,
                price_medal: 0,
                price_gold: 0,
                buy_price: 0,
                sell_price: 0,
                class_requirement,
                equipment_slot_mask: 0,
                skin_index: 0,
                mesh_id_variant: mv,
                mesh_variants_extra: [0; 3],
                texture_id: 0,
                texture_variants_extra: [0; 3],
                icon_id: 0,
                max_stack: 1,
                tint_id: 0,
                expires: false,
                min_level: 1,
                duration: 0,
                atk_fis: 0,
                def_fis: 0,
                mag_atk: 0,
                def_mag: 0,
                hp: 0,
                mp: 0,
                rarity: 0,
                trade_type: 0,
                durability: 0,
                effects: [0; 3],
                effect_values: [0; 3],
                change: false,
                reduction: false,
                fortification: false,
                rank: 0,
                max_level: 0,
                type_price_item: 0,
                type_price_item_value: 0,
                can_sealed: 0,
            };

        // Tier 1 Helm -> slot 03
        assert_eq!(
            resolve_item_msh_stem(&mk(2, 1, 5), &tmp),
            Some(("CH01".into(), "CH01030501".into()))
        );
        // Tier 2 Armor -> slot 04
        assert_eq!(
            resolve_item_msh_stem(&mk(3, 12, 6), &tmp),
            Some(("CH02".into(), "CH02040601".into()))
        );
        // Tier 3 Gloves -> slot 07 (class_requirement 33 -> CH04)
        assert_eq!(
            resolve_item_msh_stem(&mk(4, 33, 8), &tmp),
            Some(("CH04".into(), "CH04070801".into()))
        );
        // Tier 3 Boots -> slot 08 (class_requirement 53 -> CH06)
        assert_eq!(
            resolve_item_msh_stem(&mk(5, 53, 12), &tmp),
            Some(("CH06".into(), "CH06081201".into()))
        );
        // class_requirement == 0 (all-class) resolves first matching class
        assert_eq!(
            resolve_item_msh_stem(&mk(2, 0, 5), &tmp),
            Some(("CH01".into(), "CH01030501".into()))
        );
        // Invisible helm (mv == 99) intentionally returns None
        assert_eq!(resolve_item_msh_stem(&mk(2, 21, 99), &tmp), None);

        let _ = fs::remove_dir_all(&tmp);
    }
}
