//! Pure-Rust parser for Aika Online skeletal animations (`.an2` v2 & v3) and
//! consolidated animation cache (`Ani/An2Chunk.bin`).
//!
//! Layout (`[CONFIRMED]` on 100% of files across both official clients):
//! - `.an2` header: `76` bytes (`19 x u32`): `version` (`2` or `3`), `skeleton_bone_count`,
//!   `num_frames`, `animated_bone_count`, `event_count`, and `14` event/metadata words.
//! - `.an2` keyframes: `num_frames * animated_bone_count` frame-major records:
//!   - v2 (`28 B`): `translation[3]`, `rotation_xyzw[4]` (scale = `[1, 1, 1]`).
//!   - v3 (`40 B`): `scale[3]`, `translation[3]`, `rotation_xyzw[4]`.
//! - `An2Chunk.bin`: `skeleton_capacity` sequential skeleton blocks, each with a `22,544`-byte
//!   header (`u32 bone_count`, `u32 frames[256]`, event tables, `u32 trans_bytes @22532`,
//!   `u32 scale_bytes @22536`, `u32 unk_0x580C @22540`) followed by split-stream payload
//!   (`trans_bytes + (trans_bytes / 12) * 16 + scale_bytes`).
//!
//! No `unwrap()`, no `unsafe`. All errors carry byte offsets.

use aika_profile::VersionProfile;
use serde::Serialize;
use thiserror::Error;

/// Fixed `.an2` header size (`19 x u32 = 76` bytes).
pub const AN2_HEADER_SIZE: usize = 76;

/// Fixed per-skeleton header size in `Ani/An2Chunk.bin`.
pub const AN2_CHUNK_SKEL_HEADER_SIZE: usize = 22_544;

/// Default animation playback frame rate (`30.0` FPS, standard Direct3D / 3ds Max sampling).
pub const AN2_DEFAULT_FPS: f32 = 30.0;

#[derive(Debug, Error)]
pub enum An2Error {
    #[error("unexpected EOF at offset 0x{offset:X} (needed {need} bytes, file length {len})")]
    UnexpectedEof {
        offset: usize,
        need: usize,
        len: usize,
    },
    #[error("unsupported .an2 version {found} at offset 0x{offset:X}")]
    UnsupportedVersion { offset: usize, found: u32 },
    #[error("non-finite float in .an2 keyframe at offset 0x{offset:X}")]
    NonFiniteFloat { offset: usize },
    #[error("unexpected trailing data at offset 0x{offset:X} ({remaining} unconsumed bytes)")]
    TrailingBytes { offset: usize, remaining: usize },
    #[error("invalid An2Chunk.bin trans_bytes={trans_bytes} at offset 0x{offset:X} (must be multiple of 12)")]
    InvalidChunkAlignment { offset: usize, trans_bytes: u32 },
}

/// 76-byte `.an2` header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct An2Header {
    pub version: u32,
    pub skeleton_bone_count: u32,
    pub num_frames: u32,
    pub animated_bone_count: u32,
    pub event_count: u32,
    /// Raw event/metadata words at header offsets `0x14..0x4C` (`hdr[5..19]`).
    pub event_words: [u32; 14],
}

/// One raw D3D9 local-to-parent bone keyframe sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct An2Key {
    pub scale: [f32; 3],
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
}

/// Parsed `.an2` animation clip.
#[derive(Debug, Clone)]
pub struct An2File {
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
        self.keys.get(frame * nb + bone)
    }

    /// Extracts non-zero event trigger frames (`< num_frames`) from the header event words.
    pub fn event_frames(&self) -> Vec<u32> {
        let n = (self.header.event_count as usize).min(self.header.event_words.len());
        let mut out = Vec::new();
        for &w in &self.header.event_words[..n] {
            if w < self.header.num_frames {
                out.push(w);
            }
        }
        out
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
    let skeleton_bone_count = rd_u32(data, 4)?;
    let num_frames = rd_u32(data, 8)?;
    let animated_bone_count = rd_u32(data, 12)?;
    let event_count = rd_u32(data, 16)?;
    let mut event_words = [0u32; 14];
    for (i, slot) in event_words.iter_mut().enumerate() {
        *slot = rd_u32(data, 20 + i * 4)?;
    }

    let header = An2Header {
        version,
        skeleton_bone_count,
        num_frames,
        animated_bone_count,
        event_count,
        event_words,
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
    pub slot_index: usize,
    pub bone_count: u32,
    pub clip_count: usize,
    pub total_frames: u32,
    pub has_scale: bool,
    pub trans_bytes: u32,
    pub scale_bytes: u32,
}

/// Parsed structural summary of `Ani/An2Chunk.bin`.
#[derive(Debug, Clone, Serialize)]
pub struct An2ChunkSummary {
    pub total_slots: usize,
    pub active_skeletons: usize,
    pub v2_skeletons: usize,
    pub v3_skeletons: usize,
    pub total_clips: usize,
    pub total_frames: u64,
    pub bytes_consumed: usize,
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
        let payload = (trans_bytes as usize)
            .checked_add(rot_bytes)
            .and_then(|v| v.checked_add(scale_bytes as usize))
            .ok_or(An2Error::UnexpectedEof {
                offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                need: usize::MAX,
                len: data.len(),
            })?;
        let next_off = off
            .checked_add(AN2_CHUNK_SKEL_HEADER_SIZE)
            .and_then(|v| v.checked_add(payload))
            .ok_or(An2Error::UnexpectedEof {
                offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                need: payload,
                len: data.len(),
            })?;
        if next_off > data.len() {
            return Err(An2Error::UnexpectedEof {
                offset: off + AN2_CHUNK_SKEL_HEADER_SIZE,
                need: payload,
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
        let mut b = Vec::new();
        for w in [version, nbones, nframes, nbones, 1, 0, 16] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        while b.len() < AN2_HEADER_SIZE {
            b.extend_from_slice(&0u32.to_le_bytes());
        }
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
            assert_eq!(parsed.event_frames(), vec![0]);
            assert_eq!(parsed.key(0, 0).expect("k0").scale, [1.0, 1.0, 1.0]);
        }
    }

    #[test]
    fn parses_synthetic_an2_chunk_and_rejects_bad_an2() {
        let mut chunk = vec![0u8; AN2_CHUNK_SKEL_HEADER_SIZE + 2 * 3 * 28];
        chunk[0..4].copy_from_slice(&2u32.to_le_bytes());
        chunk[4..8].copy_from_slice(&3u32.to_le_bytes());
        chunk[22_532..22_536].copy_from_slice(&(2u32 * 3 * 12).to_le_bytes());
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
