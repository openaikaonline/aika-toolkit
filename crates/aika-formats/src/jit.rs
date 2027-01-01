//! Pure-Rust JoyImpact Texture (`.jit`) parser and decoder.
//!
//! Supported variants:
//! - `JT31`, `JT41`: 12-byte header (`magic + u32 width + u32 height`) + BC1 (DXT1) blocks.
//! - `JT33`: 12-byte header + BC2 (DXT3) blocks.
//! - `JT35`/`JT45`: 12-byte header + BC3 (DXT5) blocks.
//! - `JT20`: 4-byte magic (`"JT20"`) + TGA stream without the 18-byte footer
//!   (uncompressed true-color type 2 and RLE true-color type 10, 24/32-bit BGR/BGRA).
//!
//! Non-standard headers reported explicitly via [`JitError`]:
//! - `JT30`: 12-byte header + 20-byte `DDS_HEADER_DXT10` (e.g. `DXGI_FORMAT_BC7_UNORM = 98`).
//! - Unknown magic bytes: rejected cleanly without panicking.

use serde::Serialize;
use std::borrow::Cow;
use thiserror::Error;

/// Known `.jit` header variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum JitVariant {
    /// `JT31` header with BC1-compressed pixels.
    Jt31,
    /// `JT41` header with BC1-compressed pixels.
    Jt41,
    /// `JT33` header with BC2-compressed pixels.
    Jt33,
    /// `JT35` header with BC3-compressed pixels.
    Jt35,
    /// `JT45` header with BC3-compressed pixels.
    Jt45,
    /// `JT20` header followed by a TGA image stream.
    Jt20,
    /// `JT30` header followed by a DX10 extension and texture payload.
    Jt30Dx10,
}

impl JitVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            JitVariant::Jt31 => "JT31",
            JitVariant::Jt41 => "JT41",
            JitVariant::Jt33 => "JT33",
            JitVariant::Jt35 => "JT35",
            JitVariant::Jt45 => "JT45",
            JitVariant::Jt20 => "JT20",
            JitVariant::Jt30Dx10 => "JT30",
        }
    }

    pub fn codec_label(self) -> &'static str {
        match self {
            JitVariant::Jt31 | JitVariant::Jt41 => "BC1 (DXT1)",
            JitVariant::Jt33 => "BC2 (DXT3)",
            JitVariant::Jt35 | JitVariant::Jt45 => "BC3 (DXT5)",
            JitVariant::Jt20 => "TGA (JT20)",
            JitVariant::Jt30Dx10 => "DX10 (BC7/DXGI)",
        }
    }
}

/// Parsed `.jit` metadata header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JitHeader {
    /// Recognized JIT header and encoding variant.
    pub variant: JitVariant,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// For BCn variants, true when payload size exceeds `mip0` (contains mipmap levels).
    pub has_extra_mips: bool,
    /// For `JT20`, bits per pixel in the embedded TGA header (24 or 32).
    pub tga_bpp: Option<u8>,
    /// For `JT20`, true when TGA image type is 10 (RLE true-color).
    pub tga_rle: bool,
    /// For `JT20`, number of missing pixel bytes supplied from the prefix of the
    /// literal 18-byte TGA footer when the source payload is short.
    pub truncated_tail_bytes: usize,
    /// For `JT30`, the `DXGI_FORMAT` value from the embedded 20-byte `DDS_HEADER_DXT10`.
    pub dxgi_format: Option<u32>,
}

/// Decoded RGBA8 image produced from a `.jit` buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedJit {
    /// Parsed metadata for the decoded image.
    pub header: JitHeader,
    /// Tightly packed `width * height * 4` RGBA8 pixels, top-to-bottom, left-to-right.
    pub rgba: Vec<u8>,
}

/// Errors encountered while parsing or decoding texture files.
#[derive(Debug, Error)]
pub enum JitError {
    /// Error message: `truncated .jit header: expected >= {expected} B, got {actual} B`.
    #[error("truncated .jit header: expected >= {expected} B, got {actual} B")]
    TruncatedHeader {
        /// Expected value.
        expected: usize,
        /// Actual value encountered.
        actual: usize,
    },

