//! Clean-room pure-Rust BC7 (BPTC / `DXGI_FORMAT_BC7_UNORM`) block decoder.
//!
//! Implements all 8 BC7 modes (0..=7) per the Direct3D 11 / Khronos Data Format
//! Specification: 1/2/3 subsets, 64 2-subset and 64 3-subset partition tables,
//! anchor index handling, P-bits (shared and per-endpoint), channel rotation,
//! index selection, and 2/3/4-bit interpolation weights. Zero `unsafe`, zero panics.

const W2: [u16; 4] = [0, 21, 43, 64];
const W3: [u16; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const W4: [u16; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// 2-subset partition table (64 patterns × 16 texels, values 0 or 1).
const PART2: [[u8; 16]; 64] = [
    [0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1],
    [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1],
    [0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1],
    [0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 1],
    [0, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 1, 0, 0, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 1, 0, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 1],
    [0, 0, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 1],
    [0, 0, 0, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1],
    [0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 0, 1, 1, 1, 1],
    [0, 1, 1, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 0],
    [0, 1, 1, 1, 0, 0, 1, 1, 0, 0, 0, 1, 0, 0, 0, 0],
    [0, 0, 1, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0, 1, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0],
    [0, 1, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 0, 1],
    [0, 0, 1, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0],
    [0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0],
    [0, 0, 1, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 1, 0, 0],
    [0, 0, 0, 1, 0, 1, 1, 1, 1, 1, 1, 0, 1, 0, 0, 0],
    [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0, 0, 1, 1, 1, 0],
    [0, 0, 1, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 1, 0, 0],
    [0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1],
    [0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1],
    [0, 1, 0, 1, 1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0],
    [0, 0, 1, 1, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0],
    [0, 0, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0],
    [0, 1, 0, 1, 0, 1, 0, 1, 1, 0, 1, 0, 1, 0, 1, 0],
    [0, 1, 1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 0, 1],
    [0, 1, 0, 1, 1, 0, 1, 0, 1, 0, 1, 0, 0, 1, 0, 1],
    [0, 1, 1, 1, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 1, 0],
    [0, 0, 0, 1, 0, 0, 1, 1, 1, 1, 0, 0, 1, 0, 0, 0],
    [0, 0, 1, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 1, 0, 0],
    [0, 0, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 1, 0, 0],
    [0, 1, 1, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 1, 1, 0],
    [0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0, 0, 0, 1, 1],
    [0, 1, 1, 0, 0, 1, 1, 0, 1, 0, 0, 1, 1, 0, 0, 1],
    [0, 0, 0, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0],
    [0, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0],
    [0, 0, 0, 0, 0, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0, 0],
    [0, 1, 1, 0, 1, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 1],
    [0, 0, 1, 1, 0, 1, 1, 0, 1, 1, 0, 0, 1, 0, 0, 1],
    [0, 1, 1, 0, 0, 0, 1, 1, 1, 0, 0, 1, 1, 1, 0, 0],
    [0, 0, 1, 1, 1, 0, 0, 1, 1, 1, 0, 0, 0, 1, 1, 0],
    [0, 1, 1, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 0, 0, 1],
    [0, 1, 1, 0, 0, 0, 1, 1, 0, 0, 1, 1, 1, 0, 0, 1],
    [0, 1, 1, 1, 1, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 1],
    [0, 0, 0, 1, 1, 0, 0, 0, 1, 1, 1, 0, 0, 1, 1, 1],
    [0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1],
    [0, 0, 1, 1, 0, 0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 0, 1, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1, 1, 1, 0],
    [0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 0, 1, 1, 1],
];

/// 3-subset partition table (64 patterns × 16 texels, values 0, 1, or 2).
const PART3: [[u8; 16]; 64] = [
    [0, 0, 1, 1, 0, 0, 1, 1, 0, 2, 2, 1, 2, 2, 2, 2],
    [0, 0, 0, 1, 0, 0, 1, 1, 2, 2, 1, 1, 2, 2, 2, 1],
    [0, 0, 0, 0, 2, 0, 0, 1, 2, 2, 1, 1, 2, 2, 1, 1],
    [0, 2, 2, 2, 0, 0, 2, 2, 0, 0, 1, 1, 0, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 2, 1, 1, 2, 2],
    [0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 2, 2, 0, 0, 2, 2],
    [0, 0, 2, 2, 0, 0, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 1, 1, 0, 0, 1, 1, 2, 2, 1, 1, 2, 2, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2],
    [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2],
    [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2],
    [0, 0, 1, 2, 0, 0, 1, 2, 0, 0, 1, 2, 0, 0, 1, 2],
    [0, 1, 1, 2, 0, 1, 1, 2, 0, 1, 1, 2, 0, 1, 1, 2],
    [0, 1, 2, 2, 0, 1, 2, 2, 0, 1, 2, 2, 0, 1, 2, 2],
    [0, 0, 1, 1, 0, 1, 1, 2, 1, 1, 2, 2, 1, 2, 2, 2],
    [0, 0, 1, 1, 2, 0, 0, 1, 2, 2, 0, 0, 2, 2, 2, 0],
    [0, 0, 0, 1, 0, 0, 1, 1, 0, 1, 1, 2, 1, 1, 2, 2],
    [0, 1, 1, 1, 0, 0, 1, 1, 2, 0, 0, 1, 2, 2, 0, 0],
    [0, 0, 0, 0, 1, 1, 2, 2, 1, 1, 2, 2, 1, 1, 2, 2],
    [0, 0, 2, 2, 0, 0, 2, 2, 0, 0, 2, 2, 1, 1, 1, 1],
    [0, 1, 1, 1, 0, 1, 1, 1, 0, 2, 2, 2, 0, 2, 2, 2],
    [0, 0, 0, 1, 0, 0, 0, 1, 2, 2, 2, 1, 2, 2, 2, 1],
    [0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 2, 2, 0, 1, 2, 2],
    [0, 0, 0, 0, 1, 1, 0, 0, 2, 2, 1, 0, 2, 2, 1, 0],
    [0, 1, 2, 2, 0, 1, 2, 2, 0, 0, 1, 1, 0, 0, 0, 0],
    [0, 0, 1, 2, 0, 0, 1, 2, 1, 1, 2, 2, 2, 2, 2, 2],
    [0, 1, 1, 0, 1, 2, 2, 1, 1, 2, 2, 1, 0, 1, 1, 0],
    [0, 0, 0, 0, 0, 1, 1, 0, 1, 2, 2, 1, 1, 2, 2, 1],
    [0, 0, 2, 2, 1, 1, 0, 2, 1, 1, 0, 2, 0, 0, 2, 2],
    [0, 1, 1, 0, 0, 1, 1, 0, 2, 0, 0, 2, 2, 2, 2, 2],
    [0, 0, 1, 1, 0, 1, 2, 2, 0, 1, 2, 2, 0, 0, 1, 1],
    [0, 0, 0, 0, 2, 0, 0, 0, 2, 2, 1, 1, 2, 2, 2, 1],
    [0, 0, 0, 0, 0, 0, 0, 2, 1, 1, 2, 2, 1, 2, 2, 2],
    [0, 2, 2, 2, 0, 0, 2, 2, 0, 0, 1, 2, 0, 0, 1, 1],
    [0, 0, 1, 1, 0, 0, 1, 2, 0, 0, 2, 2, 0, 2, 2, 2],
    [0, 1, 2, 0, 0, 1, 2, 0, 0, 1, 2, 0, 0, 1, 2, 0],
    [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 0, 0, 0, 0],
    [0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0],
    [0, 1, 2, 0, 2, 0, 1, 2, 1, 2, 0, 1, 0, 1, 2, 0],
    [0, 0, 1, 1, 2, 2, 0, 0, 1, 1, 2, 2, 0, 0, 1, 1],
    [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 0, 0, 0, 0, 1, 1],
    [0, 1, 0, 1, 0, 1, 0, 1, 2, 2, 2, 2, 2, 2, 2, 2],
    [0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 2, 1, 2, 1, 2, 1],
    [0, 0, 2, 2, 1, 1, 2, 2, 0, 0, 2, 2, 1, 1, 2, 2],
    [0, 0, 2, 2, 0, 0, 1, 1, 0, 0, 2, 2, 0, 0, 1, 1],
    [0, 2, 2, 0, 1, 2, 2, 1, 0, 2, 2, 0, 1, 2, 2, 1],
    [0, 1, 0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 0, 1, 0, 1],
    [0, 0, 0, 0, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1],
    [0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 2, 2, 2, 2],
    [0, 2, 2, 2, 0, 1, 1, 1, 0, 2, 2, 2, 0, 1, 1, 1],
    [0, 0, 0, 2, 1, 1, 1, 2, 0, 0, 0, 2, 1, 1, 1, 2],
    [0, 0, 0, 0, 2, 1, 1, 2, 2, 1, 1, 2, 2, 1, 1, 2],
    [0, 2, 2, 2, 0, 1, 1, 1, 0, 1, 1, 1, 0, 2, 2, 2],
    [0, 0, 0, 2, 1, 1, 1, 2, 1, 1, 1, 2, 0, 0, 0, 2],
    [0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 2, 2, 2, 2],
    [0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 1, 2, 2, 1, 1, 2],
    [0, 1, 1, 0, 0, 1, 1, 0, 2, 2, 2, 2, 2, 2, 2, 2],
    [0, 0, 2, 2, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 2, 2],
    [0, 0, 2, 2, 1, 1, 2, 2, 1, 1, 2, 2, 0, 0, 2, 2],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 1, 2],
    [0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1],
    [0, 2, 2, 2, 1, 2, 2, 2, 0, 2, 2, 2, 1, 2, 2, 2],
    [0, 1, 0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2],
    [0, 1, 1, 1, 2, 0, 1, 1, 2, 2, 0, 1, 2, 2, 2, 0],
];

const ANCHOR2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 2, 8, 2, 2, 8, 8, 15, 2, 8,
    2, 2, 8, 8, 2, 2, 15, 15, 6, 8, 2, 8, 15, 15, 2, 8, 2, 2, 2, 15, 15, 6, 6, 2, 6, 8, 15, 15, 2,
    2, 15, 15, 15, 15, 15, 2, 2, 15,
];

