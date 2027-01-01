//! Clean-room parsers for Aika Online visual effect tables (`Effect/*.bin`).
//!
//! All 20 `Effect/*.bin` files are stored unencrypted (raw binary).

use crate::table::decode_cp1252_cstr;
use serde::Serialize;
use thiserror::Error;

pub const EFFECT_MESH_LIST_RECORD: usize = 100;
pub const EFFECT_TEX_LIST_RECORD: usize = 260;
pub const MESH_EFFECT_RECORD: usize = 624;
pub const MESH_EFFECT_KEYS: usize = 10;
pub const BILL_EFFECT_RECORD: usize = 352;
pub const BILL_EFFECT_KEYS: usize = 8;
pub const DECAL_EFFECT_RECORD: usize = 256;
pub const DECAL_EFFECT_KEYS: usize = 8;
pub const TAIL_EFFECT_RECORD: usize = 932;
pub const TAIL_EFFECT_KEYS: usize = 12;
pub const PART_EFFECT_RECORD: usize = 6_820;
pub const PART_EFFECT_HEADER_BYTES: usize = 100;
pub const PART_EFFECT_CURVE_BLOCKS: usize = 14;
pub const PART_EFFECT_TRACKS: usize = 15;
pub const PART_EFFECT_KEYS: usize = 8;
pub const CONTAIN_EFFECT_RECORD: usize = 516;
pub const SKIN_EFFECT_RECORD: usize = 4_852;
pub const SKIN_EFFECT_ROWS: usize = 50;
pub const SKILL_EFFECT_RECORD: usize = 88;
pub const MOB_EFFECT_RECORD: usize = 52;

/// Errors encountered while parsing effect tables.
#[derive(Debug, Error)]
pub enum EffectError {
    /// Error message: `ContainEffect.bin at offset {offset}: child count {count} exceeds 16`.
    #[error("ContainEffect.bin at offset {offset}: child count {count} exceeds 16")]
    InvalidChildCount {
        /// Byte offset associated with the error.
        offset: usize,
        /// Count found in the input.
        count: u8,
    },
    /// Error message: `invalid size for {table}: {actual} bytes is not a multiple of record size {record_size}`.
    #[error(
        "invalid size for {table}: {actual} bytes is not a multiple of record size {record_size}"
    )]
    InvalidRecordMultiple {
        /// Name of the affected table.
        table: &'static str,
        /// Actual value encountered.
        actual: usize,
        /// Required record size in bytes.
        record_size: usize,
    },
}

/// One path entry from an effect asset list.
#[derive(Debug, Clone, Serialize)]
pub struct EffectPathEntry {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Path stored in the source effect list.
    pub path: String,
}

/// One keyframe across the 14 curve channels (`0x40..0x270`, 10 keys/block) of `MeshEffects.bin`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeshEffectKeyframe {
    /// Time value for this curve keyframe.
    pub time: f32,
    /// Packed ARGB color for this keyframe.
    pub color_argb: u32,
    /// Remaining floating-point curve values for this keyframe.
    pub channels: [f32; 12],
}

/// Parsed `624`-byte `MeshEffects.bin` record (`64` B header + `14 x 40` B curve blocks).
#[derive(Debug, Clone, Serialize)]
pub struct MeshEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Mesh identifier stored in the effect record.
    pub mesh_id: u32,
    /// Texture identifier stored in the effect record.
    pub texture_id: u32,
    /// Stored texture-count value; `sub_tex_or_type` is a historical name.
    pub sub_tex_or_type: u32,
    /// Raw field at byte offset `0x0c`; its full interpretation is unverified.
    pub flags_0x0c: [u8; 4],
    /// Stored direction selector; `blend_mode` is a historical name.
    pub use_direction: u32,
    /// Raw field at byte offset `0x14`; its full interpretation is unverified.
    pub timing_0x14: [u16; 2],
    /// Stored bone-rotation mode; `render_type` is a historical name.
    pub render_type: u32,
    /// Raw field at byte offset `0x1c`; its full interpretation is unverified.
    pub params_0x1c: [u16; 2],
    /// Raw field at byte offset `0x20`; its full interpretation is unverified.
    pub extra_flags_0x20: [u8; 4],
    /// Raw field at byte offset `0x24`; its full interpretation is unverified.
    pub anim_flags_0x24: [u8; 6],
    /// Stored visibility cull distance.
    pub cull_distance: f32,
    /// Number of active keyframes recorded in the header.
    pub keyframe_count: u32,
    /// Life time in milliseconds (`0` = forever, `0x34`).
    pub lifetime_ms: u32,
    /// Playback cycle time in milliseconds (`0x38`).
    pub cycle_ms: u32,
    /// Texture-frame cycle time in milliseconds (`0x3C`).
    pub texture_cycle_ms: u32,
    /// Decoded keyframes in source slot order.
    pub keyframes: Vec<MeshEffectKeyframe>,
}

/// One keyframe across the 9 curve channels (`0x30..0x150`, 8 keys/block) of `BillEffect.bin`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BillEffectKeyframe {
    /// Time value for this curve keyframe.
    pub time: f32,
    /// Packed ARGB color for this keyframe.
    pub color_argb: u32,
    /// Remaining floating-point curve values for this keyframe.
    pub channels: [f32; 7],
}

/// Parsed `352`-byte `BillEffect.bin` record (`48` B header + `9 x 32` B curve blocks + `16` B tail).
#[derive(Debug, Clone, Serialize)]
pub struct BillEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Texture identifier stored in the effect record.
    pub texture_id: u32,
    /// Stored sub-texture or type value; its interpretation is not established.
    pub sub_tex_or_type: u32,
    /// Raw field at byte offset `0x08`; its full interpretation is unverified.
    pub flags_0x08: [u8; 4],
    /// Stored blend mode.
    pub blend_mode: u32,
    /// Raw field at byte offset `0x10`; its full interpretation is unverified.
    pub timing_0x10: [u16; 2],
    /// Stored render type.
    pub render_type: u32,
    /// Raw field at byte offset `0x18`; its full interpretation is unverified.
    pub params_0x18: [u16; 2],
    /// Stored visibility cull distance.
    pub cull_distance: f32,
    /// Number of active keyframes recorded in the header.
    pub keyframe_count: u32,
    /// Life time in milliseconds (`0` = forever, `0x24`); the timer names are
    /// inferred from the identical `%u` parser sequence and data pattern.
    pub lifetime_ms: u32,
    /// Playback cycle time in milliseconds (`0x28`), inferred like `lifetime_ms`.
    pub cycle_ms: u32,
    /// Texture-frame cycle time in milliseconds (`0x2C`), inferred like `lifetime_ms`.
    pub texture_cycle_ms: u32,
    /// Decoded keyframes in source slot order.
    pub keyframes: Vec<BillEffectKeyframe>,
    /// Raw field at byte offset `0x150`; its full interpretation is unverified.
    pub tail_floats_0x150: [f32; 2],
    /// Raw field at byte offset `0x158`; its full interpretation is unverified.
    pub tail_flag_0x158: u16,
    /// Raw field at byte offset `0x15a`; its full interpretation is unverified.
    pub tail_bytes_0x15a: [u8; 4],
}

