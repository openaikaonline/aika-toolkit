//! Clean-room parsers for Aika Online visual effect tables (`Effect/*.bin`).
//!
//! All 20 `Effect/*.bin` files are stored unencrypted (raw binary).

use crate::table::decode_cp1252_cstr;
use serde::Serialize;
use thiserror::Error;

pub const EFFECT_MESH_LIST_RECORD: usize = 100;
pub const EFFECT_TEX_LIST_RECORD: usize = 260;
pub const MESH_EFFECT_RECORD: usize = 624;
pub const BILL_EFFECT_RECORD: usize = 352;
pub const DECAL_EFFECT_RECORD: usize = 224;
pub const TAIL_EFFECT_RECORD: usize = 466;
pub const PART_EFFECT_RECORD: usize = 6_820;
pub const PART_EFFECT_HEADER_BYTES: usize = 100;
pub const PART_EFFECT_CURVE_BLOCKS: usize = 14;
pub const PART_EFFECT_TRACKS: usize = 15;
pub const PART_EFFECT_KEYS: usize = 8;
pub const SKILL_EFFECT_RECORD: usize = 88;

#[derive(Debug, Error)]
pub enum EffectError {
    #[error(
        "invalid size for {table}: {actual} bytes is not a multiple of record size {record_size}"
    )]
    InvalidRecordMultiple {
        table: &'static str,
        actual: usize,
        record_size: usize,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectPathEntry {
    pub id: usize,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeshEffectRecord {
    pub id: usize,
    pub mesh_id: u32,
    pub texture_id: u32,
    pub unk_0x08: u32,
    pub unk_0x0c: u32,
    pub blend_mode: u32,
    pub unk_0x14: u32,
    pub unk_0x18: u32,
    pub unk_0x1c: u32,
    pub unk_0x20: u32,
    pub unk_0x24: u32,
    pub unk_0x28: u32,
    pub duration_fps: f32,
    pub uv_scroll_u: f32,
    pub uv_scroll_v: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct BillEffectRecord {
    pub id: usize,
    pub texture_id: u32,
    pub unk_0x04: u32,
    pub blend_mode: u32,
    pub unk_0x0c: u32,
    pub unk_0x10: u32,
    pub unk_0x14: u32,
    pub unk_0x18: u32,
    pub duration_fps: f32,
    pub unk_0x20: u32,
    pub size_xyz: [i32; 3],
}

/// One evaluated keyframe across the 14 curve channels of a `PartEffect.bin` track.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParticleKeyframe {
    /// Normalized lifetime timestamp in `[0.0, 1.0]` (block 0, `0x0064`) `[CONFIRMED]`.
    pub time: f32,
    /// `D3DCOLOR` ARGB tint/alpha (block 1, `0x0244`) `[CONFIRMED]`.
    pub color_argb: u32,
    /// Position / velocity offset `[x, y, z]` (blocks 2..4, `0x0424..0x09C4`) `[HYPOTHESIS]`.
    pub pos_xyz: [f32; 3],
    /// Particle width/height scale `[sx, sy]` (blocks 5..6, `0x09C4..0x0D84`) `[CONFIRMED]`.
    pub size_xy: [f32; 2],
    /// Z scale or rotation channel (block 7, `0x0D84`) `[HYPOTHESIS]`.
    pub size_z_or_rot: f32,
    /// Spin / rotation `[rx, ry]` (blocks 8..9, `0x0F64..0x1324`) `[HYPOTHESIS]`.
    pub rot_xy: [f32; 2],
    /// UV / secondary parameters (blocks 10..12, `0x1324..0x18C4`) `[HYPOTHESIS]`.
    pub uv_or_param_xyz: [f32; 3],
    /// Weight / alpha multiplier (block 13, `0x18C4`) `[HYPOTHESIS]`.
    pub weight: f32,
}

/// One active sub-emitter track (`0..15`) inside a `6,820`-byte `PartEffect.bin` record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParticleTrack {
    pub track_index: u8,
    pub keyframes: Vec<ParticleKeyframe>,
}

/// Parsed `6,820`-byte `PartEffect.bin` record (`100` B header + `14 x 480` B keyframe curve blocks).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParticleEffectRecord {
    pub id: usize,
    /// Mesh ID into `EffectMeshList.bin` (`< 0` = billboard particle, e.g. `-1`) `[CONFIRMED]`.
    pub mesh_id: i32,
    /// Texture ID into `EffectTextureList.bin` `[CONFIRMED]`.
    pub texture_id: u32,
    /// Sub-texture frame count or emitter shape (`1` in 97.2% of records) `[HYPOTHESIS]`.
    pub sub_tex_or_shape: u32,
    /// Packed emitter flags / blend word at `0x14` `[HYPOTHESIS]`.
    pub blend_flags_0x14: u32,
    /// Emitter geometry/angle/velocity parameters (`0x20..0x40`, `8 x f32`) `[HYPOTHESIS]`.
    pub emitter_params: [f32; 8],
    /// Active keyframe count per track (`0x4C`, `3..=8` observed) `[CONFIRMED]`.
    pub keyframe_count: u32,
    /// Active sub-emitter track count (`0x50`, `1..=15` observed) `[CONFIRMED]`.
    pub track_count: u32,
    /// Camera visibility cull distance in world units (`f32` at `0x54`) `[CONFIRMED]`.
    pub cull_distance: f32,
    /// Trailing float parameter at `0x58` `[UNKNOWN]`.
    pub unk_0x58: f32,
    /// Trailing float parameter at `0x5C` `[UNKNOWN]`.
    pub unk_0x5c: f32,
    /// Trailing float parameter at `0x60` `[UNKNOWN]`.
    pub unk_0x60: f32,
    /// Active keyframe tracks decoded from the `14 x 480 B` curve blocks (`0x0064..0x1AA4`).
    pub tracks: Vec<ParticleTrack>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillEffectRecord {
    pub id: usize,
    pub effect_ids: [u16; 8],
    pub raw_u32_head: [u32; 4],
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    if off + 4 <= b.len() {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    } else {
        0
    }
}

fn read_i32_le(b: &[u8], off: usize) -> i32 {
    read_u32_le(b, off) as i32
}

fn read_f32_le(b: &[u8], off: usize) -> f32 {
    let v = f32::from_bits(read_u32_le(b, off));
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

pub fn parse_effect_mesh_list(data: &[u8]) -> Result<Vec<EffectPathEntry>, EffectError> {
    if !data.len().is_multiple_of(EFFECT_MESH_LIST_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "EffectMeshList.bin",
            actual: data.len(),
            record_size: EFFECT_MESH_LIST_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data
        .as_chunks::<EFFECT_MESH_LIST_RECORD>()
        .0
        .iter()
        .enumerate()
    {
        let path = decode_cp1252_cstr(&rec[4..100]);
        if !path.is_empty() {
            out.push(EffectPathEntry { id, path });
        }
    }
    Ok(out)
}

pub fn parse_effect_texture_list(
    data: &[u8],
    table: &'static str,
) -> Result<Vec<EffectPathEntry>, EffectError> {
    if !data.len().is_multiple_of(EFFECT_TEX_LIST_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table,
            actual: data.len(),
            record_size: EFFECT_TEX_LIST_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data
        .as_chunks::<EFFECT_TEX_LIST_RECORD>()
        .0
        .iter()
        .enumerate()
    {
        let path = decode_cp1252_cstr(rec);
        if !path.is_empty() {
            out.push(EffectPathEntry { id, path });
        }
    }
    Ok(out)
}

pub fn parse_mesh_effects(data: &[u8]) -> Result<Vec<MeshEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(MESH_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "MeshEffects.bin",
            actual: data.len(),
            record_size: MESH_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data.as_chunks::<MESH_EFFECT_RECORD>().0.iter().enumerate() {
        if !rec.iter().any(|&b| b != 0) {
            continue;
        }
        out.push(MeshEffectRecord {
            id,
            mesh_id: read_u32_le(rec, 0x00),
            texture_id: read_u32_le(rec, 0x04),
            unk_0x08: read_u32_le(rec, 0x08),
            unk_0x0c: read_u32_le(rec, 0x0C),
            blend_mode: read_u32_le(rec, 0x10),
            unk_0x14: read_u32_le(rec, 0x14),
            unk_0x18: read_u32_le(rec, 0x18),
            unk_0x1c: read_u32_le(rec, 0x1C),
            unk_0x20: read_u32_le(rec, 0x20),
            unk_0x24: read_u32_le(rec, 0x24),
            unk_0x28: read_u32_le(rec, 0x28),
            duration_fps: read_f32_le(rec, 0x2C),
            uv_scroll_u: read_f32_le(rec, 0x30),
            uv_scroll_v: read_f32_le(rec, 0x34),
        });
    }
    Ok(out)
}

pub fn parse_bill_effects(data: &[u8]) -> Result<Vec<BillEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(BILL_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "BillEffect.bin",
            actual: data.len(),
            record_size: BILL_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data.as_chunks::<BILL_EFFECT_RECORD>().0.iter().enumerate() {
        if !rec.iter().any(|&b| b != 0) {
            continue;
        }
        out.push(BillEffectRecord {
            id,
            texture_id: read_u32_le(rec, 0x00),
            unk_0x04: read_u32_le(rec, 0x04),
            blend_mode: read_u32_le(rec, 0x08),
            unk_0x0c: read_u32_le(rec, 0x0C),
            unk_0x10: read_u32_le(rec, 0x10),
            unk_0x14: read_u32_le(rec, 0x14),
            unk_0x18: read_u32_le(rec, 0x18),
            duration_fps: read_f32_le(rec, 0x1C),
            unk_0x20: read_u32_le(rec, 0x20),
            size_xyz: [
                read_i32_le(rec, 0x24),
                read_i32_le(rec, 0x28),
                read_i32_le(rec, 0x2C),
            ],
        });
    }
    Ok(out)
}

pub fn parse_part_effects(data: &[u8]) -> Result<Vec<ParticleEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(PART_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "PartEffect.bin",
            actual: data.len(),
            record_size: PART_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data.as_chunks::<PART_EFFECT_RECORD>().0.iter().enumerate() {
        if !rec.iter().any(|&b| b != 0) {
            continue;
        }
        let mut emitter_params = [0.0f32; 8];
        for (i, slot) in emitter_params.iter_mut().enumerate() {
            *slot = read_f32_le(rec, 0x20 + i * 4);
        }

        // Decode 14 x 480 B curve blocks (0x0064..0x1AA4): each block is [15 tracks][8 keys] x 4 B.
        let mut tracks = Vec::new();
        for t in 0..PART_EFFECT_TRACKS {
            let mut keyframes = Vec::new();
            for k in 0..PART_EFFECT_KEYS {
                let cell = t * (PART_EFFECT_KEYS * 4) + k * 4;
                let b = |blk: usize| PART_EFFECT_HEADER_BYTES + blk * 480 + cell;
                let time = read_f32_le(rec, b(0));
                let color_argb = read_u32_le(rec, b(1));
                let pos_xyz = [
                    read_f32_le(rec, b(2)),
                    read_f32_le(rec, b(3)),
                    read_f32_le(rec, b(4)),
                ];
                let size_xy = [read_f32_le(rec, b(5)), read_f32_le(rec, b(6))];
                let size_z_or_rot = read_f32_le(rec, b(7));
                let rot_xy = [read_f32_le(rec, b(8)), read_f32_le(rec, b(9))];
                let uv_or_param_xyz = [
                    read_f32_le(rec, b(10)),
                    read_f32_le(rec, b(11)),
                    read_f32_le(rec, b(12)),
                ];
                let weight = read_f32_le(rec, b(13));
                let active = time != 0.0
                    || color_argb != 0
                    || size_xy[0] != 0.0
                    || size_xy[1] != 0.0
                    || pos_xyz.iter().any(|&v| v != 0.0);
                if active {
                    keyframes.push(ParticleKeyframe {
                        time,
                        color_argb,
                        pos_xyz,
                        size_xy,
                        size_z_or_rot,
                        rot_xy,
                        uv_or_param_xyz,
                        weight,
                    });
                }
            }
            if !keyframes.is_empty() {
                tracks.push(ParticleTrack {
                    track_index: t as u8,
                    keyframes,
                });
            }
        }

        out.push(ParticleEffectRecord {
            id,
            mesh_id: read_i32_le(rec, 0x00),
            texture_id: read_u32_le(rec, 0x04),
            sub_tex_or_shape: read_u32_le(rec, 0x08),
            blend_flags_0x14: read_u32_le(rec, 0x14),
            emitter_params,
            keyframe_count: read_u32_le(rec, 0x4C),
            track_count: read_u32_le(rec, 0x50),
            cull_distance: read_f32_le(rec, 0x54),
            unk_0x58: read_f32_le(rec, 0x58),
            unk_0x5c: read_f32_le(rec, 0x5C),
            unk_0x60: read_f32_le(rec, 0x60),
            tracks,
        });
    }
    Ok(out)
}

pub fn parse_skill_effects(data: &[u8]) -> Result<Vec<SkillEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(SKILL_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "SkillEffect.bin",
            actual: data.len(),
            record_size: SKILL_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data.as_chunks::<SKILL_EFFECT_RECORD>().0.iter().enumerate() {
        if !rec.iter().any(|&b| b != 0) {
            continue;
        }
        let mut effect_ids = [0u16; 8];
        for (k, slot) in effect_ids.iter_mut().enumerate() {
            let off = 0x10 + k * 2;
            *slot = u16::from_le_bytes([rec[off], rec[off + 1]]);
        }
        out.push(SkillEffectRecord {
            id,
            effect_ids,
            raw_u32_head: [
                read_u32_le(rec, 0x00),
                read_u32_le(rec, 0x04),
                read_u32_le(rec, 0x08),
                read_u32_le(rec, 0x0C),
            ],
        });
    }
    Ok(out)
}

/// Validates a fixed-stride effect table (`DecalEffect.bin`, `TailEffect.bin`, etc.) and returns
/// `(total_slots, non_zero_records)`.
pub fn count_fixed_records(
    data: &[u8],
    table: &'static str,
    record_size: usize,
) -> Result<(usize, usize), EffectError> {
    if record_size == 0 || !data.len().is_multiple_of(record_size) {
        return Err(EffectError::InvalidRecordMultiple {
            table,
            actual: data.len(),
            record_size,
        });
    }
    let total = data.len() / record_size;
    let non_zero = data
        .chunks_exact(record_size)
        .filter(|r| r.iter().any(|&b| b != 0))
        .count();
    Ok((total, non_zero))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_effect_tables() {
        let mut ml = vec![0u8; EFFECT_MESH_LIST_RECORD * 2];
        ml[104..116].copy_from_slice(b"test_fx.MS3\0");
        let parsed_ml = parse_effect_mesh_list(&ml).expect("ml");
        assert_eq!(parsed_ml.len(), 1);
        assert_eq!(parsed_ml[0].id, 1);
        assert_eq!(parsed_ml[0].path, "test_fx.MS3");

        let mut me = vec![0u8; MESH_EFFECT_RECORD * 2];
        me[MESH_EFFECT_RECORD..MESH_EFFECT_RECORD + 4].copy_from_slice(&1u32.to_le_bytes());
        me[MESH_EFFECT_RECORD + 4..MESH_EFFECT_RECORD + 8].copy_from_slice(&2u32.to_le_bytes());
        me[MESH_EFFECT_RECORD + 0x2C..MESH_EFFECT_RECORD + 0x30]
            .copy_from_slice(&60.0f32.to_le_bytes());
        let parsed_me = parse_mesh_effects(&me).expect("me");
        assert_eq!(parsed_me.len(), 1);
        assert_eq!(parsed_me[0].mesh_id, 1);
        assert_eq!(parsed_me[0].duration_fps, 60.0);

        let mut be = vec![0u8; BILL_EFFECT_RECORD];
        be[0..4].copy_from_slice(&9u32.to_le_bytes());
        let parsed_be = parse_bill_effects(&be).expect("be");
        assert_eq!(parsed_be.len(), 1);
        assert_eq!(parsed_be[0].texture_id, 9);

        // Synthetic 6,820-byte PartEffect record: 100 B header + 14 x 480 B curve blocks.
        let mut pe = vec![0u8; PART_EFFECT_RECORD];
        pe[0x00..0x04].copy_from_slice(&(-1i32).to_le_bytes());
        pe[0x04..0x08].copy_from_slice(&40u32.to_le_bytes());
        pe[0x4C..0x50].copy_from_slice(&5u32.to_le_bytes());
        pe[0x50..0x54].copy_from_slice(&2u32.to_le_bytes());
        pe[0x54..0x58].copy_from_slice(&50.0f32.to_le_bytes());
        pe[0x58..0x5C].copy_from_slice(&0.0f32.to_le_bytes());
        pe[0x5C..0x60].copy_from_slice(&0.0f32.to_le_bytes());
        pe[0x60..0x64].copy_from_slice(&1.0f32.to_le_bytes());
        // Track 0, key 1: time=0.25 (block 0), color=0xFFFFFFFF (block 1), size_x=1.5 (block 5)
        pe[100 + 4..100 + 8].copy_from_slice(&0.25f32.to_le_bytes());
        pe[100 + 480 + 4..100 + 480 + 8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        pe[100 + 5 * 480 + 4..100 + 5 * 480 + 8].copy_from_slice(&1.5f32.to_le_bytes());
        let parsed_pe = parse_part_effects(&pe).expect("pe");
        assert_eq!(parsed_pe.len(), 1);
        assert_eq!(parsed_pe[0].mesh_id, -1);
        assert_eq!(parsed_pe[0].texture_id, 40);
        assert_eq!(
            (parsed_pe[0].keyframe_count, parsed_pe[0].track_count),
            (5, 2)
        );
        assert!((parsed_pe[0].cull_distance - 50.0).abs() < 1e-6);
        assert!((parsed_pe[0].unk_0x60 - 1.0).abs() < 1e-6);
        assert_eq!(parsed_pe[0].tracks.len(), 1);
        assert_eq!(parsed_pe[0].tracks[0].keyframes.len(), 1);
        assert!((parsed_pe[0].tracks[0].keyframes[0].time - 0.25).abs() < 1e-6);
        assert_eq!(parsed_pe[0].tracks[0].keyframes[0].color_argb, 0xFFFF_FFFF);
        assert!((parsed_pe[0].tracks[0].keyframes[0].size_xy[0] - 1.5).abs() < 1e-6);
    }
}
