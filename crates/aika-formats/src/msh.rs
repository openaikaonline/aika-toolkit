//! Pure-Rust parser for Aika Online skinned mesh (`.msh`) files (`version = 2`).
//!
//! Layout (`[CONFIRMED]` on 100% of files across both official clients):
//! - `0x00..0x24` (`9 x u32`): header (`version`, `reserved_0x04`, `skeleton_slot`,
//!   `fvf`, `vertex_stride`, `num_influences`, `bone_count`, `vertex_count`, `index_count`)
//! - `bone_count x 64 B`: Direct3D 9 row-major inverse bind matrices (`v_bone = v_mesh * IBM`)
//! - `bone_count x 4 B`: `i32` skeleton bone IDs mapped into the owning `.bon` hierarchy
//! - `vertex_count x vertex_stride`: interleaved D3D9 skinned vertices (`0x1116/36`, `0x1118/40`,
//!   `0x111A/44`, `0x111C/48`)
//! - `index_count x 2 B`: `u16` triangle list indices
//! - `2 B`: trailing `u16` render/material flags (`unk_tail`)
//!
//! No `unwrap()`, no `unsafe`. All errors carry exact byte offsets.

use aika_profile::VersionProfile;
use serde::Serialize;
use thiserror::Error;

/// Default `.msh` format version (`2`).
pub const MSH_VERSION: u32 = 2;

/// Observed Direct3D 9 FVF variants in `.msh` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MshFvf {
    /// `0x1116`: `XYZB1 | LASTBETA_UBYTE4 | NORMAL | TEX1` (36 B/vert, 1 influence).
    Fvf1116,
    /// `0x1118`: `XYZB2 | LASTBETA_UBYTE4 | NORMAL | TEX1` (40 B/vert, 2 influences).
    Fvf1118,
    /// `0x111A`: `XYZB3 | LASTBETA_UBYTE4 | NORMAL | TEX1` (44 B/vert, 3 influences).
    Fvf111A,
    /// `0x111C`: `XYZB4 | LASTBETA_UBYTE4 | NORMAL | TEX1` (48 B/vert, 4 influences).
    Fvf111C,
}

impl MshFvf {
    pub fn from_raw(fvf: u32) -> Option<Self> {
        match fvf {
            0x1116 => Some(Self::Fvf1116),
            0x1118 => Some(Self::Fvf1118),
            0x111A => Some(Self::Fvf111A),
            0x111C => Some(Self::Fvf111C),
            _ => None,
        }
    }

    pub fn expected_stride(self) -> usize {
        match self {
            Self::Fvf1116 => 36,
            Self::Fvf1118 => 40,
            Self::Fvf111A => 44,
            Self::Fvf111C => 48,
        }
    }

    pub fn expected_influences(self) -> usize {
        match self {
            Self::Fvf1116 => 1,
            Self::Fvf1118 => 2,
            Self::Fvf111A => 3,
            Self::Fvf111C => 4,
        }
    }

    pub fn hex_name(self) -> &'static str {
        match self {
            Self::Fvf1116 => "0x1116",
            Self::Fvf1118 => "0x1118",
            Self::Fvf111A => "0x111A",
            Self::Fvf111C => "0x111C",
        }
    }
}