/// One keyframe across the 6 curve channels (`0x3C..0xFC`, 8 keys/block) of `DecalEffect.bin`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DecalEffectKeyframe {
    /// Time value for this curve keyframe.
    pub time: f32,
    /// Packed ARGB color for this keyframe.
    pub color_argb: u32,
    /// Remaining floating-point curve values for this keyframe.
    pub channels: [f32; 4],
}

/// Parsed `256`-byte `DecalEffect.bin` record (`60` B header + `6 x 32` B curve blocks + `4` B tail).
#[derive(Debug, Clone, Serialize)]
pub struct DecalEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Texture identifier stored in the effect record.
    pub texture_id: u32,
    /// Stored sub-texture or type value; its interpretation is not established.
    pub sub_tex_or_type: u32,
    /// Stored blend mode.
    pub blend_mode: u32,
    /// Raw field at byte offset `0x0c`; its full interpretation is unverified.
    pub scale_param_0x0c: f32,
    /// Raw field at byte offset `0x10`; its full interpretation is unverified.
    pub timing_0x10: [u16; 2],
    /// Stored render type.
    pub render_type: u32,
    /// Raw field at byte offset `0x18`; its full interpretation is unverified.
    pub params_0x18: [u16; 2],
    /// Stored visibility cull distance.
    pub cull_distance: f32,
    /// Raw field at byte offset `0x20`; its full interpretation is unverified.
    pub decal_params_0x20: [f32; 3],
    /// Number of active keyframes recorded in the header.
    pub keyframe_count: u32,
    /// Life time in milliseconds (`0` = forever, `0x30`); the timer names are
    /// inferred from the identical `%u` parser sequence and data pattern.
    pub lifetime_ms: u32,
    /// Playback cycle time in milliseconds (`0x34`), inferred like `lifetime_ms`.
    pub cycle_ms: u32,
    /// Texture-frame cycle time in milliseconds (`0x38`), inferred like `lifetime_ms`.
    pub texture_cycle_ms: u32,
    /// Decoded keyframes in source slot order.
    pub keyframes: Vec<DecalEffectKeyframe>,
    /// Raw field at byte offset `0xfc`; its full interpretation is unverified.
    pub tail_flags_0xfc: [u8; 3],
}

/// Parsed `932`-byte `TailEffect.bin` record (`44` B header + 12-keyframe ribbon curves).
#[derive(Debug, Clone, Serialize)]
pub struct TailEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Texture identifier stored in the effect record.
    pub texture_id: u32,
    /// Stored sub-texture or type value; its interpretation is not established.
    pub sub_tex_or_type: u32,
    /// Stored blend mode.
    pub blend_mode: u32,
    /// Raw field at byte offset `0x0c`; its full interpretation is unverified.
    pub param_0x0c: u16,
    /// Raw field at byte offset `0x0e`; its full interpretation is unverified.
    pub flags_0x0e: [u8; 2],
    /// Raw field at byte offset `0x10`; its full interpretation is unverified.
    pub timing_0x10: [u16; 2],
    /// Stored visibility cull distance.
    pub cull_distance: f32,
    /// Raw field at byte offset `0x18`; its full interpretation is unverified.
    pub flags_0x18: [u8; 2],
    /// Number of active keyframes recorded in the header.
    pub keyframe_count: u32,
    /// Life time in milliseconds (`0` = forever, `0x20`); the timer names are
    /// inferred from the identical `%u` parser sequence and data pattern.
    pub lifetime_ms: u32,
    /// Playback cycle time in milliseconds (`0x24`), inferred like `lifetime_ms`.
    pub cycle_ms: u32,
    /// Texture-frame cycle time in milliseconds (`0x28`), inferred like `lifetime_ms`.
    pub texture_cycle_ms: u32,
    /// Time values for the decoded ribbon keyframes.
    pub key_times: Vec<f32>,
    /// Packed ARGB colors for the decoded ribbon keyframes.
    pub key_colors_argb: Vec<u32>,
}

/// One evaluated keyframe across the 14 curve channels of a `PartEffect.bin` track.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParticleKeyframe {
    /// Normalized lifetime timestamp in `[0.0, 1.0]` (block 0, `0x0064`) `[CONFIRMED]`.
    pub time: f32,
    /// `D3DCOLOR` ARGB tint/alpha (block 1, `0x0244`) `[CONFIRMED]` format; renderer read not located.
    pub color_argb: u32,
    /// Position offset `[x, y, z]` (blocks 2..4, `0x0424..0x09C4`) `[CONFIRMED]`.
    pub position_xyz: [f32; 3],
    /// Particle width/height scale `[sx, sy]` (blocks 5..6, `0x09C4..0x0D84`) `[CONFIRMED]`.
    pub size_xy: [f32; 2],
    /// Euler rotation angles `[x, y, z]` (blocks 7..9, `0x0D84..0x1324`) `[CONFIRMED]`.
    pub rotation_xyz: [f32; 3],
    /// Cycle-motion radius `[x, y, z]` (blocks 10..12, `0x1324..0x18C4`) `[CONFIRMED]`.
    pub cycle_radius_xyz: [f32; 3],
    /// Flip-loop wave endpoint (block 13, `0x18C4`) `[CONFIRMED]`.
    pub flip_loop_wave: f32,
}

/// One active sub-emitter track (`0..15`) inside a `6,820`-byte `PartEffect.bin` record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParticleTrack {
    /// Index of this track in the source record.
    pub track_index: u8,
    /// Decoded keyframes in source slot order.
    pub keyframes: Vec<ParticleKeyframe>,
}

