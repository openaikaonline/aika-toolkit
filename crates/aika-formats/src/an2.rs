//! Pure-Rust parser for Aika Online skeletal animations (`.an2` v2 & v3) and
//! consolidated animation cache (`Ani/An2Chunk.bin`).
//!
//! Layout (`[CONFIRMED]` on 100% of files across both official clients):
//! - `.an2` header: `76` bytes (`19 x u32`): `version` (`2` or `3`), `total_node_count`,
//!   `num_frames`, `animated_bone_count`, `event_count`, and `14` event/metadata words.
//! - `.an2` keyframes: `num_frames * animated_bone_count` frame-major records:
//!   - v2 (`28 B`): `translation[3]`, `rotation_xyzw[4]` (scale = `[1, 1, 1]`).
//!   - v3 (`40 B`): `scale[3]`, `translation[3]`, `rotation_xyzw[4]`.
//! - `An2Chunk.bin`: `skeleton_capacity` sequential skeleton blocks, each with a `22,540`-byte
//!   header (`u32 bone_count`, `u32 frames[256]`, event tables, `u32 trans_bytes @22532`,
//!   `u32 scale_bytes @22536`) followed by split-stream payload
//!   (`scale stream`, `trans stream`, `u32 rot_bytes`, `rot stream`).
//!
//! No `unwrap()`, no `unsafe`. All errors carry byte offsets.

use aika_profile::VersionProfile;
use serde::Serialize;
use thiserror::Error;

/// Fixed `.an2` header size (`19 x u32 = 76` bytes).
pub const AN2_HEADER_SIZE: usize = 76;

/// Fixed per-skeleton header size in `Ani/An2Chunk.bin` (before the scale/trans
/// streams and the stored rotation-stream length).
pub const AN2_CHUNK_SKEL_HEADER_SIZE: usize = 22_540;

/// Default animation playback frame rate (`30.0` FPS, standard Direct3D / 3ds Max sampling).
pub const AN2_DEFAULT_FPS: f32 = 30.0;

/// Errors encountered while parsing animation files.
#[derive(Debug, Error)]
pub enum An2Error {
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
    /// Error message: `unsupported .an2 version {found} at offset 0x{offset:X}`.
    #[error("unsupported .an2 version {found} at offset 0x{offset:X}")]
    UnsupportedVersion {
        /// Byte offset associated with the error.
        offset: usize,
        /// Value encountered in the input.
        found: u32,
    },
    /// Error message: `non-finite float in .an2 keyframe at offset 0x{offset:X}`.
    #[error("non-finite float in .an2 keyframe at offset 0x{offset:X}")]
    NonFiniteFloat {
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
    /// Error message: `invalid An2Chunk.bin trans_bytes={trans_bytes} at offset 0x{offset:X} (must be multiple of 12)`.
    #[error("invalid An2Chunk.bin trans_bytes={trans_bytes} at offset 0x{offset:X} (must be multiple of 12)")]
    InvalidChunkAlignment {
        /// Byte offset associated with the error.
        offset: usize,
        /// Stored translation stream length in bytes.
        trans_bytes: u32,
    },
    /// Error message: `invalid An2Chunk.bin rotation stream length {stored} at offset 0x{offset:X} (expected {expected})`.
    #[error("invalid An2Chunk.bin rotation stream length {stored} at offset 0x{offset:X} (expected {expected})")]
    InvalidChunkRotationLength {
        /// Byte offset associated with the error.
        offset: usize,
        /// Value stored in the input.
        stored: u32,
        /// Expected value.
        expected: u32,
    },
}

/// One packed 5-byte animation event record at `.an2` header offset `0x14..0x3C`
/// (`[CONFIRMED]`: up to 8 events = 40 bytes; 100% of frames fall in `0..=num_frames`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct An2HeaderEvent {
    /// Source frame at which this event is recorded.
    pub frame: u32,
    /// 8-bit event trigger mask (`0x10` primary hit, `0x20`/`0x08` L/R hand trigger, etc.).
    pub flags: u8,
}

/// One 4-byte weapon-trail window record at `.an2` header offset `0x3C..0x4C`
/// (`[CONFIRMED]`: 4 slots × `(u8 trail0_start, u8 trail1_start, u8 trail0_end, u8 trail1_end)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct An2TrailWindow {
    /// Index of this window in the four source slots.
    pub slot: u8,
    /// Start frame for the first trail.
    pub trail0_start: u8,
    /// Start frame for the second trail.
    pub trail1_start: u8,
    /// End frame for the first trail.
    pub trail0_end: u8,
    /// End frame for the second trail.
    pub trail1_end: u8,
}