    /// Error message: `corrupt .jit header (source file damaged): magic {0:02X?}`.
    #[error("corrupt .jit header (source file damaged): magic {0:02X?}")]
    CorruptHeader(
        /// Damaged magic bytes.
        [u8; 4],
    ),

    /// Error message: `unsupported .jit magic: {0:02X?}`.
    #[error("unsupported .jit magic: {0:02X?}")]
    UnsupportedMagic(
        /// Unrecognized magic bytes.
        [u8; 4],
    ),

    /// Error message: `JT30 variant (DDS DX10, DXGI_FORMAT={dxgi_format}, {width}x{height}) is not yet supported`.
    #[error(
        "JT30 variant (DDS DX10, DXGI_FORMAT={dxgi_format}, {width}x{height}) is not yet supported"
    )]
    UnsupportedDx10 {
        /// DXGI format value in the source header.
        dxgi_format: u32,
        /// Source image width in pixels.
        width: u32,
        /// Source image height in pixels.
        height: u32,
    },

    /// Error message: `invalid .jit dimensions: {width}x{height}`.
    #[error("invalid .jit dimensions: {width}x{height}")]
    InvalidDimensions {
        /// Source image width in pixels.
        width: u32,
        /// Source image height in pixels.
        height: u32,
    },

    /// Error message: `truncated .jit payload: expected >= {expected} B, got {actual} B`.
    #[error("truncated .jit payload: expected >= {expected} B, got {actual} B")]
    TruncatedPayload {
        /// Expected value.
        expected: usize,
        /// Actual value encountered.
        actual: usize,
    },

    /// Error message: `invalid TGA stream in JT20: {0}`.
    #[error("invalid TGA stream in JT20: {0}")]
    InvalidTga(
        /// Description of the invalid TGA stream.
        String,
    ),
}

/// Decodes a `.jit` byte buffer into tightly packed RGBA8 pixels.
pub fn decode_jit(data: &[u8]) -> Result<DecodedJit, JitError> {
    if data.len() < 4 {
        return Err(JitError::TruncatedHeader {
            expected: 4,
            actual: data.len(),
        });
    }
    let magic: [u8; 4] = [data[0], data[1], data[2], data[3]];

    match &magic {
        b"JT31" => decode_bcn(data, JitVariant::Jt31, BcKind::Bc1),
        b"JT41" => decode_bcn(data, JitVariant::Jt41, BcKind::Bc1),
        b"JT33" => decode_bcn(data, JitVariant::Jt33, BcKind::Bc2),
        b"JT35" => decode_bcn(data, JitVariant::Jt35, BcKind::Bc3),
        b"JT45" => decode_bcn(data, JitVariant::Jt45, BcKind::Bc3),
        b"JT20" => decode_jt20_tga(data),
        b"JT30" => decode_jt30_dx10(data),
        b"JT3\0" => Err(JitError::CorruptHeader(magic)),
        _ => Err(JitError::UnsupportedMagic(magic)),
    }
}

fn decode_jt30_dx10(data: &[u8]) -> Result<DecodedJit, JitError> {
    if data.len() < 32 {
        return Err(JitError::TruncatedHeader {
            expected: 32,
            actual: data.len(),
        });
    }
    let width = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let height = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    let dxgi_format = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return Err(JitError::InvalidDimensions { width, height });
    }
    // DXGI_FORMAT_BC7_UNORM = 98, DXGI_FORMAT_BC7_UNORM_SRGB = 99
    if dxgi_format != 98 && dxgi_format != 99 {
        return Err(JitError::UnsupportedDx10 {
            dxgi_format,
            width,
            height,
        });
    }
    let bx = (width as usize).div_ceil(4);
    let by = (height as usize).div_ceil(4);
    let mip0_bytes = bx * by * 16;
    let payload = &data[32..];
    if payload.len() < mip0_bytes {
        return Err(JitError::TruncatedPayload {
            expected: 32 + mip0_bytes,
            actual: data.len(),
        });
    }
    let rgba =
        crate::bc7::decode_bc7_surface(width as usize, height as usize, &payload[..mip0_bytes]);
    Ok(DecodedJit {
        header: JitHeader {
            variant: JitVariant::Jt30Dx10,
            width,
            height,
            has_extra_mips: payload.len() > mip0_bytes,
            tga_bpp: None,
            tga_rle: false,
            truncated_tail_bytes: 0,
            dxgi_format: Some(dxgi_format),
        },
        rgba,
    })
}