/// Parsed `6,820`-byte `PartEffect.bin` record (`100` B header + `14 x 480` B keyframe curve blocks).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParticleEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Mesh ID into `EffectMeshList.bin` (`< 0` = billboard particle, e.g. `-1`) `[CONFIRMED]`.
    pub mesh_id: i32,
    /// Texture ID into `EffectTextureList.bin` `[CONFIRMED]`.
    pub texture_id: u32,
    /// Texture-frame count (`0x08`) `[CONFIRMED]` (`1` in 97.2% of records).
    pub texture_count: u32,
    /// Texture-coordinate X (`0x0C`) `[CONFIRMED]` (client-parsed from the `(x,y,z)` source column).
    pub texture_coord_x: u8,
    /// Texture-coordinate Y (`0x0D`) `[CONFIRMED]`.
    pub texture_coord_y: u8,
    /// Texture-coordinate Z (`0x0E`) `[CONFIRMED]`.
    pub texture_coord_z: u16,
    /// Rotation-random enable flags for X/Y/Z (`0x10..0x12`) `[CONFIRMED]`.
    pub rotation_random_xyz: [u8; 3],
    /// Position-random mode (`0x13`: `0` off, `1` on entity, `2` on particle) `[CONFIRMED]`.
    pub position_random_mode: u8,
    /// Area byte (`0x14`) `[CONFIRMED]` (the client stores the source area scaled by `DAT_00763374`).
    pub area: u8,
    /// Height byte (`0x15`) `[CONFIRMED]` (the client stores the source height scaled by `DAT_00763374`).
    pub height: u8,
    /// `nAlpha` mode (`0x16`: `0` normal, `1` bright, `2` specular, `3` diffuse) `[CONFIRMED]`.
    pub alpha_mode: u16,
    /// Z-test/lighting byte (`0x18`: `0` on, `1` off; source template: "Zurite") `[CONFIRMED]`.
    pub zurite: u8,
    /// Fog enable (`0x19`: `0` off, `1` on) `[CONFIRMED]`.
    pub fog: u8,
    /// Server-color mode (`0x1A`: `0` off, `1` on with alpha, `2` on without alpha) `[CONFIRMED]`.
    pub server_color: u8,
    /// Resistance-over mode (`0x1B`: `0` stop, `1` return) `[CONFIRMED]`.
    pub resistance_over: u8,
    /// Direction mode (`0x1C`: `0` none, `1` direction, `2` not-look-cam Y, `3` cycle motion, `4` sine wave, `5` direction-variant) `[CONFIRMED]`.
    pub use_direction: u8,
    /// Two additional direction bytes at `0x1D..0x1E`; the client parses them as two extra integers, but the source templates supply only one value.
    pub use_direction_extra: [u8; 2],
    /// Eight emitter parameters (`0x20..0x40`) `[CONFIRMED]`: velocity min/max, angle-Y min/max, angle-Z min/max, gravity, resistance.
    pub emitter_params: [f32; 8],
    /// Visibility term (`0x40`: `0` always, `1` day, `2` night, `3` flip loop) `[CONFIRMED]`.
    pub visible_term: u16,
    /// Acceleration (`0x42`, source range `0..100`) `[CONFIRMED]`.
    pub acceleration: u16,
    /// Bone-rotation mode (`0x44`) `[CONFIRMED]`.
    pub bone_rotation: i32,
    /// Flip-loop time (`0x48`) `[CONFIRMED]`.
    pub flip_loop_time: u16,
    /// Texture-loop alpha (`0x4A`) `[CONFIRMED]`.
    pub texture_loop_alpha: u16,
    /// Active keyframe count per track (`0x4C`, `3..=8` observed) `[CONFIRMED]`.
    pub keyframe_count: u32,
    /// Active particle/track count (`0x50`, `1..=15` observed) `[CONFIRMED]`.
    pub particle_count: u32,
    /// Camera visibility cull distance in world units (`f32` at `0x54`) `[CONFIRMED]`.
    pub cull_distance: f32,
    /// Lifetime in milliseconds (`u32` at `0x58`; `0` = forever) `[CONFIRMED]`.
    pub lifetime_ms: u32,
    /// Cycle time in milliseconds (`u32` at `0x5C`) `[CONFIRMED]`.
    pub cycle_ms: u32,
    /// Texture-frame cycle time in milliseconds (`u32` at `0x60`) `[CONFIRMED]`.
    pub texture_cycle_ms: u32,
    /// Active keyframe tracks decoded from the `14 x 480 B` curve blocks (`0x0064..0x1AA4`).
    pub tracks: Vec<ParticleTrack>,
}

