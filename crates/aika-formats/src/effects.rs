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

#[derive(Debug, Clone, Serialize)]
pub struct ParticleEffectRecord {
    pub id: usize,
    pub texture_id: u32,
    pub mesh_id: u32,
    pub blend_mode: u32,
    pub emit_rate_or_count: u32,
    pub lifetime_or_fps: f32,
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
        out.push(ParticleEffectRecord {
            id,
            texture_id: read_u32_le(rec, 0x00),
            mesh_id: read_u32_le(rec, 0x04),
            blend_mode: read_u32_le(rec, 0x08),
            emit_rate_or_count: read_u32_le(rec, 0x0C),
            lifetime_or_fps: read_f32_le(rec, 0x10),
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
    }
}
