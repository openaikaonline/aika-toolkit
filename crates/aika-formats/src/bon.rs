//! Pure-Rust parser for Aika Online skeleton hierarchy (`.bon`) files.
//!
//! Layout (`[CONFIRMED]`): flat array of 8-byte `(i32 parent_id, i32 bone_id)` pairs.
//! Standard roots use `parent_id < 0` (`-1` or `-2`); two observed monster skeletons
//! (`MT07.bon`, `MT08.bon`) use a self-parented root (`parent_id == bone_id == 0`).
//!
//! No `unwrap()`, no `unsafe`. All errors carry byte offsets.

use serde::Serialize;
use thiserror::Error;

/// Fixed record size of one `.bon` hierarchy entry (`i32 parent_id + i32 bone_id`).
pub const BON_RECORD_SIZE: usize = 8;

/// Errors encountered while parsing skeleton files.
#[derive(Debug, Error)]
pub enum BonError {
    /// Error message: `empty .bon file at offset 0x0`.
    #[error("empty .bon file at offset 0x0")]
    EmptyFile,
    /// Error message: `invalid .bon file length {len} (must be a multiple of 8 bytes)`.
    #[error("invalid .bon file length {len} (must be a multiple of 8 bytes)")]
    SizeMismatch {
        /// Length of the input in bytes.
        len: usize,
    },
    /// Error message: `bone hierarchy cycle detected involving bone index {bone_index} at offset 0x{offset:X}`.
    #[error(
        "bone hierarchy cycle detected involving bone index {bone_index} at offset 0x{offset:X}"
    )]
    CycleDetected {
        /// Index of the affected bone.
        bone_index: usize,
        /// Byte offset associated with the error.
        offset: usize,
    },
    /// Error message: `bone {bone_index} at offset 0x{offset:X} references out-of-range parent {parent_id} (bone count {bone_count})`.
    #[error(
        "bone {bone_index} at offset 0x{offset:X} references out-of-range parent {parent_id} (bone count {bone_count})"
    )]
    InvalidParent {
        /// Index of the affected bone.
        bone_index: usize,
        /// Byte offset associated with the error.
        offset: usize,
        /// Parent identifier found in the input.
        parent_id: i32,
        /// Number of bones available.
        bone_count: usize,
    },
}

/// One bone node entry in a `.bon` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BonEntry {
    /// Parent identifier exactly as stored in the source record.
    pub raw_parent_id: i32,
    /// Bone identifier stored in the source record.
    pub bone_id: i32,
    /// Resolved parent index in `0..bones.len()`, or `None` for root bones.
    pub parent_index: Option<usize>,
}

/// Parsed `.bon` skeleton hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BonFile {
    /// Bone records in source order.
    pub bones: Vec<BonEntry>,
    /// Indices of root bones in `bones`.
    pub root_indices: Vec<usize>,
    /// Whether the file contains a self-parented root.
    pub has_self_parent_root: bool,
}

/// Parses a `.bon` skeleton hierarchy and validates acyclicity and parent bounds.
pub fn parse_bon(data: &[u8]) -> Result<BonFile, BonError> {
    if data.is_empty() {
        return Err(BonError::EmptyFile);
    }
    if !data.len().is_multiple_of(BON_RECORD_SIZE) {
        return Err(BonError::SizeMismatch { len: data.len() });
    }
    let count = data.len() / BON_RECORD_SIZE;
    let mut bones = Vec::with_capacity(count);
    let mut root_indices = Vec::new();
    let mut has_self_parent_root = false;

    for i in 0..count {
        let off = i * BON_RECORD_SIZE;
        let raw_parent_id =
            i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
        let bone_id =
            i32::from_le_bytes([data[off + 4], data[off + 5], data[off + 6], data[off + 7]]);
        let parent_index = if raw_parent_id < 0 {
            root_indices.push(i);
            None
        } else if raw_parent_id == bone_id && raw_parent_id as usize == i {
            has_self_parent_root = true;
            root_indices.push(i);
            None
        } else {
            let pidx = raw_parent_id as usize;
            if pidx >= count {
                return Err(BonError::InvalidParent {
                    bone_index: i,
                    offset: off,
                    parent_id: raw_parent_id,
                    bone_count: count,
                });
            }
            Some(pidx)
        };
        bones.push(BonEntry {
            raw_parent_id,
            bone_id,
            parent_index,
        });
    }

    // Cycle detection (3-color DFS / parent walk: max depth <= count).
    for start in 0..count {
        let mut cur = bones[start].parent_index;
        let mut steps = 0usize;
        while let Some(p) = cur {
            steps += 1;
            if p == start || steps > count {
                return Err(BonError::CycleDetected {
                    bone_index: start,
                    offset: start * BON_RECORD_SIZE,
                });
            }
            cur = bones[p].parent_index;
        }
    }

    Ok(BonFile {
        bones,
        root_indices,
        has_self_parent_root,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_bon(pairs: &[(i32, i32)]) -> Vec<u8> {
        let mut out = Vec::with_capacity(pairs.len() * 8);
        for &(p, b) in pairs {
            out.extend_from_slice(&p.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        out
    }

    #[test]
    fn parses_standard_and_self_parent_and_multi_root_skeletons() {
        let std_bon = parse_bon(&encode_bon(&[(-1, 0), (0, 1), (1, 2), (0, 3)])).expect("std");
        assert_eq!(std_bon.root_indices, vec![0]);
        assert!(!std_bon.has_self_parent_root);

        let self_bon = parse_bon(&encode_bon(&[(0, 0), (0, 1), (1, 2)])).expect("self");
        assert_eq!(self_bon.root_indices, vec![0]);
        assert!(self_bon.has_self_parent_root);

        let multi = parse_bon(&encode_bon(&[(-2, 0), (0, 1), (-2, 2)])).expect("multi");
        assert_eq!(multi.root_indices, vec![0, 2]);
    }

    #[test]
    fn rejects_cycles_out_of_range_parents_and_bad_sizes() {
        assert!(matches!(parse_bon(&[]), Err(BonError::EmptyFile)));
        assert!(matches!(
            parse_bon(&[0u8; 5]),
            Err(BonError::SizeMismatch { len: 5 })
        ));
        assert!(matches!(
            parse_bon(&encode_bon(&[(1, 0), (0, 1)])),
            Err(BonError::CycleDetected { .. })
        ));
        assert!(matches!(
            parse_bon(&encode_bon(&[(-1, 0), (99, 1)])),
            Err(BonError::InvalidParent { parent_id: 99, .. })
        ));
    }
}