/// 76-byte `.an2` header (`[CONFIRMED]` byte-for-byte across both clients).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct An2Header {
    /// Source AN2 format version.
    pub version: u32,
    /// Per-clip total node count (keyed bones plus helper nodes), not a rig-wide
    /// skeleton bone count; the client reads and discards this word.
    pub total_node_count: u32,
    /// Number of frames in the clip.
    pub num_frames: u32,
    /// Number of animated bones per frame.
    pub animated_bone_count: u32,
    /// Number of packed events declared in the header.
    pub event_count: u32,
    /// Parsed `0..=8` packed 5-byte event records (`0x14..0x3C`).
    pub events: Vec<An2HeaderEvent>,
    /// Non-zero weapon-trail windows (`0x3C..0x4C`, 4 slots of 4 bytes).
    pub trail_windows: Vec<An2TrailWindow>,
}

/// One raw D3D9 local-to-parent bone keyframe sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct An2Key {
    /// Scale along each local axis; version 2 supplies unit scale.
    pub scale: [f32; 3],
    /// Translation relative to the parent bone.
    pub translation: [f32; 3],
    /// Rotation relative to the parent bone as an XYZW quaternion.
    pub rotation_xyzw: [f32; 4],
}

/// Parsed `.an2` animation clip.
#[derive(Debug, Clone)]
pub struct An2File {
    /// Parsed animation header.
    pub header: An2Header,
    /// Frame-major (`num_frames * animated_bone_count`) keyframe samples.
    pub keys: Vec<An2Key>,
    /// Number of quaternions whose raw length deviated from `1.0` by > `1e-3` (normalized).
    pub normalized_quat_count: usize,
}

impl An2File {
    /// Returns the keyframe sample for `(frame, bone)`.
    pub fn key(&self, frame: usize, bone: usize) -> Option<&An2Key> {
        let nb = self.header.animated_bone_count as usize;
        if frame >= self.header.num_frames as usize || bone >= nb {
            return None;
        }
        self.keys.get(frame.checked_mul(nb)?.checked_add(bone)?)
    }

    /// Extracts event trigger frames (`<= num_frames`) from the packed 5-byte header events.
    pub fn event_frames(&self) -> Vec<u32> {
        self.header.events.iter().map(|e| e.frame).collect()
    }
}

/// Parses a `.an2` file checking `version` against `profile.formats.an2.versions`.
pub fn parse_an2_with_profile(data: &[u8], profile: &VersionProfile) -> Result<An2File, An2Error> {
    parse_an2_inner(data, &profile.formats.an2.versions)
}

/// Parses a `.an2` file accepting versions 2 and 3.
pub fn parse_an2(data: &[u8]) -> Result<An2File, An2Error> {
    parse_an2_inner(data, &[2, 3])
}