const ANCHOR3_1: [u8; 64] = [
    3, 3, 15, 15, 8, 3, 15, 15, 8, 8, 6, 6, 6, 5, 3, 3, 3, 3, 8, 15, 3, 3, 6, 10, 5, 8, 8, 6, 8, 5,
    15, 15, 8, 15, 3, 5, 6, 10, 8, 15, 15, 3, 15, 5, 15, 15, 15, 15, 3, 15, 5, 5, 5, 8, 5, 10, 5,
    10, 8, 13, 15, 12, 3, 3,
];

const ANCHOR3_2: [u8; 64] = [
    15, 8, 8, 3, 15, 15, 3, 8, 15, 15, 15, 15, 15, 15, 15, 8, 15, 8, 15, 3, 15, 8, 15, 8, 3, 15, 6,
    10, 15, 15, 10, 8, 15, 3, 15, 10, 10, 8, 9, 10, 6, 15, 8, 15, 3, 6, 6, 8, 15, 3, 15, 15, 15,
    15, 15, 15, 15, 15, 15, 15, 3, 15, 15, 8,
];

/// BC7 block mode parameters.
struct ModeInfo {
    /// Number of subsets.
    ns: usize, // number of subsets (1, 2, or 3)
    /// Number of partition bits.
    pb: usize, // partition bits (0, 4, or 6)
    /// Number of rotation bits.
    rb: usize, // rotation bits (0 or 2)
    /// Number of index-selection bits.
    isb: usize, // index selection bits (0 or 1)
    /// Number of color bits per channel.
    cb: usize, // color bits per channel
    /// Number of alpha bits per channel.
    ab: usize, // alpha bits per channel
    /// Number of per-endpoint p-bits.
    epb: usize, // per-endpoint p-bits (0 or 1)
    /// Number of shared p-bits per subset.
    spb: usize, // shared p-bits per subset (0 or 1)
    /// Number of primary index bits.
    ib: usize, // primary index bits
    /// Number of secondary index bits.
    ib2: usize, // secondary index bits
}

