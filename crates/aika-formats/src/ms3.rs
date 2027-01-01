//! Pure-Rust parser for Aika Online static `.MS3` mesh files (`magic = 2222`).
//!
//! Supports all observed vertex layout combinations across client versions:
//! - Indexed-position streams (`vertex_flags = 0x0` and `0x10000`, with or without lightmap UVs)
//! - Split-stream direct position+normal + UV streams (`vertex_flags = 0x1` with or
//!   without lightmap UVs, and `0x10001` with diffuse color)
//! - Multi-subset meshes (`40`-byte subset records with per-subset AABBs)
//! - Multi-chunk meshes (`mesh_count >= 1`) and 0-vertex effect placeholders.
//!
//! No `unwrap()`, no `unsafe`. All errors include the byte offset within the file.

use crate::table::decode_cp1252_cstr;
use aika_profile::VersionProfile;
use serde::Serialize;
use thiserror::Error;

/// Default `.MS3` magic number (`0x000008AE`).
pub const MS3_MAGIC: u32 = 2222;

/// Fixed byte length of each texture slot name record in `.MS3`.
pub const MS3_TEXTURE_SLOT_SIZE: usize = 50;

/// Fixed byte length of each subset record (`16 B` indices/counts + `24 B` AABB).
pub const MS3_SUBSET_RECORD_SIZE: usize = 40;

/// Errors encountered while parsing static meshes.
#[derive(Debug, Error)]
pub enum Ms3Error {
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
    /// Error message: `invalid MS3 magic at offset 0x{offset:X}: expected {expected}, found {found}`.
    #[error("invalid MS3 magic at offset 0x{offset:X}: expected {expected}, found {found}")]
    InvalidMagic {
        /// Byte offset associated with the error.
        offset: usize,
        /// Expected value.
        expected: u32,
        /// Value encountered in the input.
        found: u32,
    },
    /// Error message: `unsupported MS3 vertex_flags 0x{flags:X} at offset 0x{offset:X}`.
    #[error("unsupported MS3 vertex_flags 0x{flags:X} at offset 0x{offset:X}")]
    UnsupportedVertexFlags {
        /// Byte offset associated with the error.
        offset: usize,
        /// Unsupported flags found in the input.
        flags: u32,
    },
    /// Error message: `unsupported MS3 chunk_type {value} at offset 0x{offset:X} (expected 0)`.
    #[error("unsupported MS3 chunk_type {value} at offset 0x{offset:X} (expected 0)")]
    UnsupportedChunkType {
        /// Byte offset associated with the error.
        offset: usize,
        /// Value found in the input.
        value: u16,
    },
    /// Error message: `invalid position index {index} at offset 0x{offset:X} (position count {limit})`.
    #[error("invalid position index {index} at offset 0x{offset:X} (position count {limit})")]
    InvalidPositionIndex {
        /// Byte offset associated with the error.
        offset: usize,
        /// Index that failed validation.
        index: u32,
        /// Exclusive upper bound for the index.
        limit: usize,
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
    /// Error message: `unexpected trailing data at offset 0x{offset:X} ({remaining} unconsumed bytes)`.
    #[error("unexpected trailing data at offset 0x{offset:X} ({remaining} unconsumed bytes)")]
    TrailingBytes {
        /// Byte offset associated with the error.
        offset: usize,
        /// Number of unconsumed bytes.
        remaining: usize,
    },
}

/// Vertex layout variant determined by `(vertex_flags, has_lightmap)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ms3VertexFormat {
    /// `vertex_flags = 0x0, has_lightmap = 0`: indexed positions + `12 B/vert (pos_idx, u, v)`.
    PosUv,
    /// `vertex_flags = 0x0, has_lightmap = 1`: indexed positions + `20 B/vert (pos_idx, u, v, lu, lv)`.
    PosUvLightmap,
    /// `vertex_flags = 0x10000, has_lightmap = 0`: indexed positions + `16 B/vert (pos_idx, u, v, bgra)`.
    PosColorUv,
    /// `vertex_flags = 0x10000, has_lightmap = 1`: indexed positions + `24 B/vert (pos_idx, u, v, lu, lv, bgra)`.
    PosColorUvLightmap,
    /// `vertex_flags = 0x1, has_lightmap = 0`: direct `24 B/vert (pos, normal)` + `8 B/vert (u, v)`.
    PosNormalUv,
    /// `vertex_flags = 0x1, has_lightmap = 1`: direct `24 B/vert (pos, normal)` + `16 B/vert (u, v, lu, lv)`.
    PosNormalUvLightmap,
    /// `vertex_flags = 0x10001, has_lightmap = 0`: direct `24 B/vert (pos, normal)` + `12 B/vert (u, v, bgra)`.
    PosNormalColorUv,
}