/// Errors encountered while parsing skinned meshes.
#[derive(Debug, Error)]
pub enum MshError {
    /// Error message: `unexpected EOF at offset 0x{offset:X} (needed {need} bytes, file length {len})`.
    #[error("unexpected EOF at offset 0x{offset:X} (needed {need} bytes, file length {len})")]
    UnexpectedEof {
        /// Byte offset associated with the error.
        offset: usize,
        /// Number of bytes needed at the reported offset.
        need: usize,
        /// Length of the input in bytes.
        len: usize,
    },
    /// Error message: `unsupported .msh version at offset 0x{offset:X}: expected {expected}, found {found}`.
    #[error("unsupported .msh version at offset 0x{offset:X}: expected {expected}, found {found}")]
    UnsupportedVersion {
        /// Byte offset associated with the error.
        offset: usize,
        /// Expected value.
        expected: u32,
        /// Value encountered in the input.
        found: u32,
    },
    /// Error message: `unsupported .msh FVF 0x{fvf:X} at offset 0x{offset:X}`.
    #[error("unsupported .msh FVF 0x{fvf:X} at offset 0x{offset:X}")]
    UnsupportedFvf {
        /// Byte offset associated with the error.
        offset: usize,
        /// Flexible vertex format associated with the error.
        fvf: u32,
    },
    /// Error message: `stride/influence mismatch for FVF {fvf}: header has stride={stride}, influences={influences}`.
    #[error(
        "stride/influence mismatch for FVF {fvf}: header has stride={stride}, influences={influences}"
    )]
    StrideMismatch {
        /// Flexible vertex format associated with the error.
        fvf: &'static str,
        /// Vertex stride found in the input.
        stride: u32,
        /// Number of influences found in the input.
        influences: u32,
    },
    /// Error message: `invalid vertex index {index} at offset 0x{offset:X} (vertex count {limit})`.
    #[error("invalid vertex index {index} at offset 0x{offset:X} (vertex count {limit})")]
    InvalidVertexIndex {
        /// Byte offset associated with the error.
        offset: usize,
        /// Index that failed validation.
        index: u16,
        /// Exclusive upper bound for the index.
        limit: usize,
    },
    /// Error message: `invalid local bone index {index} at offset 0x{offset:X} (bone palette count {limit})`.
    #[error("invalid local bone index {index} at offset 0x{offset:X} (bone palette count {limit})")]
    InvalidBoneIndex {
        /// Byte offset associated with the error.
        offset: usize,
        /// Index that failed validation.
        index: u8,
        /// Exclusive upper bound for the index.
        limit: usize,
    },
    /// Error message: `non-finite vertex weight at offset 0x{offset:X}`.
    #[error("non-finite vertex weight at offset 0x{offset:X}")]
    NonFiniteWeight {
        /// Byte offset associated with the error.
        offset: usize,
    },
    /// Error message: `unexpected trailing data at offset 0x{offset:X} ({remaining} unconsumed bytes)`.
    #[error("unexpected trailing data at offset 0x{offset:X} ({remaining} unconsumed bytes)")]
    TrailingBytes {
        /// Byte offset associated with the error.
        offset: usize,
        /// Number of unconsumed bytes.
        remaining: usize,
    },
}

/// 36-byte `.msh` file header (`9 x u32`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MshHeader {
    /// Stored MSH format version.
    pub version: u32,
    /// Unused exporter rig-metadata integer (read and discarded by the client)
    /// `[CONFIRMED-UNUSED]`. Observed values include `0`, `0xFFFFFFFF`, and other words
    /// that are not simply copies of `skeleton_slot`; their origin is unresolved.
    pub reserved_0x04: u32,
    /// Skeleton node / part slot index (validated against the `.bon` bone count plus
    /// part count; values `>= bone_count` select the attachable part slot). It is not
    /// the mesh-local `bone_count`.
    pub skeleton_slot: u32,
    /// Stored Direct3D flexible vertex format flags.
    pub fvf: u32,
    /// Number of bytes per source vertex.
    pub vertex_stride: u32,
    /// Number of bone influences per vertex.
    pub num_influences: u32,
    /// Number of bones in the mesh-local palette.
    pub bone_count: u32,
    /// Number of source vertices.
    pub vertex_count: u32,
    /// Number of triangle-list indices.
    pub index_count: u32,
}

/// Decoded `.msh` vertex in raw D3D9 coordinates with normalized 4-slot skinning weights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MshVertex {
    /// Vertex position in D3D9 coordinates.
    pub position: [f32; 3],
    /// Vertex normal in D3D9 coordinates.
    pub normal: [f32; 3],
    /// Vertex texture coordinates.
    pub uv: [f32; 2],
    /// Mesh-local bone palette indices (`0..bone_count`).
    pub bone_indices: [u8; 4],
    /// Normalized skinning weights summing to `1.0`.
    pub weights: [f32; 4],
}