const MODES: [ModeInfo; 8] = [
    ModeInfo {
        ns: 3,
        pb: 4,
        rb: 0,
        isb: 0,
        cb: 4,
        ab: 0,
        epb: 1,
        spb: 0,
        ib: 3,
        ib2: 0,
    },
    ModeInfo {
        ns: 2,
        pb: 6,
        rb: 0,
        isb: 0,
        cb: 6,
        ab: 0,
        epb: 0,
        spb: 1,
        ib: 3,
        ib2: 0,
    },
    ModeInfo {
        ns: 3,
        pb: 6,
        rb: 0,
        isb: 0,
        cb: 5,
        ab: 0,
        epb: 0,
        spb: 0,
        ib: 2,
        ib2: 0,
    },
    ModeInfo {
        ns: 2,
        pb: 6,
        rb: 0,
        isb: 0,
        cb: 7,
        ab: 0,
        epb: 1,
        spb: 0,
        ib: 2,
        ib2: 0,
    },
    ModeInfo {
        ns: 1,
        pb: 0,
        rb: 2,
        isb: 1,
        cb: 5,
        ab: 6,
        epb: 0,
        spb: 0,
        ib: 2,
        ib2: 3,
    },
    ModeInfo {
        ns: 1,
        pb: 0,
        rb: 2,
        isb: 0,
        cb: 7,
        ab: 8,
        epb: 0,
        spb: 0,
        ib: 2,
        ib2: 2,
    },
    ModeInfo {
        ns: 1,
        pb: 0,
        rb: 0,
        isb: 0,
        cb: 7,
        ab: 7,
        epb: 1,
        spb: 0,
        ib: 4,
        ib2: 0,
    },
    ModeInfo {
        ns: 2,
        pb: 6,
        rb: 0,
        isb: 0,
        cb: 5,
        ab: 5,
        epb: 1,
        spb: 0,
        ib: 2,
        ib2: 0,
    },
];