impl Ms3VertexFormat {
    pub fn from_flags(vertex_flags: u32, has_lightmap: bool) -> Option<Self> {
        match (vertex_flags, has_lightmap) {
            (0x0, false) => Some(Self::PosUv),
            (0x0, true) => Some(Self::PosUvLightmap),
            (0x1_0000, false) => Some(Self::PosColorUv),
            (0x1_0000, true) => Some(Self::PosColorUvLightmap),
            (0x1, false) => Some(Self::PosNormalUv),
            (0x1, true) => Some(Self::PosNormalUvLightmap),
            (0x1_0001, false) => Some(Self::PosNormalColorUv),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::PosUv => "pos_uv",
            Self::PosUvLightmap => "pos_uv_lightmap",
            Self::PosColorUv => "pos_color_uv",
            Self::PosColorUvLightmap => "pos_color_uv_lightmap",
            Self::PosNormalUv => "pos_normal_uv",
            Self::PosNormalUvLightmap => "pos_normal_uv_lightmap",
            Self::PosNormalColorUv => "pos_normal_color_uv",
        }
    }
}

/// 28-byte `.MS3` file header (`7 x u32`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ms3Header {
    /// Magic number identifying the MS3 format.
    pub magic: u32,
    /// Stored render flag at offset `0x04`.
    pub render_flag_0x04: u32,
    /// Stored render layer value at offset `0x08`.
    pub render_layer_0x08: i32,
    /// Stored lightmap-presence value.
    pub has_lightmap: u32,
    /// Number of declared texture groups.
    pub texture_group_count: u32,
    /// Number of geometry chunks.
    pub mesh_count: u32,
    /// Flags selecting the source vertex layout.
    pub vertex_flags: u32,
}

/// One texture slot group in the `.MS3` header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ms3TextureGroup {
    /// Number of textures declared by this group.
    pub declared_count: u32,
    /// Optional lightmap texture name.
    pub lightmap: Option<String>,
    /// Texture names in this group.
    pub textures: Vec<String>,
}

/// Axis-aligned bounding box stored as `[max_x, min_x, max_y, min_y, max_z, min_z]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Ms3BoundingBox {
    /// Minimum X, Y and Z coordinates.
    pub min: [f32; 3],
    /// Maximum X, Y and Z coordinates.
    pub max: [f32; 3],
}

/// One decoded vertex (positions/normals remain in raw D3D9 coordinates until IR conversion).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ms3Vertex {
    /// Vertex position in D3D9 coordinates.
    pub position: [f32; 3],
    /// Optional vertex normal in D3D9 coordinates.
    pub normal: Option<[f32; 3]>,
    /// Optional vertex color in RGBA byte order.
    pub color_rgba: Option<[u8; 4]>,
    /// Primary texture coordinates.
    pub uv: [f32; 2],
    /// Optional lightmap texture coordinates.
    pub lightmap_uv: Option<[f32; 2]>,
}

/// 40-byte draw-call subset record.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Ms3Subset {
    /// Texture slot index for this subset.
    pub texture_index: u16,
    /// Number of faces in the subset.
    pub num_faces: u16,
    /// Starting face index.
    pub start_face: u32,
    /// Number of vertices in the subset.
    pub num_verts: u32,
    /// Starting vertex index.
    pub start_vert: u32,
    /// Bounding box stored for this subset.
    pub bbox: Ms3BoundingBox,
}

/// One geometry chunk inside an `.MS3` file.
#[derive(Debug, Clone)]
pub struct Ms3Chunk {
    /// Stored chunk type.
    pub chunk_type: u16,
    /// Number of source positions.
    pub position_count: u32,
    /// Number of vertices.
    pub vertex_count: u32,
    /// Number of triangles.
    pub triangle_count: u32,
    /// Number of source normals.
    pub normal_count: u32,
    /// Stored bounding center in source coordinates.
    pub bounding_center: [f32; 3],
    /// Raw word at offset `0x1E`; its meaning is not established.
    pub reserved_0x1e: u32,
    /// Decoded vertices.
    pub vertices: Vec<Ms3Vertex>,
    /// Triangle vertex indices in source winding order.
    pub triangles: Vec<[u16; 3]>,
    /// Draw-call subsets.
    pub subsets: Vec<Ms3Subset>,
    /// Optional bounding box stored for an empty chunk.
    pub empty_bbox: Option<Ms3BoundingBox>,
}