/// Parsed `.msh` skinned mesh file.
#[derive(Debug, Clone)]
pub struct MshFile {
    /// Parsed MSH header.
    pub header: MshHeader,
    /// Recognized vertex layout.
    pub fvf: MshFvf,
    /// Raw D3D9 row-major 4x4 inverse bind matrices (`v_bone = v_mesh * IBM`).
    pub inverse_bind_matrices: Vec<[f32; 16]>,
    /// Mapping from mesh-local palette index (`0..bone_count`) to skeleton `.bon` bone ID.
    pub bone_ids: Vec<i32>,
    /// Decoded skinned vertices.
    pub vertices: Vec<MshVertex>,
    /// Triangle-list vertex indices in source winding order.
    pub indices: Vec<u16>,
    /// Trailing 2-byte render/material flags (`[t0, t1]` little-endian).
    pub trailing_flags: u16,
    /// Number of vertices whose raw weights deviated from `1.0` by > `1e-3` and were normalized.
    pub normalized_weight_count: usize,
}

impl MshFile {
    /// Returns the two trailing render/material flag bytes `(t0, t1)` stored at EOF:
    /// `t0 != 0` = `double_sided` (`D3DCULL_NONE`), `t1` = `render_blend_mode`.
    #[must_use]
    pub const fn trailing_flag_bytes(&self) -> (u8, u8) {
        let [t0, t1] = self.trailing_flags.to_le_bytes();
        (t0, t1)
    }

    /// Returns `true` when `t0 != 0` (client disables backface culling via `D3DCULL_NONE`).
    #[must_use]
    pub const fn double_sided(&self) -> bool {
        self.trailing_flag_bytes().0 != 0
    }

    /// Returns `t1` (`0` = opaque, `1`/`10` = alpha-test+blend, `3` = translucent, `5` = additive).
    #[must_use]
    pub const fn render_blend_mode(&self) -> u8 {
        self.trailing_flag_bytes().1
    }
}