/// One nonempty skill effect table record.
#[derive(Debug, Clone, Serialize)]
pub struct SkillEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Raw type tags, indexed by the same slot as `effect_ids`.
    pub effect_types: [u8; 16],
    /// Effect IDs in slot order, paired with `effect_types`.
    pub effect_ids: [u16; 16],
    /// Raw attachment bytes at 0x36, indexed by effect slot.
    pub primary_attachments: [u8; 16],
    /// Raw attachment bytes at 0x46, indexed by effect slot.
    pub secondary_attachments: [u8; 16],
    /// First four little-endian words of the source row, retained without interpretation.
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
    if v.is_finite() { v } else { 0.0 }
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
        let keyframe_count = read_u32_le(rec, 0x30);
        let kf_n = (keyframe_count as usize).min(MESH_EFFECT_KEYS);
        let mut keyframes = Vec::with_capacity(kf_n);
        for k in 0..kf_n {
            let b = |blk: usize| 0x40 + blk * (MESH_EFFECT_KEYS * 4) + k * 4;
            let mut channels = [0.0f32; 12];
            for (ci, slot) in channels.iter_mut().enumerate() {
                *slot = read_f32_le(rec, b(ci + 2));
            }
            keyframes.push(MeshEffectKeyframe {
                time: read_f32_le(rec, b(0)),
                color_argb: read_u32_le(rec, b(1)),
                channels,
            });
        }
        out.push(MeshEffectRecord {
            id,
            mesh_id: read_u32_le(rec, 0x00),
            texture_id: read_u32_le(rec, 0x04),
            sub_tex_or_type: read_u32_le(rec, 0x08),
            flags_0x0c: [rec[0x0C], rec[0x0D], rec[0x0E], rec[0x0F]],
            use_direction: read_u32_le(rec, 0x10),
            timing_0x14: [
                u16::from_le_bytes([rec[0x14], rec[0x15]]),
                u16::from_le_bytes([rec[0x16], rec[0x17]]),
            ],
            render_type: read_u32_le(rec, 0x18),
            params_0x1c: [
                u16::from_le_bytes([rec[0x1C], rec[0x1D]]),
                u16::from_le_bytes([rec[0x1E], rec[0x1F]]),
            ],
            extra_flags_0x20: [rec[0x20], rec[0x21], rec[0x22], rec[0x23]],
            anim_flags_0x24: [
                rec[0x24], rec[0x25], rec[0x26], rec[0x27], rec[0x28], rec[0x29],
            ],
            cull_distance: read_f32_le(rec, 0x2C),
            keyframe_count,
            lifetime_ms: read_u32_le(rec, 0x34),
            cycle_ms: read_u32_le(rec, 0x38),
            texture_cycle_ms: read_u32_le(rec, 0x3C),
            keyframes,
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
        let keyframe_count = read_u32_le(rec, 0x20);
        let kf_n = (keyframe_count as usize).min(BILL_EFFECT_KEYS);
        let mut keyframes = Vec::with_capacity(kf_n);
        for k in 0..kf_n {
            let b = |blk: usize| 0x30 + blk * (BILL_EFFECT_KEYS * 4) + k * 4;
            let mut channels = [0.0f32; 7];
            for (ci, slot) in channels.iter_mut().enumerate() {
                *slot = read_f32_le(rec, b(ci + 2));
            }
            keyframes.push(BillEffectKeyframe {
                time: read_f32_le(rec, b(0)),
                color_argb: read_u32_le(rec, b(1)),
                channels,
            });
        }
        out.push(BillEffectRecord {
            id,
            texture_id: read_u32_le(rec, 0x00),
            sub_tex_or_type: read_u32_le(rec, 0x04),
            flags_0x08: [rec[0x08], rec[0x09], rec[0x0A], rec[0x0B]],
            blend_mode: read_u32_le(rec, 0x0C),
            timing_0x10: [
                u16::from_le_bytes([rec[0x10], rec[0x11]]),
                u16::from_le_bytes([rec[0x12], rec[0x13]]),
            ],
            render_type: read_u32_le(rec, 0x14),
            params_0x18: [
                u16::from_le_bytes([rec[0x18], rec[0x19]]),
                u16::from_le_bytes([rec[0x1A], rec[0x1B]]),
            ],
            cull_distance: read_f32_le(rec, 0x1C),
            keyframe_count,
            lifetime_ms: read_u32_le(rec, 0x24),
            cycle_ms: read_u32_le(rec, 0x28),
            texture_cycle_ms: read_u32_le(rec, 0x2C),
            keyframes,
            tail_floats_0x150: [read_f32_le(rec, 0x150), read_f32_le(rec, 0x154)],
            tail_flag_0x158: u16::from_le_bytes([rec[0x158], rec[0x159]]),
            tail_bytes_0x15a: [rec[0x15A], rec[0x15B], rec[0x15C], rec[0x15D]],
        });
    }
    Ok(out)
}

pub fn parse_decal_effects(data: &[u8]) -> Result<Vec<DecalEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(DECAL_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "DecalEffect.bin",
            actual: data.len(),
            record_size: DECAL_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data.as_chunks::<DECAL_EFFECT_RECORD>().0.iter().enumerate() {
        if !rec.iter().any(|&b| b != 0) {
            continue;
        }
        let keyframe_count = read_u32_le(rec, 0x2C);
        let kf_n = (keyframe_count as usize).min(DECAL_EFFECT_KEYS);
        let mut keyframes = Vec::with_capacity(kf_n);
        for k in 0..kf_n {
            let b = |blk: usize| 0x3C + blk * (DECAL_EFFECT_KEYS * 4) + k * 4;
            keyframes.push(DecalEffectKeyframe {
                time: read_f32_le(rec, b(0)),
                color_argb: read_u32_le(rec, b(1)),
                channels: [
                    read_f32_le(rec, b(2)),
                    read_f32_le(rec, b(3)),
                    read_f32_le(rec, b(4)),
                    read_f32_le(rec, b(5)),
                ],
            });
        }
        out.push(DecalEffectRecord {
            id,
            texture_id: read_u32_le(rec, 0x00),
            sub_tex_or_type: read_u32_le(rec, 0x04),
            blend_mode: read_u32_le(rec, 0x08),
            scale_param_0x0c: read_f32_le(rec, 0x0C),
            timing_0x10: [
                u16::from_le_bytes([rec[0x10], rec[0x11]]),
                u16::from_le_bytes([rec[0x12], rec[0x13]]),
            ],
            render_type: read_u32_le(rec, 0x14),
            params_0x18: [
                u16::from_le_bytes([rec[0x18], rec[0x19]]),
                u16::from_le_bytes([rec[0x1A], rec[0x1B]]),
            ],
            cull_distance: read_f32_le(rec, 0x1C),
            decal_params_0x20: [
                read_f32_le(rec, 0x20),
                read_f32_le(rec, 0x24),
                read_f32_le(rec, 0x28),
            ],
            keyframe_count,
            lifetime_ms: read_u32_le(rec, 0x30),
            cycle_ms: read_u32_le(rec, 0x34),
            texture_cycle_ms: read_u32_le(rec, 0x38),
            keyframes,
            tail_flags_0xfc: [rec[0xFC], rec[0xFD], rec[0xFE]],
        });
    }
    Ok(out)
}