/// Parsed `.MS3` static mesh file.
#[derive(Debug, Clone)]
pub struct Ms3File {
    /// Parsed MS3 header.
    pub header: Ms3Header,
    /// Vertex layout selected from the header flags.
    pub vertex_format: Ms3VertexFormat,
    /// Parsed texture groups.
    pub texture_groups: Vec<Ms3TextureGroup>,
    /// Parsed geometry chunks.
    pub chunks: Vec<Ms3Chunk>,
    /// Whether the file is an empty mesh placeholder.
    pub is_empty_placeholder: bool,
}

impl Ms3File {
    /// Returns the primary diffuse texture list (first texture group, if present).
    pub fn primary_textures(&self) -> &[String] {
        self.texture_groups
            .first()
            .map(|g| g.textures.as_slice())
            .unwrap_or(&[])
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

    fn take(&mut self, n: usize) -> Result<&'a [u8], Ms3Error> {
        let end = self.pos.checked_add(n).ok_or(Ms3Error::UnexpectedEof {
            offset: self.pos,
            need: n,
            len: self.data.len(),
        })?;
        if end > self.data.len() {
            return Err(Ms3Error::UnexpectedEof {
                offset: self.pos,
                need: n,
                len: self.data.len(),
            });
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u16(&mut self) -> Result<u16, Ms3Error> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, Ms3Error> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Result<i32, Ms3Error> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self) -> Result<f32, Ms3Error> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_bbox(&mut self) -> Result<Ms3BoundingBox, Ms3Error> {
        let max_x = self.read_f32()?;
        let min_x = self.read_f32()?;
        let max_y = self.read_f32()?;
        let min_y = self.read_f32()?;
        let max_z = self.read_f32()?;
        let min_z = self.read_f32()?;
        Ok(Ms3BoundingBox {
            min: [min_x, min_y, min_z],
            max: [max_x, max_y, max_z],
        })
    }
}

/// Parses an `.MS3` file using the expected magic from `profile.formats.ms3.magic`.
pub fn parse_ms3_with_profile(data: &[u8], profile: &VersionProfile) -> Result<Ms3File, Ms3Error> {
    parse_ms3_inner(data, profile.formats.ms3.magic)
}

/// Parses an `.MS3` file using the default magic (`2222`).
pub fn parse_ms3(data: &[u8]) -> Result<Ms3File, Ms3Error> {
    parse_ms3_inner(data, MS3_MAGIC)
}

fn parse_ms3_inner(data: &[u8], expected_magic: u32) -> Result<Ms3File, Ms3Error> {
    let mut cur = Cursor::new(data);

    let magic = cur.read_u32()?;
    if magic != expected_magic {
        return Err(Ms3Error::InvalidMagic {
            offset: 0,
            expected: expected_magic,
            found: magic,
        });
    }
    let render_flag_0x04 = cur.read_u32()?;
    let render_layer_0x08 = cur.read_i32()?;
    let has_lightmap = cur.read_u32()?;
    let texture_group_count = cur.read_u32()?;
    let mesh_count = cur.read_u32()?;
    let vflags_off = cur.pos;
    let vertex_flags = cur.read_u32()?;

    let vertex_format = Ms3VertexFormat::from_flags(vertex_flags, has_lightmap != 0).ok_or(
        Ms3Error::UnsupportedVertexFlags {
            offset: vflags_off,
            flags: vertex_flags,
        },
    )?;

    let header = Ms3Header {
        magic,
        render_flag_0x04,
        render_layer_0x08,
        has_lightmap,
        texture_group_count,
        mesh_count,
        vertex_flags,
    };

    // Texture slot table: `texture_group_count` groups.
    let mut texture_groups =
        Vec::with_capacity((texture_group_count as usize).min(cur.remaining() / 4));
    for _ in 0..texture_group_count {
        let declared_count = cur.read_u32()?;
        // Lightmap slot is stored before diffuse slots when has_lightmap != 0 AND vertex_flags != 0x1.
        let lightmap = if has_lightmap != 0 && vertex_flags != 0x1 {
            let raw = cur.take(MS3_TEXTURE_SLOT_SIZE)?;
            Some(decode_cp1252_cstr(raw))
        } else {
            None
        };
        let slot_count = if declared_count == 0 {
            1
        } else {
            declared_count as usize
        };
        let mut textures =
            Vec::with_capacity(slot_count.min(cur.remaining() / MS3_TEXTURE_SLOT_SIZE));
        for _ in 0..slot_count {
            let raw = cur.take(MS3_TEXTURE_SLOT_SIZE)?;
            textures.push(decode_cp1252_cstr(raw));
        }
        texture_groups.push(Ms3TextureGroup {
            declared_count,
            lightmap,
            textures,
        });
    }

    // `mesh_count == 0` still carries 1 geometry chunk in observed clients (e.g. aqdsF002/015).
    let chunk_count = mesh_count.max(1) as usize;
    let mut chunks = Vec::with_capacity(chunk_count.min(cur.remaining() / 34));
    let mut is_empty_placeholder = false;
    let last_texture_group_declared_zero = texture_groups
        .last()
        .is_some_and(|group| group.declared_count == 0);

    for _ in 0..chunk_count {
        let chunk_type = cur.read_u16()?;
        if chunk_type != 0 {
            return Err(Ms3Error::UnsupportedChunkType {
                offset: cur.pos - 2,
                value: chunk_type,
            });
        }
        let position_count = cur.read_u32()?;
        let vertex_count = cur.read_u32()?;
        let triangle_count = cur.read_u32()?;
        let normal_count = cur.read_u32()?;
        let bounding_center = [cur.read_f32()?, cur.read_f32()?, cur.read_f32()?];
        let reserved_0x1e = cur.read_u32()?;

        let mut vertices = Vec::with_capacity((vertex_count as usize).min(cur.remaining() / 24));
        match vertex_format {
            Ms3VertexFormat::PosNormalUv
            | Ms3VertexFormat::PosNormalUvLightmap
            | Ms3VertexFormat::PosNormalColorUv => {
                let mut pos_nrm =
                    Vec::with_capacity((vertex_count as usize).min(cur.remaining() / 24));
                for _ in 0..vertex_count {
                    let px = cur.read_f32()?;
                    let py = cur.read_f32()?;
                    let pz = cur.read_f32()?;
                    let nx = cur.read_f32()?;
                    let ny = cur.read_f32()?;
                    let nz = cur.read_f32()?;
                    pos_nrm.push(([px, py, pz], [nx, ny, nz]));
                }
                let has_lm = matches!(vertex_format, Ms3VertexFormat::PosNormalUvLightmap);
                let has_color = matches!(vertex_format, Ms3VertexFormat::PosNormalColorUv);
                for (position, normal) in pos_nrm {
                    let u = cur.read_f32()?;
                    let v = cur.read_f32()?;
                    let lightmap_uv = if has_lm {
                        Some([cur.read_f32()?, cur.read_f32()?])
                    } else {
                        None
                    };
                    let color_rgba = if has_color {
                        // D3DCOLOR is BGRA in little-endian memory.
                        let b = cur.take(4)?;
                        Some([b[2], b[1], b[0], b[3]])
                    } else {
                        None
                    };
                    vertices.push(Ms3Vertex {
                        position,
                        normal: Some(normal),
                        color_rgba,
                        uv: [u, v],
                        lightmap_uv,
                    });
                }
            }
            Ms3VertexFormat::PosUv
            | Ms3VertexFormat::PosUvLightmap
            | Ms3VertexFormat::PosColorUv
            | Ms3VertexFormat::PosColorUvLightmap => {
                let mut positions =
                    Vec::with_capacity((position_count as usize).min(cur.remaining() / 12));
                for _ in 0..position_count {
                    positions.push([cur.read_f32()?, cur.read_f32()?, cur.read_f32()?]);
                }
                let has_color = matches!(
                    vertex_format,
                    Ms3VertexFormat::PosColorUv | Ms3VertexFormat::PosColorUvLightmap
                );
                let has_lm = matches!(
                    vertex_format,
                    Ms3VertexFormat::PosUvLightmap | Ms3VertexFormat::PosColorUvLightmap
                );
                for _ in 0..vertex_count {
                    let idx_off = cur.pos;
                    let pos_idx = cur.read_u32()?;
                    let position =
                        *positions
                            .get(pos_idx as usize)
                            .ok_or(Ms3Error::InvalidPositionIndex {
                                offset: idx_off,
                                index: pos_idx,
                                limit: positions.len(),
                            })?;
                    let u = cur.read_f32()?;
                    let v = cur.read_f32()?;
                    let lightmap_uv = if has_lm {
                        Some([cur.read_f32()?, cur.read_f32()?])
                    } else {
                        None
                    };
                    let color_rgba = if has_color {
                        // D3DCOLOR is BGRA in little-endian memory; the client reads it after the UVs.
                        let b = cur.take(4)?;
                        Some([b[2], b[1], b[0], b[3]])
                    } else {
                        None
                    };
                    vertices.push(Ms3Vertex {
                        position,
                        normal: None,
                        color_rgba,
                        uv: [u, v],
                        lightmap_uv,
                    });
                }
            }
        }

        // Triangle indices (`triangle_count * 3 x u16`).
        let mut triangles = Vec::with_capacity((triangle_count as usize).min(cur.remaining() / 6));
        for _ in 0..triangle_count {
            let tri_off = cur.pos;
            let i0 = cur.read_u16()?;
            let i1 = cur.read_u16()?;
            let i2 = cur.read_u16()?;
            if vertex_count > 0 {
                for idx in [i0, i1, i2] {
                    if (idx as usize) >= vertices.len() {
                        return Err(Ms3Error::InvalidVertexIndex {
                            offset: tri_off,
                            index: idx,
                            limit: vertices.len(),
                        });
                    }
                }
            }
            triangles.push([i0, i1, i2]);
        }

        // The client reads a 24-byte AABB instead of a subset count when the chunk
        // is a placeholder: normal_count == -1 or the last texture group declares 0.
        if normal_count == u32::MAX || last_texture_group_declared_zero {
            let bbox = cur.read_bbox()?;
            is_empty_placeholder = true;
            chunks.push(Ms3Chunk {
                chunk_type,
                position_count,
                vertex_count,
                triangle_count,
                normal_count,
                bounding_center,
                reserved_0x1e,
                vertices,
                triangles: Vec::new(),
                subsets: Vec::new(),
                empty_bbox: Some(bbox),
            });
            continue;
        }

        let subset_count = cur.read_u16()? as usize;
        let mut subsets = Vec::with_capacity(subset_count.min(cur.remaining() / 20));
        for _ in 0..subset_count {
            let texture_index = cur.read_u16()?;
            let num_faces = cur.read_u16()?;
            let start_face = cur.read_u32()?;
            let num_verts = cur.read_u32()?;
            let start_vert = cur.read_u32()?;
            let bbox = cur.read_bbox()?;
            subsets.push(Ms3Subset {
                texture_index,
                num_faces,
                start_face,
                num_verts,
                start_vert,
                bbox,
            });
        }

        chunks.push(Ms3Chunk {
            chunk_type,
            position_count,
            vertex_count,
            triangle_count,
            normal_count,
            bounding_center,
            reserved_0x1e,
            vertices,
            triangles,
            subsets,
            empty_bbox: None,
        });
    }

    if cur.remaining() != 0 {
        return Err(Ms3Error::TrailingBytes {
            offset: cur.pos,
            remaining: cur.remaining(),
        });
    }

    Ok(Ms3File {
        header,
        vertex_format,
        texture_groups,
        chunks,
        is_empty_placeholder,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_slot(buf: &mut Vec<u8>, name: &str) {
        let mut slot = [0u8; MS3_TEXTURE_SLOT_SIZE];
        let bytes = name.as_bytes();
        let n = bytes.len().min(MS3_TEXTURE_SLOT_SIZE - 1);
        slot[..n].copy_from_slice(&bytes[..n]);
        buf.extend_from_slice(&slot);
    }

    fn build_synthetic_ms3(vertex_flags: u32, has_lightmap: u32, chunks: u32) -> Vec<u8> {
        let mut b = Vec::new();
        for w in [
            MS3_MAGIC,
            0,
            0,
            has_lightmap,
            1, // texture_group_count
            chunks,
            vertex_flags,
            1, // declared_count
        ] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        if has_lightmap != 0 && vertex_flags != 0x1 {
            push_slot(&mut b, "sample_lm.tga");
        }
        push_slot(&mut b, "sample_diff.dds");

        for _ in 0..chunks {
            b.extend_from_slice(&0u16.to_le_bytes()); // pad
            for w in [3u32, 3, 1, 0, 0, 0, 0, 0] {
                b.extend_from_slice(&w.to_le_bytes());
            }
            if vertex_flags == 0x1 || vertex_flags == 0x1_0001 {
                for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
                    for f in p {
                        b.extend_from_slice(&f.to_le_bytes());
                    }
                    for f in [0.0f32, 0.0, 1.0] {
                        b.extend_from_slice(&f.to_le_bytes());
                    }
                }
                for uv in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
                    b.extend_from_slice(&uv[0].to_le_bytes());
                    b.extend_from_slice(&uv[1].to_le_bytes());
                    if has_lightmap != 0 {
                        b.extend_from_slice(&0.5f32.to_le_bytes());
                        b.extend_from_slice(&0.5f32.to_le_bytes());
                    }
                    if vertex_flags == 0x1_0001 {
                        b.extend_from_slice(&[0x11, 0x22, 0x33, 0xFF]);
                    }
                }
            } else {
                for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
                    for f in p {
                        b.extend_from_slice(&f.to_le_bytes());
                    }
                }
                for (i, uv) in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]].iter().enumerate() {
                    b.extend_from_slice(&(i as u32).to_le_bytes());
                    b.extend_from_slice(&uv[0].to_le_bytes());
                    b.extend_from_slice(&uv[1].to_le_bytes());
                    if has_lightmap != 0 {
                        b.extend_from_slice(&0.25f32.to_le_bytes());
                        b.extend_from_slice(&0.75f32.to_le_bytes());
                    }
                    if vertex_flags == 0x1_0000 {
                        // BGRA = (0x11, 0x22, 0x33, 0xFF) -> RGBA = (0x33, 0x22, 0x11, 0xFF)
                        b.extend_from_slice(&[0x11, 0x22, 0x33, 0xFF]);
                    }
                }
            }
            for idx in [0u16, 1, 2] {
                b.extend_from_slice(&idx.to_le_bytes());
            }
            b.extend_from_slice(&1u16.to_le_bytes()); // subset_count
            b.extend_from_slice(&0u16.to_le_bytes()); // texture_index
            b.extend_from_slice(&1u16.to_le_bytes()); // num_faces
            b.extend_from_slice(&0u32.to_le_bytes()); // start_face
            b.extend_from_slice(&3u32.to_le_bytes()); // num_verts
            b.extend_from_slice(&0u32.to_le_bytes()); // start_vert
            for f in [1.0f32, 0.0, 1.0, 0.0, 0.0, 0.0] {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn parses_all_six_vertex_formats_and_multi_chunk() {
        let cases = [
            (0x0, 0, 1, Ms3VertexFormat::PosUv),
            (0x0, 1, 1, Ms3VertexFormat::PosUvLightmap),
            (0x1_0000, 0, 2, Ms3VertexFormat::PosColorUv),
            (0x1_0000, 1, 1, Ms3VertexFormat::PosColorUvLightmap),
            (0x1, 0, 1, Ms3VertexFormat::PosNormalUv),
            (0x1, 1, 1, Ms3VertexFormat::PosNormalUvLightmap),
            (0x1_0001, 0, 1, Ms3VertexFormat::PosNormalColorUv),
        ];
        for (flags, lm, chunks, expected_fmt) in cases {
            let raw = build_synthetic_ms3(flags, lm, chunks);
            let parsed = parse_ms3(&raw).expect("valid synthetic MS3");
            assert_eq!(parsed.vertex_format, expected_fmt);
            assert_eq!(parsed.chunks.len(), chunks as usize);
            assert_eq!(parsed.primary_textures(), &["sample_diff.dds"]);
            if flags == 0x1_0000 || flags == 0x1_0001 {
                assert_eq!(
                    parsed.chunks[0].vertices[0].color_rgba,
                    Some([0x33, 0x22, 0x11, 0xFF])
                );
            }
            if flags == 0x1 || flags == 0x1_0001 {
                assert_eq!(parsed.chunks[0].vertices[0].normal, Some([0.0, 0.0, 1.0]));
            }
        }
    }

    #[test]
    fn reports_typed_errors_with_offsets() {
        let mut raw = build_synthetic_ms3(0x0, 0, 1);
        raw[0] = 0xFF;
        assert!(matches!(
            parse_ms3(&raw),
            Err(Ms3Error::InvalidMagic { offset: 0, .. })
        ));

        let truncated = &build_synthetic_ms3(0x0, 0, 1)[..20];
        assert!(matches!(
            parse_ms3(truncated),
            Err(Ms3Error::UnexpectedEof { .. })
        ));

        let mut trailing = build_synthetic_ms3(0x0, 0, 1);
        trailing.extend_from_slice(&[0u8; 4]);
        assert!(matches!(
            parse_ms3(&trailing),
            Err(Ms3Error::TrailingBytes { remaining: 4, .. })
        ));
    }
}