fn rd_u32(data: &[u8], off: usize) -> Result<u32, An2Error> {
    let end = off.checked_add(4).ok_or(An2Error::UnexpectedEof {
        offset: off,
        need: 4,
        len: data.len(),
    })?;
    if end > data.len() {
        return Err(An2Error::UnexpectedEof {
            offset: off,
            need: 4,
            len: data.len(),
        });
    }
    Ok(u32::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

fn rd_f32(data: &[u8], off: usize) -> Result<f32, An2Error> {
    let end = off.checked_add(4).ok_or(An2Error::UnexpectedEof {
        offset: off,
        need: 4,
        len: data.len(),
    })?;
    if end > data.len() {
        return Err(An2Error::UnexpectedEof {
            offset: off,
            need: 4,
            len: data.len(),
        });
    }
    let v = f32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
    if !v.is_finite() {
        return Err(An2Error::NonFiniteFloat { offset: off });
    }
    Ok(v)
}

fn parse_an2_inner(data: &[u8], allowed_versions: &[u32]) -> Result<An2File, An2Error> {
    if data.len() < AN2_HEADER_SIZE {
        return Err(An2Error::UnexpectedEof {
            offset: 0,
            need: AN2_HEADER_SIZE,
            len: data.len(),
        });
    }

    let version = rd_u32(data, 0)?;
    if !allowed_versions.contains(&version) || (version != 2 && version != 3) {
        return Err(An2Error::UnsupportedVersion {
            offset: 0,
            found: version,
        });
    }
    let total_node_count = rd_u32(data, 4)?;
    let num_frames = rd_u32(data, 8)?;
    let animated_bone_count = rd_u32(data, 12)?;
    let event_count = rd_u32(data, 16)?;
    let n_events = (event_count as usize).min(8);
    let mut events = Vec::with_capacity(n_events);
    for i in 0..n_events {
        let off = 20 + i * 5;
        let frame = rd_u32(data, off)?;
        let flags = data[off + 4];
        if frame <= num_frames {
            events.push(An2HeaderEvent { frame, flags });
        }
    }
    let mut trail_windows = Vec::new();
    for slot in 0u8..4 {
        let off = 60 + (slot as usize) * 4;
        let (s0, s1, e0, e1) = (data[off], data[off + 1], data[off + 2], data[off + 3]);
        if s0 != 0 || s1 != 0 || e0 != 0 || e1 != 0 {
            trail_windows.push(An2TrailWindow {
                slot,
                trail0_start: s0,
                trail1_start: s1,
                trail0_end: e0,
                trail1_end: e1,
            });
        }
    }

    let header = An2Header {
        version,
        total_node_count,
        num_frames,
        animated_bone_count,
        event_count,
        events,
        trail_windows,
    };

    let key_size = if version == 2 { 28usize } else { 40usize };
    let total_keys = (num_frames as usize)
        .checked_mul(animated_bone_count as usize)
        .ok_or(An2Error::UnexpectedEof {
            offset: AN2_HEADER_SIZE,
            need: usize::MAX,
            len: data.len(),
        })?;
    let payload_bytes = total_keys
        .checked_mul(key_size)
        .ok_or(An2Error::UnexpectedEof {
            offset: AN2_HEADER_SIZE,
            need: usize::MAX,
            len: data.len(),
        })?;
    let expected_end =
        AN2_HEADER_SIZE
            .checked_add(payload_bytes)
            .ok_or(An2Error::UnexpectedEof {
                offset: AN2_HEADER_SIZE,
                need: payload_bytes,
                len: data.len(),
            })?;
    if data.len() < expected_end {
        return Err(An2Error::UnexpectedEof {
            offset: AN2_HEADER_SIZE,
            need: payload_bytes,
            len: data.len(),
        });
    }
    if data.len() > expected_end {
        return Err(An2Error::TrailingBytes {
            offset: expected_end,
            remaining: data.len() - expected_end,
        });
    }

    let mut keys = Vec::with_capacity(total_keys);
    let mut normalized_quat_count = 0usize;
    let mut pos = AN2_HEADER_SIZE;

    for _ in 0..total_keys {
        let scale = if version == 3 {
            let s = [
                rd_f32(data, pos)?,
                rd_f32(data, pos + 4)?,
                rd_f32(data, pos + 8)?,
            ];
            pos += 12;
            s
        } else {
            [1.0, 1.0, 1.0]
        };
        let translation = [
            rd_f32(data, pos)?,
            rd_f32(data, pos + 4)?,
            rd_f32(data, pos + 8)?,
        ];
        pos += 12;
        let mut q = [
            rd_f32(data, pos)?,
            rd_f32(data, pos + 4)?,
            rd_f32(data, pos + 8)?,
            rd_f32(data, pos + 12)?,
        ];
        pos += 16;

        let qlen = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if (qlen - 1.0).abs() > 1e-3 {
            normalized_quat_count += 1;
        }
        if qlen > 1e-6 {
            for c in &mut q {
                *c /= qlen;
            }
        } else {
            q = [0.0, 0.0, 0.0, 1.0];
        }

        keys.push(An2Key {
            scale,
            translation,
            rotation_xyzw: q,
        });
    }

    Ok(An2File {
        header,
        keys,
        normalized_quat_count,
    })
}

/// Summary of one skeleton slot inside `Ani/An2Chunk.bin`.
#[derive(Debug, Clone, Serialize)]
pub struct An2ChunkSkeletonInfo {
    /// Index of this skeleton slot in the chunk.
    pub slot_index: usize,
    /// Number of bones declared for this slot.
    pub bone_count: u32,
    /// Number of nonempty animation clips in this slot.
    pub clip_count: usize,
    /// Sum of frame counts across the slot's clips.
    pub total_frames: u32,
    /// Whether the slot has a scale stream.
    pub has_scale: bool,
    /// Stored translation stream size in bytes.
    pub trans_bytes: u32,
    /// Stored scale stream size in bytes.
    pub scale_bytes: u32,
}

/// Parsed structural summary of `Ani/An2Chunk.bin`.
#[derive(Debug, Clone, Serialize)]
pub struct An2ChunkSummary {
    /// Number of skeleton slots parsed, including empty slots.
    pub total_slots: usize,
    /// Number of nonempty skeleton slots.
    pub active_skeletons: usize,
    /// Number of active slots without a scale stream.
    pub v2_skeletons: usize,
    /// Number of active slots with a scale stream.
    pub v3_skeletons: usize,
    /// Number of nonempty clips across all slots.
    pub total_clips: usize,
    /// Sum of clip frame counts across all slots.
    pub total_frames: u64,
    /// Number of source bytes consumed by the parser.
    pub bytes_consumed: usize,
    /// Per-slot summaries for active skeletons.
    pub skeletons: Vec<An2ChunkSkeletonInfo>,
}

/// Validates and indexes the entire `Ani/An2Chunk.bin` container (exact EOF check).
pub fn parse_an2_chunk_summary(data: &[u8]) -> Result<An2ChunkSummary, An2Error> {
    let mut off = 0usize;
    let mut total_slots = 0usize;
    let mut active_skeletons = 0usize;
    let mut v2_skeletons = 0usize;
    let mut v3_skeletons = 0usize;
    let mut total_clips = 0usize;
    let mut total_frames = 0u64;
    let mut skeletons = Vec::new();

    while off < data.len() {
        if off + AN2_CHUNK_SKEL_HEADER_SIZE > data.len() {
            return Err(An2Error::UnexpectedEof {
                offset: off,
                need: AN2_CHUNK_SKEL_HEADER_SIZE,
                len: data.len(),
            });
        }
        let bone_count = rd_u32(data, off)?;
        let mut clip_count = 0usize;
        let mut skel_frames = 0u32;
        for c in 0..256 {
            let fc = rd_u32(data, off + 4 + c * 4)?;
            if fc > 0 {
                clip_count += 1;
                skel_frames = skel_frames.saturating_add(fc);
            }
        }
        let trans_bytes = rd_u32(data, off + 22_532)?;
        let scale_bytes = rd_u32(data, off + 22_536)?;
        if !trans_bytes.is_multiple_of(12) {
            return Err(An2Error::InvalidChunkAlignment {
                offset: off + 22_532,
                trans_bytes,
            });
        }
        let rot_bytes =
            ((trans_bytes / 12) as usize)
                .checked_mul(16)
                .ok_or(An2Error::UnexpectedEof {
                    offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                    need: usize::MAX,
                    len: data.len(),
                })?;
        let rot_length_offset = off
            .checked_add(AN2_CHUNK_SKEL_HEADER_SIZE)
            .and_then(|v| v.checked_add(scale_bytes as usize))
            .and_then(|v| v.checked_add(trans_bytes as usize))
            .ok_or(An2Error::UnexpectedEof {
                offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                need: usize::MAX,
                len: data.len(),
            })?;
        if rot_length_offset
            .checked_add(4)
            .is_none_or(|v| v > data.len())
        {
            return Err(An2Error::UnexpectedEof {
                offset: rot_length_offset,
                need: 4,
                len: data.len(),
            });
        }
        let stored_rot_bytes = rd_u32(data, rot_length_offset)?;
        if stored_rot_bytes != rot_bytes as u32 {
            return Err(An2Error::InvalidChunkRotationLength {
                offset: rot_length_offset,
                stored: stored_rot_bytes,
                expected: rot_bytes as u32,
            });
        }
        let next_off = off
            .checked_add(AN2_CHUNK_SKEL_HEADER_SIZE)
            .and_then(|v| v.checked_add(scale_bytes as usize))
            .and_then(|v| v.checked_add(trans_bytes as usize))
            .and_then(|v| v.checked_add(4))
            .and_then(|v| v.checked_add(stored_rot_bytes as usize))
            .ok_or(An2Error::UnexpectedEof {
                offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                need: 4,
                len: data.len(),
            })?;
        if next_off > data.len() {
            return Err(An2Error::UnexpectedEof {
                offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                need: stored_rot_bytes as usize,
                len: data.len(),
            });
        }

        if bone_count > 0 {
            active_skeletons += 1;
            let has_scale = scale_bytes > 0;
            if has_scale {
                v3_skeletons += 1;
            } else {
                v2_skeletons += 1;
            }
            total_clips += clip_count;
            total_frames += skel_frames as u64;
            skeletons.push(An2ChunkSkeletonInfo {
                slot_index: total_slots,
                bone_count,
                clip_count,
                total_frames: skel_frames,
                has_scale,
                trans_bytes,
                scale_bytes,
            });
        }

        off = next_off;
        total_slots += 1;
    }

    Ok(An2ChunkSummary {
        total_slots,
        active_skeletons,
        v2_skeletons,
        v3_skeletons,
        total_clips,
        total_frames,
        bytes_consumed: off,
        skeletons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_an2(version: u32, nbones: u32, nframes: u32) -> Vec<u8> {
        let mut b = vec![0u8; AN2_HEADER_SIZE];
        b[0..4].copy_from_slice(&version.to_le_bytes());
        b[4..8].copy_from_slice(&nbones.to_le_bytes());
        b[8..12].copy_from_slice(&nframes.to_le_bytes());
        b[12..16].copy_from_slice(&nbones.to_le_bytes());
        b[16..20].copy_from_slice(&2u32.to_le_bytes()); // event_count = 2
                                                        // Event 0: frame=1, flags=0x20
        b[20..24].copy_from_slice(&1u32.to_le_bytes());
        b[24] = 0x20;
        // Event 1: frame=3, flags=0x08
        b[25..29].copy_from_slice(&3u32.to_le_bytes());
        b[29] = 0x08;
        // Trail window slot 0: trail0=[1..3], trail1=[0..0]
        b[60..64].copy_from_slice(&[1, 0, 3, 0]);
        for _ in 0..(nbones * nframes) {
            if version == 3 {
                for f in [1.0f32, 1.0, 1.0] {
                    b.extend_from_slice(&f.to_le_bytes());
                }
            }
            for f in [0.1f32, 0.2, 0.3] {
                b.extend_from_slice(&f.to_le_bytes());
            }
            for f in [0.0f32, 0.0, 0.0, 1.0] {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn parses_v2_and_v3_an2_and_events() {
        for ver in [2u32, 3] {
            let raw = build_synthetic_an2(ver, 3, 4);
            let parsed = parse_an2(&raw).expect("valid an2");
            assert_eq!(parsed.header.version, ver);
            assert_eq!(parsed.keys.len(), 12);
            assert_eq!(parsed.event_frames(), vec![1, 3]);
            assert_eq!(parsed.header.events.len(), 2);
            assert_eq!(
                parsed.header.events[0],
                An2HeaderEvent {
                    frame: 1,
                    flags: 0x20
                }
            );
            assert_eq!(
                parsed.header.events[1],
                An2HeaderEvent {
                    frame: 3,
                    flags: 0x08
                }
            );
            assert_eq!(
                parsed.header.trail_windows,
                vec![An2TrailWindow {
                    slot: 0,
                    trail0_start: 1,
                    trail1_start: 0,
                    trail0_end: 3,
                    trail1_end: 0,
                }]
            );
            assert_eq!(parsed.key(0, 0).expect("k0").scale, [1.0, 1.0, 1.0]);
            assert!(parsed.key(0, 3).is_none());
            assert!(parsed.key(4, 0).is_none());
        }
    }

    #[test]
    fn parses_synthetic_an2_chunk_and_rejects_bad_an2() {
        let mut chunk = vec![0u8; AN2_CHUNK_SKEL_HEADER_SIZE + 2 * 3 * 28 + 4];
        chunk[0..4].copy_from_slice(&2u32.to_le_bytes());
        chunk[4..8].copy_from_slice(&3u32.to_le_bytes());
        chunk[22_532..22_536].copy_from_slice(&(2u32 * 3 * 12).to_le_bytes());
        chunk[22_540 + 2 * 3 * 12..22_544 + 2 * 3 * 12]
            .copy_from_slice(&(2u32 * 3 * 16).to_le_bytes());
        let sum = parse_an2_chunk_summary(&chunk).expect("valid chunk");
        assert_eq!(sum.active_skeletons, 1);
        assert_eq!(sum.total_clips, 1);
        assert_eq!(sum.bytes_consumed, chunk.len());

        let mut bad_ver = build_synthetic_an2(2, 2, 2);
        bad_ver[0] = 99;
        assert!(matches!(
            parse_an2(&bad_ver),
            Err(An2Error::UnsupportedVersion { found: 99, .. })
        ));
    }
}