pub fn parse_tail_effects(data: &[u8]) -> Result<Vec<TailEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(TAIL_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "TailEffect.bin",
            actual: data.len(),
            record_size: TAIL_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data.as_chunks::<TAIL_EFFECT_RECORD>().0.iter().enumerate() {
        if !rec.iter().any(|&b| b != 0) {
            continue;
        }
        let keyframe_count = read_u32_le(rec, 0x1C);
        let kf_n = (keyframe_count as usize).min(TAIL_EFFECT_KEYS);
        let mut key_times = Vec::with_capacity(kf_n);
        let mut key_colors_argb = Vec::with_capacity(kf_n);
        for k in 0..kf_n {
            key_times.push(read_f32_le(rec, 0x2C + k * 4));
            key_colors_argb.push(read_u32_le(rec, 0x2C + TAIL_EFFECT_KEYS * 4 + k * 4));
        }
        out.push(TailEffectRecord {
            id,
            texture_id: read_u32_le(rec, 0x00),
            sub_tex_or_type: read_u32_le(rec, 0x04),
            blend_mode: read_u32_le(rec, 0x08),
            param_0x0c: u16::from_le_bytes([rec[0x0C], rec[0x0D]]),
            flags_0x0e: [rec[0x0E], rec[0x0F]],
            timing_0x10: [
                u16::from_le_bytes([rec[0x10], rec[0x11]]),
                u16::from_le_bytes([rec[0x12], rec[0x13]]),
            ],
            cull_distance: read_f32_le(rec, 0x14),
            flags_0x18: [rec[0x18], rec[0x19]],
            keyframe_count,
            lifetime_ms: read_u32_le(rec, 0x20),
            cycle_ms: read_u32_le(rec, 0x24),
            texture_cycle_ms: read_u32_le(rec, 0x28),
            key_times,
            key_colors_argb,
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
                let position_xyz = [
                    read_f32_le(rec, b(2)),
                    read_f32_le(rec, b(3)),
                    read_f32_le(rec, b(4)),
                ];
                let size_xy = [read_f32_le(rec, b(5)), read_f32_le(rec, b(6))];
                let rotation_xyz = [
                    read_f32_le(rec, b(7)),
                    read_f32_le(rec, b(8)),
                    read_f32_le(rec, b(9)),
                ];
                let cycle_radius_xyz = [
                    read_f32_le(rec, b(10)),
                    read_f32_le(rec, b(11)),
                    read_f32_le(rec, b(12)),
                ];
                let flip_loop_wave = read_f32_le(rec, b(13));
                let active = time != 0.0
                    || color_argb != 0
                    || size_xy[0] != 0.0
                    || size_xy[1] != 0.0
                    || position_xyz.iter().any(|&v| v != 0.0)
                    || rotation_xyz.iter().any(|&v| v != 0.0)
                    || cycle_radius_xyz.iter().any(|&v| v != 0.0)
                    || flip_loop_wave != 0.0;
                if active {
                    keyframes.push(ParticleKeyframe {
                        time,
                        color_argb,
                        position_xyz,
                        size_xy,
                        rotation_xyz,
                        cycle_radius_xyz,
                        flip_loop_wave,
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
            texture_count: read_u32_le(rec, 0x08),
            texture_coord_x: rec[0x0C],
            texture_coord_y: rec[0x0D],
            texture_coord_z: u16::from_le_bytes([rec[0x0E], rec[0x0F]]),
            rotation_random_xyz: [rec[0x10], rec[0x11], rec[0x12]],
            position_random_mode: rec[0x13],
            area: rec[0x14],
            height: rec[0x15],
            alpha_mode: u16::from_le_bytes([rec[0x16], rec[0x17]]),
            zurite: rec[0x18],
            fog: rec[0x19],
            server_color: rec[0x1A],
            resistance_over: rec[0x1B],
            use_direction: rec[0x1C],
            use_direction_extra: [rec[0x1D], rec[0x1E]],
            emitter_params,
            visible_term: u16::from_le_bytes([rec[0x40], rec[0x41]]),
            acceleration: u16::from_le_bytes([rec[0x42], rec[0x43]]),
            bone_rotation: read_i32_le(rec, 0x44),
            flip_loop_time: u16::from_le_bytes([rec[0x48], rec[0x49]]),
            texture_loop_alpha: u16::from_le_bytes([rec[0x4A], rec[0x4B]]),
            keyframe_count: read_u32_le(rec, 0x4C),
            particle_count: read_u32_le(rec, 0x50),
            cull_distance: read_f32_le(rec, 0x54),
            lifetime_ms: read_u32_le(rec, 0x58),
            cycle_ms: read_u32_le(rec, 0x5C),
            texture_cycle_ms: read_u32_le(rec, 0x60),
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
        let mut effect_types = [0; 16];
        effect_types.copy_from_slice(&rec[0x06..0x16]);
        let effect_ids = std::array::from_fn(|i| {
            let off = 0x16 + 2 * i;
            u16::from_le_bytes([rec[off], rec[off + 1]])
        });
        out.push(SkillEffectRecord {
            id,
            effect_types,
            effect_ids,
            primary_attachments: std::array::from_fn(|i| rec[0x36 + i]),
            secondary_attachments: std::array::from_fn(|i| rec[0x46 + i]),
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

/// A nonempty mob row. The original slot is the mob name index.
#[derive(Debug, Clone, Serialize)]
pub struct MobEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Four pairs of stored animation-effect words; playback semantics are unverified.
    pub animation_effects: [[u16; 2]; 4],
    /// Four stored idle-time words; playback semantics are unverified.
    pub idle_times: [u16; 4],
    /// Positive values refer to SkillEffect rows. Preserve both signed slots.
    pub visual_effect_ids: [i16; 2],
    /// Stored blade word; signedness and playback semantics are unverified.
    pub blade: u16,
    /// Stored death-effect word; signedness and playback semantics are unverified.
    pub die_effect: u16,
    /// Stored scale-mode byte; its interpretation is unverified.
    pub scale_type: i8,
    /// Stored `Vscale` float; non-finite values are normalized to zero.
    pub v_scale: f32,
    /// Stored `OffsetScale` float; non-finite values are normalized to zero.
    pub offset_scale: f32,
    /// Stored `PFScale` float; non-finite values are normalized to zero.
    pub pf_scale: f32,
    /// Stored `DamScale` float; non-finite values are normalized to zero.
    pub dam_scale: f32,
}

/// Decode 52-byte MobEffect rows, including those without a visual effect.
pub fn parse_mob_effects(data: &[u8]) -> Result<Vec<MobEffectRecord>, EffectError> {
    let (rows, remainder) = data.as_chunks::<MOB_EFFECT_RECORD>();
    if !remainder.is_empty() {
        return Err(EffectError::InvalidRecordMultiple {
            table: "MobEffect.bin",
            actual: data.len(),
            record_size: MOB_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in rows.iter().enumerate() {
        if rec.iter().all(|&b| b == 0) {
            continue;
        }
        let word = |off: usize| u16::from_le_bytes([rec[off], rec[off + 1]]);
        out.push(MobEffectRecord {
            id,
            animation_effects: std::array::from_fn(|i| [word(i * 4), word(i * 4 + 2)]),
            idle_times: std::array::from_fn(|i| word(16 + i * 2)),
            visual_effect_ids: [word(24) as i16, word(26) as i16],
            blade: word(28),
            die_effect: word(30),
            scale_type: rec[32] as i8,
            v_scale: read_f32_le(rec, 36),
            offset_scale: read_f32_le(rec, 40),
            pf_scale: read_f32_le(rec, 44),
            dam_scale: read_f32_le(rec, 48),
        });
    }
    Ok(out)
}

/// One declared slot in the parallel child arrays of a container.
#[derive(Debug, Clone, Serialize)]
pub struct ContainEffectChild {
    /// Original child slot index within the container.
    pub slot: u8,
    /// Raw child effect type tag.
    pub effect_type: u8,
    /// Child effect identifier.
    pub effect_id: u32,
    /// Raw flags stored for the child slot.
    pub flags: u8,
    /// Stored child phase value.
    pub phase: f32,
    /// Stored three-component offset for the child effect.
    pub offset_xyz: [f32; 3],
    /// Per-child `D3DCOLOR` (bytes `452..516`) `[CONFIRMED]`; zero falls back to the container's default color.
    pub color_argb: u32,
}

/// One nonempty container effect table record.
#[derive(Debug, Clone, Serialize)]
pub struct ContainEffectRecord {
    /// Zero-based index of the record in its source table.
    pub id: usize,
    /// Stored container lifetime in milliseconds.
    pub lifetime_ms: u32,
    /// Stored container period in milliseconds.
    pub period_ms: u32,
    /// Stored container cycle time in milliseconds.
    pub cycle_ms: u32,
    /// Declared child slots in source order.
    pub children: Vec<ContainEffectChild>,
}

/// Decode nonempty 516-byte containers without compacting or deduplicating child slots.
pub fn parse_contain_effects(data: &[u8]) -> Result<Vec<ContainEffectRecord>, EffectError> {
    if !data.len().is_multiple_of(CONTAIN_EFFECT_RECORD) {
        return Err(EffectError::InvalidRecordMultiple {
            table: "ContainEffect.bin",
            actual: data.len(),
            record_size: CONTAIN_EFFECT_RECORD,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data
        .as_chunks::<CONTAIN_EFFECT_RECORD>()
        .0
        .iter()
        .enumerate()
    {
        if rec.iter().all(|&b| b == 0) {
            continue;
        }
        let count = rec[13];
        if count > 16 {
            return Err(EffectError::InvalidChildCount {
                offset: id * CONTAIN_EFFECT_RECORD + 13,
                count,
            });
        }
        let mut children = Vec::with_capacity(usize::from(count));
        for slot in 0..count {
            let i = usize::from(slot);
            let off = 4 * i;
            children.push(ContainEffectChild {
                slot,
                effect_type: rec[164 + i],
                effect_id: read_u32_le(rec, 196 + off),
                flags: rec[180 + i],
                phase: read_f32_le(rec, 100 + off),
                offset_xyz: [
                    read_f32_le(rec, 260 + off),
                    read_f32_le(rec, 324 + off),
                    read_f32_le(rec, 388 + off),
                ],
                color_argb: read_u32_le(rec, 452 + off),
            });
        }
        out.push(ContainEffectRecord {
            id,
            lifetime_ms: read_u32_le(rec, 0),
            period_ms: read_u32_le(rec, 4),
            cycle_ms: read_u32_le(rec, 8),
            children,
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
    fn skill_effect_ids_start_after_all_sixteen_tags() {
        let mut row = [0u8; SKILL_EFFECT_RECORD];
        row[6..17].copy_from_slice(b"CCCCCCCCCCP");
        for (pair, id) in row[22..44]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(101u16..=111)
        {
            pair.copy_from_slice(&id.to_le_bytes());
        }
        let records = parse_skill_effects(&row).unwrap();
        assert_eq!(
            records[0].effect_ids.as_slice(),
            &[
                101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 0, 0, 0, 0, 0
            ]
        );
    }

    #[test]
    fn skill_effect_preserves_slot_positions_and_record_indices() {
        let mut data = [0u8; SKILL_EFFECT_RECORD * 2];
        let row = &mut data[SKILL_EFFECT_RECORD..];
        row[21] = b'?';
        row[52..54].copy_from_slice(&[0x34, 0x12]);
        row[54..86].fill(0x18);
        let records = parse_skill_effects(&data).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, 1);
        let mut expected = [0; 16];
        expected[15] = 0x1234;
        assert_eq!(records[0].effect_ids.as_slice(), &expected);
    }

    #[test]
    fn skill_effect_rejects_partial_records() {
        assert!(matches!(
            parse_skill_effects(&[0; 89]),
            Err(EffectError::InvalidRecordMultiple {
                table: "SkillEffect.bin",
                actual: 89,
                record_size: 88,
            })
        ));
    }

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
        me[MESH_EFFECT_RECORD + 0x34..MESH_EFFECT_RECORD + 0x38]
            .copy_from_slice(&0u32.to_le_bytes());
        me[MESH_EFFECT_RECORD + 0x38..MESH_EFFECT_RECORD + 0x3C]
            .copy_from_slice(&7000u32.to_le_bytes());
        me[MESH_EFFECT_RECORD + 0x3C..MESH_EFFECT_RECORD + 0x40]
            .copy_from_slice(&5000u32.to_le_bytes());
        let parsed_me = parse_mesh_effects(&me).expect("me");
        assert_eq!(parsed_me.len(), 1);
        assert_eq!(parsed_me[0].mesh_id, 1);
        assert_eq!(parsed_me[0].cull_distance, 60.0);
        assert_eq!(
            (
                parsed_me[0].lifetime_ms,
                parsed_me[0].cycle_ms,
                parsed_me[0].texture_cycle_ms
            ),
            (0, 7000, 5000)
        );

        let mut be = vec![0u8; BILL_EFFECT_RECORD];
        be[0..4].copy_from_slice(&9u32.to_le_bytes());
        be[0x24..0x28].copy_from_slice(&350u32.to_le_bytes());
        be[0x28..0x2C].copy_from_slice(&350u32.to_le_bytes());
        be[0x2C..0x30].copy_from_slice(&350u32.to_le_bytes());
        let parsed_be = parse_bill_effects(&be).expect("be");
        assert_eq!(parsed_be.len(), 1);
        assert_eq!(parsed_be[0].texture_id, 9);
        assert_eq!(
            (
                parsed_be[0].lifetime_ms,
                parsed_be[0].cycle_ms,
                parsed_be[0].texture_cycle_ms
            ),
            (350, 350, 350)
        );

        let mut de = vec![0u8; DECAL_EFFECT_RECORD];
        de[0..4].copy_from_slice(&12u32.to_le_bytes());
        de[0x30..0x34].copy_from_slice(&100u32.to_le_bytes());
        de[0x34..0x38].copy_from_slice(&200u32.to_le_bytes());
        de[0x38..0x3C].copy_from_slice(&300u32.to_le_bytes());
        de[0x2C..0x30].copy_from_slice(&1u32.to_le_bytes());
        de[0x3C..0x40].copy_from_slice(&0.5f32.to_le_bytes());
        let parsed_de = parse_decal_effects(&de).expect("de");
        assert_eq!(parsed_de.len(), 1);
        assert_eq!(parsed_de[0].texture_id, 12);
        assert_eq!(parsed_de[0].keyframes.len(), 1);
        assert_eq!(
            (
                parsed_de[0].lifetime_ms,
                parsed_de[0].cycle_ms,
                parsed_de[0].texture_cycle_ms
            ),
            (100, 200, 300)
        );

        let mut te = vec![0u8; TAIL_EFFECT_RECORD];
        te[0..4].copy_from_slice(&7u32.to_le_bytes());
        te[0x20..0x24].copy_from_slice(&0u32.to_le_bytes());
        te[0x24..0x28].copy_from_slice(&5000u32.to_le_bytes());
        te[0x28..0x2C].copy_from_slice(&5000u32.to_le_bytes());
        te[0x1C..0x20].copy_from_slice(&1u32.to_le_bytes());
        let parsed_te = parse_tail_effects(&te).expect("te");
        assert_eq!(parsed_te.len(), 1);
        assert_eq!(parsed_te[0].texture_id, 7);
        assert_eq!(parsed_te[0].key_times.len(), 1);
        assert_eq!(
            (
                parsed_te[0].lifetime_ms,
                parsed_te[0].cycle_ms,
                parsed_te[0].texture_cycle_ms
            ),
            (0, 5000, 5000)
        );

        // Synthetic 6,820-byte PartEffect record: 100 B header + 14 x 480 B curve blocks.
        let mut pe = vec![0u8; PART_EFFECT_RECORD];
        pe[0x00..0x04].copy_from_slice(&(-1i32).to_le_bytes());
        pe[0x04..0x08].copy_from_slice(&40u32.to_le_bytes());
        pe[0x4C..0x50].copy_from_slice(&5u32.to_le_bytes());
        pe[0x50..0x54].copy_from_slice(&2u32.to_le_bytes());
        pe[0x54..0x58].copy_from_slice(&50.0f32.to_le_bytes());
        pe[0x08..0x0C].copy_from_slice(&4u32.to_le_bytes());
        pe[0x0C..0x0F].copy_from_slice(&[1, 2, 3]);
        pe[0x10..0x13].copy_from_slice(&[1, 0, 1]);
        pe[0x13] = 2;
        pe[0x14] = 7;
        pe[0x15] = 9;
        pe[0x16..0x18].copy_from_slice(&2u16.to_le_bytes());
        pe[0x18] = 1;
        pe[0x19] = 1;
        pe[0x1A] = 2;
        pe[0x1B] = 1;
        pe[0x1C] = 3;
        pe[0x1D..0x1F].copy_from_slice(&[4, 5]);
        pe[0x40..0x42].copy_from_slice(&2u16.to_le_bytes());
        pe[0x42..0x44].copy_from_slice(&75u16.to_le_bytes());
        pe[0x44..0x48].copy_from_slice(&(-1i32).to_le_bytes());
        pe[0x48..0x4A].copy_from_slice(&3u16.to_le_bytes());
        pe[0x4A..0x4C].copy_from_slice(&128u16.to_le_bytes());
        pe[0x58..0x5C].copy_from_slice(&1000u32.to_le_bytes());
        pe[0x5C..0x60].copy_from_slice(&1200u32.to_le_bytes());
        pe[0x60..0x64].copy_from_slice(&600u32.to_le_bytes());
        // Track 0, key 1: time=0.25 (block 0), color=0xFFFFFFFF (block 1), size_x=1.5 (block 5)
        pe[100 + 4..100 + 8].copy_from_slice(&0.25f32.to_le_bytes());
        pe[100 + 480 + 4..100 + 480 + 8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        pe[100 + 5 * 480 + 4..100 + 5 * 480 + 8].copy_from_slice(&1.5f32.to_le_bytes());
        // Track 0, key 3: rotation only (block 7); must not be dropped as inactive.
        pe[100 + 7 * 480 + 12..100 + 7 * 480 + 16].copy_from_slice(&1.0f32.to_le_bytes());
        let parsed_pe = parse_part_effects(&pe).expect("pe");
        assert_eq!(parsed_pe.len(), 1);
        assert_eq!(parsed_pe[0].mesh_id, -1);
        assert_eq!(parsed_pe[0].texture_id, 40);
        assert_eq!(
            (parsed_pe[0].keyframe_count, parsed_pe[0].particle_count),
            (5, 2)
        );
        assert_eq!(parsed_pe[0].texture_count, 4);
        assert_eq!(
            (
                parsed_pe[0].texture_coord_x,
                parsed_pe[0].texture_coord_y,
                parsed_pe[0].texture_coord_z
            ),
            (1, 2, 3)
        );
        assert_eq!(parsed_pe[0].rotation_random_xyz, [1, 0, 1]);
        assert_eq!(parsed_pe[0].position_random_mode, 2);
        assert_eq!((parsed_pe[0].area, parsed_pe[0].height), (7, 9));
        assert_eq!(parsed_pe[0].alpha_mode, 2);
        assert_eq!(
            (
                parsed_pe[0].zurite,
                parsed_pe[0].fog,
                parsed_pe[0].server_color,
                parsed_pe[0].resistance_over,
                parsed_pe[0].use_direction,
            ),
            (1, 1, 2, 1, 3)
        );
        assert_eq!(parsed_pe[0].use_direction_extra, [4, 5]);
        assert_eq!(
            (
                parsed_pe[0].visible_term,
                parsed_pe[0].acceleration,
                parsed_pe[0].bone_rotation,
                parsed_pe[0].flip_loop_time,
                parsed_pe[0].texture_loop_alpha,
            ),
            (2, 75, -1, 3, 128)
        );
        assert!((parsed_pe[0].cull_distance - 50.0).abs() < 1e-6);
        assert_eq!(
            (
                parsed_pe[0].lifetime_ms,
                parsed_pe[0].cycle_ms,
                parsed_pe[0].texture_cycle_ms
            ),
            (1000, 1200, 600)
        );
        assert_eq!(parsed_pe[0].tracks.len(), 1);
        assert_eq!(parsed_pe[0].tracks[0].keyframes.len(), 2);
        assert!((parsed_pe[0].tracks[0].keyframes[0].time - 0.25).abs() < 1e-6);
        assert_eq!(parsed_pe[0].tracks[0].keyframes[0].color_argb, 0xFFFF_FFFF);
        assert!((parsed_pe[0].tracks[0].keyframes[0].size_xy[0] - 1.5).abs() < 1e-6);
        assert_eq!(
            parsed_pe[0].tracks[0].keyframes[1].rotation_xyz,
            [1.0, 0.0, 0.0]
        );
    }

    #[test]
    fn mob_effects_decode_all_fields_at_their_original_index() {
        let mut data = [0u8; 104];
        let row = &mut data[52..];
        for i in 0..16 {
            row[2 * i..2 * i + 2].copy_from_slice(&(0x100 + i as u16).to_le_bytes());
        }
        row[26..28].copy_from_slice(&(-2i16).to_le_bytes());
        row[32..36].copy_from_slice(&[4, 0xaa, 0xbb, 0xcc]);
        for (i, scale) in [0.5f32, 1.25, 2.0, 3.5].into_iter().enumerate() {
            row[36 + i * 4..40 + i * 4].copy_from_slice(&scale.to_le_bytes());
        }
        let records = parse_mob_effects(&data).unwrap();
        assert_eq!(records.len(), 1);
        let r = &records[0];
        assert_eq!(r.id, 1);
        assert_eq!(
            r.animation_effects,
            [[256, 257], [258, 259], [260, 261], [262, 263]]
        );
        assert_eq!(r.idle_times, [264, 265, 266, 267]);
        assert_eq!(r.visual_effect_ids, [268, -2]);
        assert_eq!((r.blade, r.die_effect, r.scale_type), (270, 271, 4));
        assert_eq!(
            [r.v_scale, r.offset_scale, r.pf_scale, r.dam_scale],
            [0.5, 1.25, 2.0, 3.5]
        );
    }

    #[test]
    fn mob_effects_keep_rows_without_visual_links_and_sanitize_scales() {
        let mut row = [0u8; 52];
        row[32] = 0xff;
        row[36..40].copy_from_slice(&f32::NAN.to_le_bytes());
        row[44..48].copy_from_slice(&f32::INFINITY.to_le_bytes());
        let records = parse_mob_effects(&row).unwrap();
        let r = &records[0];
        assert_eq!((r.id, r.visual_effect_ids, r.scale_type), (0, [0, 0], -1));
        assert_eq!(
            [r.v_scale, r.offset_scale, r.pf_scale, r.dam_scale],
            [0.0; 4]
        );
    }

    #[test]
    fn mob_effects_reject_partial_rows() {
        assert!(parse_mob_effects(&[]).unwrap().is_empty());
        assert!(matches!(
            parse_mob_effects(&[0; 64]),
            Err(EffectError::InvalidRecordMultiple {
                table: "MobEffect.bin",
                actual: 64,
                record_size: 52,
            })
        ));
    }

    #[test]
    fn contain_effects_keep_slot_order_and_split_child_arrays() {
        let mut data = [0u8; 2 * CONTAIN_EFFECT_RECORD];
        let row = &mut data[CONTAIN_EFFECT_RECORD..];
        row[4..8].copy_from_slice(&3000u32.to_le_bytes());
        row[8..12].copy_from_slice(&2500u32.to_le_bytes());
        row[13] = 16;
        row[164] = b'P';
        row[179] = b'P';
        row[195] = 3;
        for offset in [196, 256] {
            row[offset..offset + 4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        }
        // Last child of each parallel array, including a phase above one.
        for (offset, value) in [(160, 1.5f32), (320, -2.0), (384, 3.0), (448, 4.0)] {
            row[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        row[452..456].copy_from_slice(&0xAA11_2233u32.to_le_bytes());
        row[512..516].copy_from_slice(&0xFF00_00FFu32.to_le_bytes());

        let records = parse_contain_effects(&data).unwrap();
        assert_eq!(records.len(), 1);
        let rec = &records[0];
        assert_eq!(
            (rec.id, rec.lifetime_ms, rec.period_ms, rec.cycle_ms),
            (1, 0, 3000, 2500)
        );
        assert_eq!(rec.children.len(), 16);
        assert_eq!(rec.children[0].effect_id, 0x1234_5678);
        assert_eq!(rec.children[1].effect_type, 0);
        let last = &rec.children[15];
        assert_eq!((last.slot, last.effect_type, last.flags), (15, b'P', 3));
        assert_eq!(last.effect_id, 0x1234_5678);
        assert_eq!(last.phase, 1.5);
        assert_eq!(last.offset_xyz, [-2.0, 3.0, 4.0]);
        assert_eq!(rec.children[0].color_argb, 0xAA11_2233);
        assert_eq!(last.color_argb, 0xFF00_00FF);
    }

    #[test]
    fn contain_effects_respect_declared_count_and_sanitize_floats() {
        let mut row = [0u8; CONTAIN_EFFECT_RECORD];
        row[0..4].copy_from_slice(&1200u32.to_le_bytes());
        row[13] = 1;
        row[164..166].copy_from_slice(b"?B");
        row[100..104].copy_from_slice(&f32::NAN.to_le_bytes());
        row[260..264].copy_from_slice(&f32::INFINITY.to_le_bytes());
        let records = parse_contain_effects(&row).unwrap();
        assert_eq!(records[0].lifetime_ms, 1200);
        assert_eq!(records[0].children.len(), 1);
        let child = &records[0].children[0];
        assert_eq!(child.effect_type, b'?');
        assert_eq!(child.phase, 0.0);
        assert_eq!(child.offset_xyz[0], 0.0);
    }

    #[test]
    fn contain_effects_reject_partial_rows_and_excess_children() {
        assert!(parse_contain_effects(&[]).unwrap().is_empty());
        assert!(matches!(
            parse_contain_effects(&[0; 320]),
            Err(EffectError::InvalidRecordMultiple {
                table: "ContainEffect.bin",
                actual: 320,
                record_size: 516,
            })
        ));
        let mut data = [0u8; 2 * CONTAIN_EFFECT_RECORD];
        data[516 + 13] = 17;
        assert!(matches!(
            parse_contain_effects(&data),
            Err(EffectError::InvalidChildCount {
                offset: 529,
                count: 17
            })
        ));
    }
}