/// Block-compression codec selected for texture decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BcKind {
    /// BC1 block compression.
    Bc1,
    /// BC2 block compression.
    Bc2,
    /// BC3 block compression.
    Bc3,
}

fn decode_bcn(data: &[u8], variant: JitVariant, kind: BcKind) -> Result<DecodedJit, JitError> {
    if data.len() < 12 {
        return Err(JitError::TruncatedHeader {
            expected: 12,
            actual: data.len(),
        });
    }
    let width = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let height = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return Err(JitError::InvalidDimensions { width, height });
    }

    let blocks_w = width.div_ceil(4) as usize;
    let blocks_h = height.div_ceil(4) as usize;
    let block_bytes = match kind {
        BcKind::Bc1 => 8usize,
        BcKind::Bc2 | BcKind::Bc3 => 16usize,
    };
    let mip0_bytes = blocks_w
        .checked_mul(blocks_h)
        .and_then(|n| n.checked_mul(block_bytes))
        .ok_or(JitError::InvalidDimensions { width, height })?;

    let payload = &data[12..];
    if payload.len() < mip0_bytes {
        return Err(JitError::TruncatedPayload {
            expected: mip0_bytes,
            actual: payload.len(),
        });
    }

    let w = width as usize;
    let h = height as usize;
    let mut rgba = vec![0u8; w * h * 4];
    let mut off = 0usize;

    for by in 0..blocks_h {
        for bx in 0..blocks_w {
            let block = &payload[off..off + block_bytes];
            off += block_bytes;

            let pixels = match kind {
                BcKind::Bc1 => decode_bc1_block(block),
                BcKind::Bc2 => decode_bc2_block(block),
                BcKind::Bc3 => decode_bc3_block(block),
            };

            for py in 0..4 {
                let y = by * 4 + py;
                if y >= h {
                    continue;
                }
                for px in 0..4 {
                    let x = bx * 4 + px;
                    if x >= w {
                        continue;
                    }
                    let dst = (y * w + x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&pixels[py * 4 + px]);
                }
            }
        }
    }

    Ok(DecodedJit {
        header: JitHeader {
            variant,
            width,
            height,
            has_extra_mips: payload.len() > mip0_bytes,
            tga_bpp: None,
            tga_rle: false,
            truncated_tail_bytes: 0,
            dxgi_format: None,
        },
        rgba,
    })
}