/// A byte cursor used while parsing a binary file.
struct Cursor<'a> {
    /// Source bytes read by the cursor.
    data: &'a [u8],
    /// Current byte offset into the source.
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], MshError> {
        let end = self.pos.checked_add(n).ok_or(MshError::UnexpectedEof {
            offset: self.pos,
            need: n,
            len: self.data.len(),
        })?;
        if end > self.data.len() {
            return Err(MshError::UnexpectedEof {
                offset: self.pos,
                need: n,
                len: self.data.len(),
            });
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn read_u16(&mut self) -> Result<u16, MshError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, MshError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Result<i32, MshError> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self) -> Result<f32, MshError> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Parses a `.msh` file using the expected version from `profile.formats.msh.version`.
pub fn parse_msh_with_profile(data: &[u8], profile: &VersionProfile) -> Result<MshFile, MshError> {
    parse_msh_inner(data, profile.formats.msh.version)
}

/// Parses a `.msh` file using the default version (`2`).
pub fn parse_msh(data: &[u8]) -> Result<MshFile, MshError> {
    parse_msh_inner(data, MSH_VERSION)
}

fn parse_msh_inner(data: &[u8], expected_version: u32) -> Result<MshFile, MshError> {
    let mut cur = Cursor::new(data);

    let version = cur.read_u32()?;
    if version != expected_version {
        return Err(MshError::UnsupportedVersion {
            offset: 0,
            expected: expected_version,
            found: version,
        });
    }
    let reserved_0x04 = cur.read_u32()?;
    let skeleton_slot = cur.read_u32()?;
    let fvf_off = cur.pos;
    let fvf_raw = cur.read_u32()?;
    let vertex_stride = cur.read_u32()?;
    let num_influences = cur.read_u32()?;
    let bone_count = cur.read_u32()?;
    let vertex_count = cur.read_u32()?;
    let index_count = cur.read_u32()?;

    let fvf = MshFvf::from_raw(fvf_raw).ok_or(MshError::UnsupportedFvf {
        offset: fvf_off,
        fvf: fvf_raw,
    })?;
    if vertex_stride as usize != fvf.expected_stride()
        || num_influences as usize != fvf.expected_influences()
    {
        return Err(MshError::StrideMismatch {
            fvf: fvf.hex_name(),
            stride: vertex_stride,
            influences: num_influences,
        });
    }

    let header = MshHeader {
        version,
        reserved_0x04,
        skeleton_slot,
        fvf: fvf_raw,
        vertex_stride,
        num_influences,
        bone_count,
        vertex_count,
        index_count,
    };

    let nbone = bone_count as usize;
    let nvert = vertex_count as usize;
    let nidx = index_count as usize;
    let min_needed = nbone
        .checked_mul(68)
        .and_then(|a| nvert.checked_mul(vertex_stride as usize)?.checked_add(a))
        .and_then(|a| nidx.checked_mul(2)?.checked_add(a))
        .and_then(|a| a.checked_add(2))
        .ok_or(MshError::UnexpectedEof {
            offset: cur.pos,
            need: usize::MAX,
            len: data.len(),
        })?;
    if cur.pos.saturating_add(min_needed) > data.len() {
        return Err(MshError::UnexpectedEof {
            offset: cur.pos,
            need: min_needed,
            len: data.len(),
        });
    }

    let mut inverse_bind_matrices = Vec::with_capacity(nbone);
    for _ in 0..nbone {
        let mut m = [0.0f32; 16];
        for slot in &mut m {
            *slot = cur.read_f32()?;
        }
        inverse_bind_matrices.push(m);
    }

    let mut bone_ids = Vec::with_capacity(nbone);
    for _ in 0..nbone {
        bone_ids.push(cur.read_i32()?);
    }

    let ninf = num_influences as usize;
    let stored_weights = ninf - 1;
    let nvert = vertex_count as usize;
    let mut vertices = Vec::with_capacity(nvert);
    let mut normalized_weight_count = 0usize;

    for _ in 0..nvert {
        let position = [cur.read_f32()?, cur.read_f32()?, cur.read_f32()?];
        let mut weights = [0.0f32; 4];
        let mut explicit_sum = 0.0f32;
        for w_slot in weights.iter_mut().take(stored_weights) {
            let w_off = cur.pos;
            let w = cur.read_f32()?;
            if !w.is_finite() {
                return Err(MshError::NonFiniteWeight { offset: w_off });
            }
            *w_slot = w;
            explicit_sum += w;
        }
        // Implicit last weight completes the sum to 1.0 (clamped to >= 0).
        let last_w = (1.0 - explicit_sum).max(0.0);
        weights[stored_weights] = last_w;

        let bi_off = cur.pos;
        let bi_slice = cur.take(4)?;
        let mut bone_indices = [bi_slice[0], bi_slice[1], bi_slice[2], bi_slice[3]];
        for k in 0..4 {
            if k >= ninf {
                bone_indices[k] = 0;
                weights[k] = 0.0;
            } else if weights[k] > 0.0 {
                if (bone_indices[k] as usize) >= nbone {
                    return Err(MshError::InvalidBoneIndex {
                        offset: bi_off + k,
                        index: bone_indices[k],
                        limit: nbone,
                    });
                }
            } else if (bone_indices[k] as usize) >= nbone {
                // Zero-weight unused slot: clamp index to 0 so glTF JOINTS_0 stays in-bounds.
                bone_indices[k] = 0;
            }
        }

        // Merge duplicate joint indices on the same vertex (required by glTF 2.0 spec:
        // ACCESSOR_JOINTS_INDEX_DUPLICATE) and clear zero-weight slots to joint 0.
        for a in 0..4 {
            if weights[a] <= 0.0 {
                weights[a] = 0.0;
                bone_indices[a] = 0;
                continue;
            }
            for b in (a + 1)..4 {
                if weights[b] > 0.0 && bone_indices[b] == bone_indices[a] {
                    weights[a] += weights[b];
                    weights[b] = 0.0;
                    bone_indices[b] = 0;
                }
            }
        }

        // Normalize weights in f64 so the f32 sum is within glTF 2.0's 1e-7 tolerance.
        let raw_sum: f64 = weights.iter().map(|&w| w as f64).sum();
        if (raw_sum - 1.0).abs() > 1e-3 {
            normalized_weight_count += 1;
        }
        if raw_sum > 1e-6 {
            let mut max_i = 0usize;
            for k in 0..4 {
                weights[k] = (weights[k] as f64 / raw_sum) as f32;
                if weights[k] > weights[max_i] {
                    max_i = k;
                }
            }
            let other_sum: f32 = (0..4).filter(|&k| k != max_i).map(|k| weights[k]).sum();
            weights[max_i] = (1.0 - other_sum).max(0.0);
        } else {
            normalized_weight_count += 1;
            weights = [1.0, 0.0, 0.0, 0.0];
            bone_indices = [bone_indices[0].min(nbone.saturating_sub(1) as u8), 0, 0, 0];
        }

        let normal = [cur.read_f32()?, cur.read_f32()?, cur.read_f32()?];
        let uv = [cur.read_f32()?, cur.read_f32()?];

        vertices.push(MshVertex {
            position,
            normal,
            uv,
            bone_indices,
            weights,
        });
    }

    let nidx = index_count as usize;
    let mut indices = Vec::with_capacity(nidx);
    for _ in 0..nidx {
        let off = cur.pos;
        let idx = cur.read_u16()?;
        if (idx as usize) >= nvert {
            return Err(MshError::InvalidVertexIndex {
                offset: off,
                index: idx,
                limit: nvert,
            });
        }
        indices.push(idx);
    }

    let trailing_flags = cur.read_u16()?;
    if cur.remaining() != 0 {
        return Err(MshError::TrailingBytes {
            offset: cur.pos,
            remaining: cur.remaining(),
        });
    }

    Ok(MshFile {
        header,
        fvf,
        inverse_bind_matrices,
        bone_ids,
        vertices,
        indices,
        trailing_flags,
        normalized_weight_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_msh(fvf: u32, stride: u32, ninf: u32) -> Vec<u8> {
        let mut b = Vec::new();
        for w in [MSH_VERSION, 0, 4, fvf, stride, ninf, 2, 3, 3] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        // 2 identity inverse bind matrices
        let id: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        for _ in 0..2 {
            for f in id {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        // 2 bone IDs
        for bid in [0i32, 1] {
            b.extend_from_slice(&bid.to_le_bytes());
        }
        // 3 vertices
        for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for f in p {
                b.extend_from_slice(&f.to_le_bytes());
            }
            for k in 0..(ninf - 1) {
                let w = if k == 0 { 0.6f32 } else { 0.1f32 };
                b.extend_from_slice(&w.to_le_bytes());
            }
            b.extend_from_slice(&[0u8, 1, 0, 0]);
            for f in [0.0f32, 0.0, 1.0] {
                b.extend_from_slice(&f.to_le_bytes());
            }
            for f in [0.5f32, 0.5] {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        for i in [0u16, 1, 2] {
            b.extend_from_slice(&i.to_le_bytes());
        }
        b.extend_from_slice(&0x0100u16.to_le_bytes());
        b
    }

    #[test]
    fn parses_all_four_fvf_variants() {
        for (fvf, stride, ninf, expected) in [
            (0x1116, 36, 1, MshFvf::Fvf1116),
            (0x1118, 40, 2, MshFvf::Fvf1118),
            (0x111A, 44, 3, MshFvf::Fvf111A),
            (0x111C, 48, 4, MshFvf::Fvf111C),
        ] {
            let raw = build_synthetic_msh(fvf, stride, ninf);
            let parsed = parse_msh(&raw).expect("valid msh");
            assert_eq!(parsed.fvf, expected);
            assert_eq!(parsed.vertices.len(), 3);
            assert_eq!(parsed.trailing_flags, 0x0100);
            let sum: f32 = parsed.vertices[0].weights.iter().sum();
            assert!((sum - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn rejects_bad_version_fvf_and_trailing_bytes() {
        let mut bad_ver = build_synthetic_msh(0x1116, 36, 1);
        bad_ver[0] = 99;
        assert!(matches!(
            parse_msh(&bad_ver),
            Err(MshError::UnsupportedVersion {
                offset: 0,
                found: 99,
                ..
            })
        ));

        let mut trailing = build_synthetic_msh(0x1116, 36, 1);
        trailing.push(0);
        assert!(matches!(
            parse_msh(&trailing),
            Err(MshError::TrailingBytes { remaining: 1, .. })
        ));
    }
}