/// Bit cursor used while decoding a BC7 block.
struct BitReader {
    /// Low 64 bits of the source block.
    lo: u64,
    /// High 64 bits of the source block.
    hi: u64,
    /// Current bit offset.
    pos: usize,
}

impl BitReader {
    fn new(block: &[u8; 16]) -> Self {
        let lo = u64::from_le_bytes([
            block[0], block[1], block[2], block[3], block[4], block[5], block[6], block[7],
        ]);
        let hi = u64::from_le_bytes([
            block[8], block[9], block[10], block[11], block[12], block[13], block[14], block[15],
        ]);
        Self { lo, hi, pos: 0 }
    }

    fn read(&mut self, n: usize) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut out = 0u32;
        for i in 0..n {
            let p = self.pos + i;
            let bit = if p < 64 {
                ((self.lo >> p) & 1) as u32
            } else if p < 128 {
                ((self.hi >> (p - 64)) & 1) as u32
            } else {
                0
            };
            out |= bit << i;
        }
        self.pos += n;
        out
    }
}

#[inline]
fn unquantize(val: u32, bits: usize) -> u8 {
    if bits >= 8 {
        return val as u8;
    }
    let shifted = val << (8 - bits);
    (shifted | (shifted >> bits)) as u8
}

#[inline]
fn interp(e0: u8, e1: u8, idx: usize, ibits: usize) -> u8 {
    let w = match ibits {
        2 => W2[idx & 3],
        3 => W3[idx & 7],
        4 => W4[idx & 15],
        _ => 0,
    };
    (((64 - w) * e0 as u16 + w * e1 as u16 + 32) >> 6) as u8
}