/// Expands RGB565 to RGB888 using exact top-bit replication (`(v << 3) | (v >> 2)` for 5-bit
/// channels and `(v << 2) | (v >> 4)` for 6-bit green).
#[inline]
fn unpack_rgb565(c: u16) -> [u8; 3] {
    let r5 = ((c >> 11) & 0x1F) as u8;
    let g6 = ((c >> 5) & 0x3F) as u8;
    let b5 = (c & 0x1F) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

#[inline]
fn lerp_third(a: u8, b: u8) -> u8 {
    ((2u16 * a as u16 + b as u16) / 3) as u8
}

#[inline]
fn lerp_half(a: u8, b: u8) -> u8 {
    ((a as u16 + b as u16) / 2) as u8
}

/// Decodes an 8-byte BC1 (DXT1) block into 16 RGBA8 pixels (row-major 4x4).
fn decode_bc1_block(block: &[u8]) -> [[u8; 4]; 16] {
    let c0_raw = u16::from_le_bytes([block[0], block[1]]);
    let c1_raw = u16::from_le_bytes([block[2], block[3]]);
    let c0 = unpack_rgb565(c0_raw);
    let c1 = unpack_rgb565(c1_raw);

    let palette: [[u8; 4]; 4] = if c0_raw > c1_raw {
        [
            [c0[0], c0[1], c0[2], 255],
            [c1[0], c1[1], c1[2], 255],
            [
                lerp_third(c0[0], c1[0]),
                lerp_third(c0[1], c1[1]),
                lerp_third(c0[2], c1[2]),
                255,
            ],
            [
                lerp_third(c1[0], c0[0]),
                lerp_third(c1[1], c0[1]),
                lerp_third(c1[2], c0[2]),
                255,
            ],
        ]
    } else {
        [
            [c0[0], c0[1], c0[2], 255],
            [c1[0], c1[1], c1[2], 255],
            [
                lerp_half(c0[0], c1[0]),
                lerp_half(c0[1], c1[1]),
                lerp_half(c0[2], c1[2]),
                255,
            ],
            [0, 0, 0, 0],
        ]
    };

    let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    let mut out = [[0u8; 4]; 16];
    for (i, px) in out.iter_mut().enumerate() {
        let code = ((indices >> (2 * i)) & 0x03) as usize;
        *px = palette[code];
    }
    out
}

/// Decodes the 8-byte RGB portion of BC2/BC3 (always uses 4-color opaque mode).
fn decode_bc_color_4mode(block: &[u8]) -> [[u8; 3]; 16] {
    let c0 = unpack_rgb565(u16::from_le_bytes([block[0], block[1]]));
    let c1 = unpack_rgb565(u16::from_le_bytes([block[2], block[3]]));
    let palette: [[u8; 3]; 4] = [
        c0,
        c1,
        [
            lerp_third(c0[0], c1[0]),
            lerp_third(c0[1], c1[1]),
            lerp_third(c0[2], c1[2]),
        ],
        [
            lerp_third(c1[0], c0[0]),
            lerp_third(c1[1], c0[1]),
            lerp_third(c1[2], c0[2]),
        ],
    ];
    let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    let mut out = [[0u8; 3]; 16];
    for (i, px) in out.iter_mut().enumerate() {
        let code = ((indices >> (2 * i)) & 0x03) as usize;
        *px = palette[code];
    }
    out
}

/// Decodes a 16-byte BC2 (DXT3) block: 8B explicit 4-bit alpha + 8B 4-color RGB.
fn decode_bc2_block(block: &[u8]) -> [[u8; 4]; 16] {
    let colors = decode_bc_color_4mode(&block[8..16]);
    let mut out = [[0u8; 4]; 16];
    for i in 0..16 {
        let byte = block[i / 2];
        let a4 = if i % 2 == 0 { byte & 0x0F } else { byte >> 4 };
        let a8 = (a4 << 4) | a4;
        out[i] = [colors[i][0], colors[i][1], colors[i][2], a8];
    }
    out
}

/// Decodes a 16-byte BC3 (DXT5) block: 8B interpolated alpha + 8B 4-color RGB.
fn decode_bc3_block(block: &[u8]) -> [[u8; 4]; 16] {
    let a0 = block[0] as u16;
    let a1 = block[1] as u16;
    let mut alpha_lut = [0u8; 8];
    alpha_lut[0] = block[0];
    alpha_lut[1] = block[1];
    if a0 > a1 {
        for k in 1..=6 {
            alpha_lut[k + 1] = (((7 - k as u16) * a0 + (k as u16) * a1) / 7) as u8;
        }
    } else {
        for k in 1..=4 {
            alpha_lut[k + 1] = (((5 - k as u16) * a0 + (k as u16) * a1) / 5) as u8;
        }
        alpha_lut[6] = 0;
        alpha_lut[7] = 255;
    }

    let mut bits: u64 = 0;
    for i in 0..6 {
        bits |= (block[2 + i] as u64) << (8 * i);
    }

    let colors = decode_bc_color_4mode(&block[8..16]);
    let mut out = [[0u8; 4]; 16];
    for i in 0..16 {
        let a_idx = ((bits >> (3 * i)) & 0x07) as usize;
        out[i] = [colors[i][0], colors[i][1], colors[i][2], alpha_lut[a_idx]];
    }
    out
}

/// Decodes a `JT20` file: 4-byte `"JT20"` magic followed by a TGA image without the 18-byte footer.
fn decode_jt20_tga(data: &[u8]) -> Result<DecodedJit, JitError> {
    if data.len() < 4 + 18 {
        return Err(JitError::TruncatedHeader {
            expected: 22,
            actual: data.len(),
        });
    }
    let tga = &data[4..];
    let id_len = tga[0] as usize;
    let color_map_type = tga[1];
    let image_type = tga[2];
    let width = u16::from_le_bytes([tga[12], tga[13]]) as u32;
    let height = u16::from_le_bytes([tga[14], tga[15]]) as u32;
    let bpp = tga[16];
    let descriptor = tga[17];

    if color_map_type != 0 {
        return Err(JitError::InvalidTga(format!(
            "unsupported color_map_type={color_map_type}"
        )));
    }
    if image_type != 2 && image_type != 10 {
        return Err(JitError::InvalidTga(format!(
            "unsupported image_type={image_type} (expected 2 or 10)"
        )));
    }
    if bpp != 24 && bpp != 32 {
        return Err(JitError::InvalidTga(format!(
            "unsupported bpp={bpp} (expected 24 or 32)"
        )));
    }
    if width == 0 || height == 0 {
        return Err(JitError::InvalidDimensions { width, height });
    }

    let bytes_per_pixel = (bpp / 8) as usize;
    let pixel_start = 18 + id_len;
    if tga.len() < pixel_start {
        return Err(JitError::TruncatedHeader {
            expected: 4 + pixel_start,
            actual: data.len(),
        });
    }
    let stream = &tga[pixel_start..];
    let w = width as usize;
    let h = height as usize;
    if w > 16_384 || h > 16_384 {
        return Err(JitError::InvalidDimensions { width, height });
    }
    let total_pixels = w * h;

    let mut raw_pixels = Vec::with_capacity(total_pixels * 4);
    let mut truncated_tail_bytes = 0usize;
    if image_type == 2 {
        let needed = total_pixels * bytes_per_pixel;
        let effective_stream: Cow<'_, [u8]> = if stream.len() >= needed {
            Cow::Borrowed(&stream[..needed])
        } else if needed - stream.len() <= 18 {
            // Replicates client loader behavior that appends an 18-byte TGA footer before decoding.
            // Some official assets are 2 bytes short because their original TGA had a 16-byte footer
            // and the asset converter stripped 18 bytes unconditionally.
            truncated_tail_bytes = needed - stream.len();
            let mut padded = Vec::with_capacity(needed);
            padded.extend_from_slice(stream);
            // The client appends the literal TGA 2.0 footer; the missing tail bytes
            // are therefore its prefix, not zeroes.
            padded.extend_from_slice(&b"TRUEVISION-XFILE.\0"[..truncated_tail_bytes]);
            Cow::Owned(padded)
        } else {
            return Err(JitError::TruncatedPayload {
                expected: needed,
                actual: stream.len(),
            });
        };
        for chunk in effective_stream.chunks_exact(bytes_per_pixel) {
            let b = chunk[0];
            let g = chunk[1];
            let r = chunk[2];
            let a = if bytes_per_pixel == 4 { chunk[3] } else { 255 };
            raw_pixels.extend_from_slice(&[r, g, b, a]);
        }
    } else {
        // TGA type 10: RLE-compressed true-color
        let mut pos = 0usize;
        let mut decoded = 0usize;
        while decoded < total_pixels {
            if pos >= stream.len() {
                return Err(JitError::TruncatedPayload {
                    expected: total_pixels * bytes_per_pixel,
                    actual: stream.len(),
                });
            }
            let packet = stream[pos];
            pos += 1;
            let run_len = ((packet & 0x7F) as usize) + 1;
            if decoded + run_len > total_pixels {
                return Err(JitError::InvalidTga(format!(
                    "RLE overflow: decoded={decoded} + run={run_len} > {total_pixels}"
                )));
            }
            if (packet & 0x80) != 0 {
                if pos + bytes_per_pixel > stream.len() {
                    return Err(JitError::TruncatedPayload {
                        expected: pos + bytes_per_pixel,
                        actual: stream.len(),
                    });
                }
                let b = stream[pos];
                let g = stream[pos + 1];
                let r = stream[pos + 2];
                let a = if bytes_per_pixel == 4 {
                    stream[pos + 3]
                } else {
                    255
                };
                pos += bytes_per_pixel;
                for _ in 0..run_len {
                    raw_pixels.extend_from_slice(&[r, g, b, a]);
                }
            } else {
                let raw_bytes = run_len * bytes_per_pixel;
                if pos + raw_bytes > stream.len() {
                    return Err(JitError::TruncatedPayload {
                        expected: pos + raw_bytes,
                        actual: stream.len(),
                    });
                }
                for chunk in stream[pos..pos + raw_bytes].chunks_exact(bytes_per_pixel) {
                    let b = chunk[0];
                    let g = chunk[1];
                    let r = chunk[2];
                    let a = if bytes_per_pixel == 4 { chunk[3] } else { 255 };
                    raw_pixels.extend_from_slice(&[r, g, b, a]);
                }
                pos += raw_bytes;
            }
            decoded += run_len;
        }
    }

    let origin_top = (descriptor & 0x20) != 0;
    let origin_right = (descriptor & 0x10) != 0;

    let rgba = if origin_top && !origin_right {
        raw_pixels
    } else {
        let mut flipped = vec![0u8; total_pixels * 4];
        for src_y in 0..h {
            let dst_y = if origin_top { src_y } else { h - 1 - src_y };
            for src_x in 0..w {
                let dst_x = if origin_right { w - 1 - src_x } else { src_x };
                let s = (src_y * w + src_x) * 4;
                let d = (dst_y * w + dst_x) * 4;
                flipped[d..d + 4].copy_from_slice(&raw_pixels[s..s + 4]);
            }
        }
        flipped
    };

    Ok(DecodedJit {
        header: JitHeader {
            variant: JitVariant::Jt20,
            width,
            height,
            has_extra_mips: false,
            tga_bpp: Some(bpp),
            tga_rle: image_type == 10,
            truncated_tail_bytes,
            dxgi_format: None,
        },
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bc1_opaque_and_transparent_modes() {
        // 4x4 BC1 block with c0=0xF800 (pure red) > c1=0x001F (pure blue) -> 4-color opaque mode
        let mut opaque = Vec::new();
        opaque.extend_from_slice(b"JT31");
        opaque.extend_from_slice(&4u32.to_le_bytes());
        opaque.extend_from_slice(&4u32.to_le_bytes());
        opaque.extend_from_slice(&0xF800u16.to_le_bytes());
        opaque.extend_from_slice(&0x001Fu16.to_le_bytes());
        // pixel 0 -> 0 (red), pixel 1 -> 1 (blue), pixel 2 -> 2 (2/3 red + 1/3 blue), pixel 3 -> 3
        opaque.extend_from_slice(&0b11_10_01_00u32.to_le_bytes());

        let dec = decode_jit(&opaque).expect("bc1 opaque");
        assert_eq!(dec.header.variant, JitVariant::Jt31);
        assert_eq!(&dec.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&dec.rgba[4..8], &[0, 0, 255, 255]);
        assert_eq!(&dec.rgba[8..12], &[170, 0, 85, 255]);
        assert_eq!(&dec.rgba[12..16], &[85, 0, 170, 255]);

        // 1-bit alpha mode when c0 <= c1: idx 3 must be transparent black
        let mut alpha1 = Vec::new();
        alpha1.extend_from_slice(b"JT41");
        alpha1.extend_from_slice(&2u32.to_le_bytes()); // non-multiple-of-4
        alpha1.extend_from_slice(&2u32.to_le_bytes());
        alpha1.extend_from_slice(&0x001Fu16.to_le_bytes()); // blue
        alpha1.extend_from_slice(&0xF800u16.to_le_bytes()); // red (c0 < c1)
                                                            // px(0,0)->idx 2 (half), px(1,0)->idx 3 (transparent)
        alpha1.extend_from_slice(&0b11_10u32.to_le_bytes());

        let dec_a = decode_jit(&alpha1).expect("bc1 1-bit alpha");
        assert_eq!(dec_a.header.variant, JitVariant::Jt41);
        assert_eq!(&dec_a.rgba[0..4], &[127, 0, 127, 255]);
        assert_eq!(&dec_a.rgba[4..8], &[0, 0, 0, 0]);
    }

    #[test]
    fn decodes_bc2_explicit_alpha_and_bc3_interpolated_alpha() {
        // BC2 (JT33), 2x1
        let mut bc2 = Vec::from(*b"JT33");
        bc2.extend_from_slice(&2u32.to_le_bytes());
        bc2.extend_from_slice(&1u32.to_le_bytes());
        // Alpha bytes: px0 = 0x0 (0), px1 = 0xF (255)
        bc2.extend_from_slice(&[0xF0, 0, 0, 0, 0, 0, 0, 0]);
        // Color block: c0=white (0xFFFF), c1=black (0x0000), all idx 0
        bc2.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00, 0, 0, 0, 0]);

        let dec2 = decode_jit(&bc2).expect("bc2");
        assert_eq!(&dec2.rgba[0..4], &[255, 255, 255, 0]);
        assert_eq!(&dec2.rgba[4..8], &[255, 255, 255, 255]);

        // BC3 (JT35), 2x1, 6-step mode (a0 <= a1) testing idx 6 (0) and idx 7 (255)
        let mut bc3 = Vec::from(*b"JT35");
        bc3.extend_from_slice(&2u32.to_le_bytes());
        bc3.extend_from_slice(&1u32.to_le_bytes());
        // a0 = 50, a1 = 200; px0 -> idx 6 (0), px1 -> idx 7 (255)
        let alpha_bits: u64 = 6u64 | (7u64 << 3);
        bc3.push(50);
        bc3.push(200);
        bc3.extend_from_slice(&alpha_bits.to_le_bytes()[..6]);
        bc3.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00, 0, 0, 0, 0]);

        let dec3 = decode_jit(&bc3).expect("bc3");
        assert_eq!(&dec3.rgba[0..4], &[255, 255, 255, 0]);
        assert_eq!(&dec3.rgba[4..8], &[255, 255, 255, 255]);

        // JT45 is a second BC3 magic (verified on UI/Logo.jit: 1024x512,
        // 524,288 B payload = 256*128 BC3 blocks, alpha/luminance corr 0.908).
        let mut bc45 = bc3.clone();
        bc45[0..4].copy_from_slice(b"JT45");
        let dec45 = decode_jit(&bc45).expect("bc45");
        assert_eq!(dec45.header.variant.as_str(), "JT45");
        assert_eq!(dec45.rgba, dec3.rgba);
    }

    #[test]
    fn decodes_jt20_tga_24bit_32bit_rle_and_short_tail() {
        // 2x2 uncompressed 24-bit BGR, bottom-left origin (rows must flip)
        let mut raw24 = Vec::from(*b"JT20");
        let mut hdr = [0u8; 18];
        hdr[2] = 2;
        hdr[12..14].copy_from_slice(&2u16.to_le_bytes());
        hdr[14..16].copy_from_slice(&2u16.to_le_bytes());
        hdr[16] = 24;
        raw24.extend_from_slice(&hdr);
        // Bottom row: red, green; Top row: blue, white
        raw24.extend_from_slice(&[0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255]);

        let dec24 = decode_jit(&raw24).expect("jt20 24bit");
        assert_eq!(dec24.header.tga_bpp, Some(24));
        assert_eq!(&dec24.rgba[0..4], &[0, 0, 255, 255]); // top-left = blue
        assert_eq!(&dec24.rgba[8..12], &[255, 0, 0, 255]); // bottom-left = red

        // 2x1 RLE 32-bit BGRA, top-left origin
        let mut rle = Vec::from(*b"JT20");
        hdr[2] = 10;
        hdr[14..16].copy_from_slice(&1u16.to_le_bytes());
        hdr[16] = 32;
        hdr[17] = 0x20; // top-left
        rle.extend_from_slice(&hdr);
        rle.push(0x81); // repeat 2 pixels
        rle.extend_from_slice(&[1, 2, 3, 200]);

        let dec_rle = decode_jit(&rle).expect("jt20 rle");
        assert!(dec_rle.header.tga_rle);
        assert_eq!(&dec_rle.rgba[0..8], &[3, 2, 1, 200, 3, 2, 1, 200]);

        // 2x1 uncompressed 32-bit missing 2 trailing bytes (replicates 18B footer pad)
        let mut short_tail = Vec::from(*b"JT20");
        hdr[2] = 2;
        hdr[17] = 0x20;
        short_tail.extend_from_slice(&hdr);
        short_tail.extend_from_slice(&[10, 20, 30, 40, 50, 60]); // 6 of 8 bytes
        let dec_short = decode_jit(&short_tail).expect("jt20 short tail");
        assert_eq!(dec_short.header.truncated_tail_bytes, 2);
        assert_eq!(&dec_short.rgba[4..8], &[84, 60, 50, 82]);
    }

    #[test]
    fn decodes_jt30_bc7_and_rejects_corrupt_or_unknown() {
        // Synthetic 4x4 JT30 BC7 (DXGI_FORMAT_BC7_UNORM = 98), Mode 6 solid white block.
        let mut jt30 = Vec::from(*b"JT30");
        jt30.extend_from_slice(&4u32.to_le_bytes());
        jt30.extend_from_slice(&4u32.to_le_bytes());
        jt30.extend_from_slice(&98u32.to_le_bytes());
        jt30.extend_from_slice(&[0u8; 16]); // remaining DX10 header
                                            // Mode 6: bits 0..6 = 0, bit 6 = 1 (0x40), all endpoint bits = 1 -> opaque white.
        let mut blk = [0xFFu8; 16];
        blk[0] = 0xC0; // 0b1100_0000 -> mode 6 (6 zeros + 1) + first endpoint bit 1
        jt30.extend_from_slice(&blk);
        let dec = decode_jit(&jt30).expect("jt30 bc7");
        assert_eq!(dec.header.variant, JitVariant::Jt30Dx10);
        assert_eq!(dec.header.dxgi_format, Some(98));
        assert_eq!(dec.rgba.len(), 64);
        assert_eq!(&dec.rgba[0..4], &[255, 255, 255, 255]);

        // Unsupported DX10 format is rejected cleanly.
        let mut bad_dx10 = Vec::from(*b"JT30");
        bad_dx10.extend_from_slice(&4u32.to_le_bytes());
        bad_dx10.extend_from_slice(&4u32.to_le_bytes());
        bad_dx10.extend_from_slice(&999u32.to_le_bytes());
        bad_dx10.extend_from_slice(&[0u8; 16]);
        assert!(matches!(
            decode_jit(&bad_dx10),
            Err(JitError::UnsupportedDx10 {
                dxgi_format: 999,
                ..
            })
        ));
        assert!(matches!(
            decode_jit(b"JT3\0xxxx"),
            Err(JitError::CorruptHeader([0x4A, 0x54, 0x33, 0x00]))
        ));
    }
}