/// Decodes a single 16-byte BC7 block into 16 RGBA8 pixels (4×4 row-major).
pub fn decode_bc7_block(block: &[u8; 16]) -> [[u8; 4]; 16] {
    let mut br = BitReader::new(block);
    let mut mode = 0usize;
    while mode < 8 && br.read(1) == 0 {
        mode += 1;
    }
    if mode >= 8 {
        // Reserved mode -> transparent black per spec.
        return [[0, 0, 0, 0]; 16];
    }

    let m = &MODES[mode];
    let partition = br.read(m.pb) as usize;
    let rotation = br.read(m.rb);
    let idx_sel = br.read(m.isb);

    // Endpoints: [subset][0|1][r, g, b, a]
    let mut ep = [[[0u32; 4]; 2]; 3];
    for c in 0..3 {
        for sub in ep.iter_mut().take(m.ns) {
            sub[0][c] = br.read(m.cb);
            sub[1][c] = br.read(m.cb);
        }
    }
    if m.ab > 0 {
        for sub in ep.iter_mut().take(m.ns) {
            sub[0][3] = br.read(m.ab);
            sub[1][3] = br.read(m.ab);
        }
    }

    let mut cbits = m.cb;
    let mut abits = m.ab;
    if m.epb > 0 {
        for sub in ep.iter_mut().take(m.ns) {
            let p0 = br.read(1);
            let p1 = br.read(1);
            let [ep0, ep1] = sub;
            for (c0, c1) in ep0.iter_mut().zip(ep1.iter_mut()).take(3) {
                *c0 = (*c0 << 1) | p0;
                *c1 = (*c1 << 1) | p1;
            }
            if m.ab > 0 {
                ep0[3] = (ep0[3] << 1) | p0;
                ep1[3] = (ep1[3] << 1) | p1;
            }
        }
        cbits += 1;
        if m.ab > 0 {
            abits += 1;
        }
    } else if m.spb > 0 {
        for sub in ep.iter_mut().take(m.ns) {
            let p = br.read(1);
            let [ep0, ep1] = sub;
            for (c0, c1) in ep0.iter_mut().zip(ep1.iter_mut()).take(3) {
                *c0 = (*c0 << 1) | p;
                *c1 = (*c1 << 1) | p;
            }
        }
        cbits += 1;
    }

    let mut ep8 = [[[255u8; 4]; 2]; 3];
    for s in 0..m.ns {
        for e in 0..2 {
            for c in 0..3 {
                ep8[s][e][c] = unquantize(ep[s][e][c], cbits);
            }
            if abits > 0 {
                ep8[s][e][3] = unquantize(ep[s][e][3], abits);
            } else {
                ep8[s][e][3] = 255;
            }
        }
    }

    let mut idx1 = [0usize; 16];
    for (i, slot) in idx1.iter_mut().enumerate() {
        let is_anchor = i == 0
            || (m.ns == 2 && i == ANCHOR2[partition] as usize)
            || (m.ns == 3
                && (i == ANCHOR3_1[partition] as usize || i == ANCHOR3_2[partition] as usize));
        let bits = if is_anchor { m.ib - 1 } else { m.ib };
        *slot = br.read(bits) as usize;
    }

    let mut idx2 = [0usize; 16];
    if m.ib2 > 0 {
        for (i, slot) in idx2.iter_mut().enumerate() {
            let bits = if i == 0 { m.ib2 - 1 } else { m.ib2 };
            *slot = br.read(bits) as usize;
        }
    }

    let mut out = [[0u8; 4]; 16];
    for i in 0..16 {
        let subset = match m.ns {
            1 => 0,
            2 => PART2[partition][i] as usize,
            _ => PART3[partition][i] as usize,
        };
        let (ci, c_ib, ai, a_ib) = if m.ib2 == 0 {
            (idx1[i], m.ib, idx1[i], m.ib)
        } else if idx_sel == 0 {
            (idx1[i], m.ib, idx2[i], m.ib2)
        } else {
            (idx2[i], m.ib2, idx1[i], m.ib)
        };

        let mut px = [
            interp(ep8[subset][0][0], ep8[subset][1][0], ci, c_ib),
            interp(ep8[subset][0][1], ep8[subset][1][1], ci, c_ib),
            interp(ep8[subset][0][2], ep8[subset][1][2], ci, c_ib),
            if m.ab > 0 {
                interp(ep8[subset][0][3], ep8[subset][1][3], ai, a_ib)
            } else {
                255
            },
        ];

        match rotation {
            1 => px.swap(0, 3),
            2 => px.swap(1, 3),
            3 => px.swap(2, 3),
            _ => {}
        }
        out[i] = px;
    }
    out
}

/// Decodes a `width × height` BC7 surface into RGBA8.
pub fn decode_bc7_surface(width: usize, height: usize, data: &[u8]) -> Vec<u8> {
    let bx = width.div_ceil(4);
    let by = height.div_ceil(4);
    let mut out = vec![0u8; width * height * 4];
    for ty in 0..by {
        for tx in 0..bx {
            let boff = (ty * bx + tx) * 16;
            if boff + 16 > data.len() {
                break;
            }
            let mut blk = [0u8; 16];
            blk.copy_from_slice(&data[boff..boff + 16]);
            let pixels = decode_bc7_block(&blk);
            for py in 0..4 {
                let y = ty * 4 + py;
                if y >= height {
                    continue;
                }
                for px in 0..4 {
                    let x = tx * 4 + px;
                    if x >= width {
                        continue;
                    }
                    let dst = (y * width + x) * 4;
                    out[dst..dst + 4].copy_from_slice(&pixels[py * 4 + px]);
                }
            }
        }
    }
    out
}
